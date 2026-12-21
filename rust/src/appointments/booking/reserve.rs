use appointments_client::types;
use cli_engine::{
    CliCoreError, CommandResult, CommandSpec, NextActionParam, RuntimeCommandSpec, Tier,
};

use crate::appointments::common::{
    IdempotencyKeyArg, TenantIdArg, client_err, make_client, read_json_input, resolve_tenant_id,
};
use crate::next_action::next_action;
use crate::scopes::APPOINTMENTS_BOOKING_WRITE;

#[derive(Debug, Clone, clap::Args)]
struct ReserveArgs {
    #[command(flatten)]
    tenant: TenantIdArg,
    #[command(flatten)]
    idempotency: IdempotencyKeyArg,
    /// JSON file (or `-`) with ReserveBookingRequest body.
    #[arg(long = "input", value_name = "FILE")]
    input: String,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<ReserveArgs, _, _, _>(
        CommandSpec::from_args::<ReserveArgs>("reserve", "Create a reserved booking")
            .with_system("appointments")
            .with_tier(Tier::Mutate)
            .mutates(true)
            .with_json_schema::<types::Booking>()
            .with_scopes(&[APPOINTMENTS_BOOKING_WRITE]),
        |ctx, args: ReserveArgs| async move {
            let tenant_id =
                resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
            let body: types::ReserveBookingRequest =
                serde_json::from_value(read_json_input(&args.input)?).map_err(|e| {
                    CliCoreError::message(format!("invalid reserve body: {e}"))
                })?;
            let client = make_client(&ctx, &[APPOINTMENTS_BOOKING_WRITE]).await?;
            let booking = client
                .reserve_booking(&tenant_id, body, &args.idempotency.resolve())
                .await
                .map_err(client_err)?;
            let booking_id = booking.id.to_string();
            let next = next_action(
                "appointments booking get --booking-id <booking-id>",
                "Inspect the reserved booking",
            )
            .with_param("booking-id", NextActionParam::value(booking_id));
            let value = serde_json::to_value(&booking).map_err(|e| {
                CliCoreError::message(format!("failed to serialize booking: {e}"))
            })?;
            Ok(CommandResult::new(value).with_next_actions(vec![next]))
        },
    )
}

use appointments_client::types;
use cli_engine::{CliCoreError, CommandResult, CommandSpec, RuntimeCommandSpec, Tier};
use serde_json::json;

use crate::appointments::common::{
    IdempotencyKeyArg, TenantIdArg, booking_follow_ups, client_err, make_client, read_json_input,
    resolve_tenant_id,
};
use crate::scopes::APPOINTMENTS_BOOKING_WRITE;

#[derive(Debug, Clone, clap::Args)]
struct ReserveArgs {
    #[command(flatten)]
    tenant: TenantIdArg,
    #[command(flatten)]
    idempotency: IdempotencyKeyArg,
    /// JSON file (or `-`) with the reservation fields. Run `gddy appointments booking example --for reserve` for a starter.
    #[arg(long = "input", value_name = "FILE")]
    input: String,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<ReserveArgs, _, _, _>(
        CommandSpec::from_args::<ReserveArgs>("reserve", "Create a reserved booking")
            .with_system("appointments")
            .with_tier(Tier::Mutate)
            .mutates(true)
            .handles_dry_run(true)
            .with_json_schema::<types::Booking>()
            .with_scopes(&[APPOINTMENTS_BOOKING_WRITE]),
        |ctx, args: ReserveArgs| async move {
            let tenant_id =
                resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
            let body: types::ReserveBookingRequest =
                serde_json::from_value(read_json_input(&args.input)?)
                    .map_err(|e| CliCoreError::message(format!("invalid reserve body: {e}")))?;
            if ctx.dry_run() {
                return Ok(CommandResult::new(json!({
                    "tenantId": tenant_id,
                    "action": "reserve",
                }))
                .with_dry_run());
            }
            let client = make_client(&ctx, &[APPOINTMENTS_BOOKING_WRITE]).await?;
            let booking = client
                .reserve_booking(&tenant_id, body, &args.idempotency.resolve())
                .await
                .map_err(client_err)?;
            let next = booking_follow_ups(&booking, args.tenant.tenant_id.as_deref());
            let value = serde_json::to_value(&booking)
                .map_err(|e| CliCoreError::message(format!("failed to serialize booking: {e}")))?;
            Ok(CommandResult::new(value).with_next_actions(next))
        },
    )
}

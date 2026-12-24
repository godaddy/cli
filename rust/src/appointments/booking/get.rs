use cli_engine::{CliCoreError, CommandResult, CommandSpec, RuntimeCommandSpec, TableColumn, Tier};

use crate::appointments::common::{
    TenantIdArg, booking_follow_ups, client_err, make_client, resolve_tenant_id,
};
use crate::scopes::APPOINTMENTS_BOOKING_READ;

#[derive(Debug, Clone, clap::Args)]
struct GetArgs {
    #[command(flatten)]
    tenant: TenantIdArg,
    /// Booking identifier.
    #[arg(long = "booking-id", value_name = "BOOKING_ID")]
    booking_id: String,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<GetArgs, _, _, _>(
        CommandSpec::from_args::<GetArgs>("get", "Get a booking by id")
            .with_system("appointments")
            .with_tier(Tier::Read)
            .with_json_schema::<appointments_client::types::Booking>()
            .with_scopes(&[APPOINTMENTS_BOOKING_READ])
            .with_view(vec![
                TableColumn::new("id", "Booking ID"),
                TableColumn::new("status", "Status"),
                TableColumn::new("startTime", "Start"),
                TableColumn::new("endTime", "End"),
                TableColumn::new("etag", "ETag"),
            ]),
        |ctx, args: GetArgs| async move {
            let tenant_id =
                resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
            let client = make_client(&ctx, &[APPOINTMENTS_BOOKING_READ]).await?;
            let booking = client
                .get_booking(&tenant_id, &args.booking_id)
                .await
                .map_err(client_err)?;
            let next = booking_follow_ups(&booking, args.tenant.tenant_id.as_deref());
            let value = serde_json::to_value(&booking)
                .map_err(|e| CliCoreError::message(format!("failed to serialize booking: {e}")))?;
            Ok(CommandResult::new(value).with_next_actions(next))
        },
    )
}

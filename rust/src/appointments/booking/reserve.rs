use appointments_client::types;
use cli_engine::{CliCoreError, CommandResult, CommandSpec, RuntimeCommandSpec, Tier};
use serde_json::json;

use crate::appointments::common::{
    IdempotencyKeyArg, TenantIdArg, booking_follow_ups, client_err, make_client, resolve_tenant_id,
};
use crate::appointments::flags;
use crate::scopes::APPOINTMENTS_BOOKING_WRITE;

#[derive(Debug, Clone, clap::Args)]
struct ReserveArgs {
    #[command(flatten)]
    tenant: TenantIdArg,
    #[command(flatten)]
    idempotency: IdempotencyKeyArg,
    /// JSON file (or `-`) instead of the field flags. Run `gddy appointments booking example --for reserve` for a starter.
    #[arg(
        long = "input",
        value_name = "FILE",
        conflicts_with_all = [
            "service_id",
            "start_time",
            "participant_names",
            "expected_service_revision"
        ]
    )]
    input: Option<String>,
    /// Service to reserve. Copy the id from `gddy appointments service list`.
    #[arg(
        long = "service-id",
        value_name = "SERVICE_ID",
        required_unless_present = "input",
        conflicts_with = "input"
    )]
    service_id: Option<String>,
    /// Slot start, copied from `gddy appointments booking slots`.
    #[arg(
        long = "start-time",
        value_name = "TIMESTAMP",
        required_unless_present = "input",
        conflicts_with = "input"
    )]
    start_time: Option<String>,
    /// Name of a person on the booking. Repeat this flag for another person.
    #[arg(
        long = "participant-name",
        value_name = "NAME",
        conflicts_with = "input"
    )]
    participant_names: Vec<String>,
    /// Optional `serviceRevision` from `booking slots`. Fails if the service changed since discovery.
    #[arg(
        long = "expected-service-revision",
        value_name = "ETAG",
        conflicts_with = "input"
    )]
    expected_service_revision: Option<String>,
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
            let body = reserve_body(&args)?;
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

fn reserve_body(args: &ReserveArgs) -> cli_engine::Result<types::ReserveBookingRequest> {
    if let Some(path) = args.input.as_deref() {
        return flags::from_input(path, "reservation");
    }
    flags::reserve_request(
        flags::required_flag(args.service_id.as_deref(), "--service-id")?,
        flags::required_flag(args.start_time.as_deref(), "--start-time")?,
        &args.participant_names,
        args.expected_service_revision.as_deref(),
    )
}

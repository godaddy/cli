use appointments_client::types;
use cli_engine::{CliCoreError, CommandResult, CommandSpec, RuntimeCommandSpec, Tier};
use serde_json::json;

use crate::appointments::common::{
    IdempotencyKeyArg, IfMatchArg, TenantIdArg, make_client, map_version_conflict,
    require_if_match_for_idempotent_retry, resolve_booking_if_match, resolve_tenant_id,
    with_tenant_id,
};
use crate::appointments::flags;
use crate::scopes::{APPOINTMENTS_BOOKING_READ, APPOINTMENTS_BOOKING_WRITE};

const SCOPES: &[&str] = &[APPOINTMENTS_BOOKING_READ, APPOINTMENTS_BOOKING_WRITE];

#[derive(Debug, Clone, clap::Args)]
struct RescheduleArgs {
    #[command(flatten)]
    tenant: TenantIdArg,
    #[arg(long = "booking-id", value_name = "BOOKING_ID")]
    booking_id: String,
    #[command(flatten)]
    if_match: IfMatchArg,
    #[command(flatten)]
    idempotency: IdempotencyKeyArg,
    /// JSON file (or `-`) instead of `--start-time`. Run `gddy appointments booking example --for reschedule` for a starter.
    #[arg(long = "input", value_name = "FILE", conflicts_with = "start_time")]
    input: Option<String>,
    /// New slot start, copied from `gddy appointments booking slots`.
    #[arg(
        long = "start-time",
        value_name = "TIMESTAMP",
        required_unless_present = "input",
        conflicts_with = "input"
    )]
    start_time: Option<String>,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<RescheduleArgs, _, _, _>(
        CommandSpec::from_args::<RescheduleArgs>("reschedule", "Reschedule a confirmed booking")
            .with_system("appointments")
            .with_tier(Tier::Mutate)
            .mutates(true)
            .handles_dry_run(true)
            .with_json_schema::<types::Booking>()
            .with_scopes(SCOPES),
        |ctx, args: RescheduleArgs| async move {
            let tenant_id =
                resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
            let body = reschedule_body(&args)?;
            let client = make_client(&ctx, SCOPES).await?;
            require_if_match_for_idempotent_retry(
                args.if_match.if_match.as_deref(),
                args.idempotency.idempotency_key.as_deref(),
            )?;
            let if_match = resolve_booking_if_match(
                &client,
                &tenant_id,
                &args.booking_id,
                args.if_match.if_match.as_deref(),
            )
            .await?;
            if ctx.dry_run() {
                return Ok(CommandResult::new(json!({
                    "tenantId": tenant_id,
                    "bookingId": args.booking_id,
                    "action": "reschedule",
                }))
                .with_dry_run());
            }
            let booking = client
                .reschedule_booking(
                    &tenant_id,
                    &args.booking_id,
                    body,
                    &args.idempotency.resolve(),
                    &if_match,
                )
                .await
                .map_err(|error| {
                    map_version_conflict(
                        error,
                        with_tenant_id(
                            format!(
                                "gddy appointments booking get --booking-id {}",
                                args.booking_id
                            ),
                            &tenant_id,
                        ),
                    )
                })?;
            let value = serde_json::to_value(&booking)
                .map_err(|e| CliCoreError::message(format!("failed to serialize booking: {e}")))?;
            Ok(CommandResult::new(value))
        },
    )
}

fn reschedule_body(args: &RescheduleArgs) -> cli_engine::Result<types::RescheduleBookingRequest> {
    if let Some(path) = args.input.as_deref() {
        return flags::from_input(path, "reschedule request");
    }
    flags::reschedule_request(flags::required_flag(
        args.start_time.as_deref(),
        "--start-time",
    )?)
}

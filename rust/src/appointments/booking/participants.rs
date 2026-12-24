use appointments_client::types;
use cli_engine::{CliCoreError, CommandResult, CommandSpec, RuntimeCommandSpec, Tier};
use serde_json::json;

use crate::appointments::client::ClientError;
use crate::appointments::common::{
    IdempotencyKeyArg, IfMatchArg, TenantIdArg, client_err, client_err_with_fix, make_client,
    read_json_input, resolve_booking_if_match, resolve_tenant_id, stale_version_fix,
    with_tenant_id,
};
use crate::scopes::APPOINTMENTS_BOOKING_WRITE;

#[derive(Debug, Clone, clap::Args)]
struct ReplaceArgs {
    #[command(flatten)]
    tenant: TenantIdArg,
    #[arg(long = "booking-id", value_name = "BOOKING_ID")]
    booking_id: String,
    #[command(flatten)]
    if_match: IfMatchArg,
    #[command(flatten)]
    idempotency: IdempotencyKeyArg,
    /// JSON file (or `-`) with the participants list. Run `gddy appointments booking example --for participants` for a starter.
    #[arg(long = "input", value_name = "FILE", conflicts_with = "clear")]
    input: Option<String>,
    /// Clear all participants (sends an empty list).
    #[arg(long = "clear")]
    clear: bool,
}

pub(super) fn replace_command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<ReplaceArgs, _, _, _>(
        CommandSpec::from_args::<ReplaceArgs>(
            "participants-replace",
            "Replace or clear booking participants",
        )
        .with_system("appointments")
        .with_tier(Tier::Mutate)
        .mutates(true)
        .handles_dry_run(true)
        .with_json_schema::<types::Booking>()
        .with_scopes(&[APPOINTMENTS_BOOKING_WRITE]),
        |ctx, args: ReplaceArgs| async move {
            let tenant_id =
                resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
            let body = if args.clear {
                types::UpdateBookingParticipantsRequest {
                    participants: vec![],
                }
            } else {
                let path = args
                    .input
                    .ok_or_else(|| CliCoreError::message("pass --input <file> or --clear"))?;
                serde_json::from_value(read_json_input(&path)?)
                    .map_err(|e| CliCoreError::message(format!("invalid participants body: {e}")))?
            };
            if ctx.dry_run() {
                return Ok(CommandResult::new(json!({
                    "tenantId": tenant_id,
                    "bookingId": args.booking_id,
                    "action": "participants-replace",
                }))
                .with_dry_run());
            }
            let client = make_client(&ctx, &[APPOINTMENTS_BOOKING_WRITE]).await?;
            let if_match = resolve_booking_if_match(
                &client,
                &tenant_id,
                &args.booking_id,
                args.if_match.if_match.as_deref(),
            )
            .await?;
            let booking = client
                .replace_booking_participants(
                    &tenant_id,
                    &args.booking_id,
                    body,
                    &args.idempotency.resolve(),
                    &if_match,
                )
                .await
                .map_err(|e| match &e {
                    ClientError::Http { status, .. } if *status == 412 => client_err_with_fix(
                        e,
                        stale_version_fix(with_tenant_id(
                            format!(
                                "gddy appointments booking get --booking-id {}",
                                args.booking_id
                            ),
                            &tenant_id,
                        )),
                    ),
                    _ => client_err(e),
                })?;
            let value = serde_json::to_value(&booking)
                .map_err(|e| CliCoreError::message(format!("failed to serialize booking: {e}")))?;
            Ok(CommandResult::new(value))
        },
    )
}

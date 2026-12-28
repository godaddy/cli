use appointments_client::types;
use cli_engine::{CliCoreError, CommandResult, CommandSpec, RuntimeCommandSpec, Tier};
use serde_json::json;

use crate::appointments::common::{
    IdempotencyKeyArg, IfMatchArg, TenantIdArg, make_client, map_version_conflict,
    require_if_match_for_idempotent_retry, resolve_booking_if_match, resolve_tenant_id,
    with_tenant_id,
};
use crate::appointments::flags;
use crate::error::GddyError;
use crate::scopes::{APPOINTMENTS_BOOKING_READ, APPOINTMENTS_BOOKING_WRITE};

const SCOPES: &[&str] = &[APPOINTMENTS_BOOKING_READ, APPOINTMENTS_BOOKING_WRITE];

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
        .with_scopes(SCOPES),
        |ctx, args: ReplaceArgs| async move {
            let tenant_id =
                resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
            let body = participants_body(&args)?;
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
                    "action": "participants-replace",
                }))
                .with_dry_run());
            }
            let booking = client
                .replace_booking_participants(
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

fn participants_body(
    args: &ReplaceArgs,
) -> cli_engine::Result<types::UpdateBookingParticipantsRequest> {
    if args.clear {
        return Ok(types::UpdateBookingParticipantsRequest {
            participants: vec![],
        });
    }
    let Some(path) = args.input.as_deref() else {
        return Err(GddyError::validation("pass --input <file> or --clear")
            .with_fix("Pass a participants file, or --clear to remove every participant.")
            .into_cli_error());
    };
    flags::from_input(path, "participants")
}

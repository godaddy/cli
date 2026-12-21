use cli_engine::{CliCoreError, CommandResult, CommandSpec, RuntimeCommandSpec, Tier};

use crate::appointments::common::{
    IdempotencyKeyArg, OptionalIfMatchArg, TenantIdArg, booking_status_patch, client_err,
    client_err_with_fix, make_client, read_json_input, resolve_tenant_id,
};
use crate::appointments::client::ClientError;
use crate::scopes::{APPOINTMENTS_BOOKING_EXECUTE, APPOINTMENTS_BOOKING_WRITE};

#[derive(Debug, Clone, clap::Args)]
struct TransitionArgs {
    #[command(flatten)]
    tenant: TenantIdArg,
    #[arg(long = "booking-id", value_name = "BOOKING_ID")]
    booking_id: String,
    #[command(flatten)]
    if_match: OptionalIfMatchArg,
    #[command(flatten)]
    idempotency: IdempotencyKeyArg,
    /// Optional participants JSON file (confirm AUTOMATIC only).
    #[arg(long = "participants-file", value_name = "FILE")]
    participants_file: Option<String>,
}

fn transition_command(
    name: &'static str,
    summary: &'static str,
    status: &'static str,
    scope: &'static str,
) -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<TransitionArgs, _, _, _>(
        CommandSpec::from_args::<TransitionArgs>(name, summary)
            .with_system("appointments")
            .with_tier(Tier::Mutate)
            .mutates(true)
            .with_json_schema::<appointments_client::types::Booking>()
            .with_scopes(&[scope]),
        move |ctx, args: TransitionArgs| async move {
            let tenant_id =
                resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
            let participants = match args.participants_file.as_deref() {
                Some(path) => Some(read_json_input(path)?),
                None => None,
            };
            let patch = booking_status_patch(status, participants)?;
            let client = make_client(&ctx, &[scope]).await?;
            let booking = client
                .update_booking_status(
                    &tenant_id,
                    &args.booking_id,
                    patch,
                    &args.idempotency.resolve(),
                    args.if_match.if_match.as_deref(),
                )
                .await
                .map_err(|e| match &e {
                    ClientError::Http { status, .. } if *status == 412 => client_err_with_fix(
                        e,
                        format!(
                            "Re-fetch the booking and retry with its current etag: \
                             gddy appointments booking get --booking-id {}",
                            args.booking_id
                        ),
                    ),
                    _ => client_err(e),
                })?;
            let value = serde_json::to_value(&booking).map_err(|e| {
                CliCoreError::message(format!("failed to serialize booking: {e}"))
            })?;
            Ok(CommandResult::new(value))
        },
    )
}

pub(super) fn submit_command() -> RuntimeCommandSpec {
    transition_command(
        "submit",
        "Submit a reserved booking for manual approval",
        "PENDING_APPROVAL",
        APPOINTMENTS_BOOKING_WRITE,
    )
}

pub(super) fn confirm_command() -> RuntimeCommandSpec {
    transition_command(
        "confirm",
        "Confirm an automatic reservation (or approve pending)",
        "CONFIRMED",
        APPOINTMENTS_BOOKING_EXECUTE,
    )
}

pub(super) fn approve_command() -> RuntimeCommandSpec {
    transition_command(
        "approve",
        "Approve a pending manual booking",
        "CONFIRMED",
        APPOINTMENTS_BOOKING_EXECUTE,
    )
}

pub(super) fn decline_command() -> RuntimeCommandSpec {
    transition_command(
        "decline",
        "Decline a pending manual booking",
        "DECLINED",
        APPOINTMENTS_BOOKING_EXECUTE,
    )
}

pub(super) fn cancel_command() -> RuntimeCommandSpec {
    transition_command(
        "cancel",
        "Cancel an active booking",
        "CANCELLED",
        APPOINTMENTS_BOOKING_WRITE,
    )
}

pub(super) fn complete_command() -> RuntimeCommandSpec {
    transition_command(
        "complete",
        "Mark a confirmed booking completed",
        "COMPLETED",
        APPOINTMENTS_BOOKING_EXECUTE,
    )
}

pub(super) fn no_show_command() -> RuntimeCommandSpec {
    transition_command(
        "no-show",
        "Mark a confirmed booking as no-show",
        "NO_SHOW",
        APPOINTMENTS_BOOKING_EXECUTE,
    )
}

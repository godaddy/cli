use cli_engine::{CliCoreError, CommandResult, CommandSpec, RuntimeCommandSpec, Tier};
use serde_json::{Value, json};

use crate::appointments::common::{
    IdempotencyKeyArg, OptionalIfMatchArg, TenantIdArg, booking_status_patch, make_client,
    map_version_conflict, read_json_input, require_if_match_for_idempotent_retry,
    resolve_booking_if_match, resolve_tenant_id, with_tenant_id,
};
use crate::error::GddyError;
use crate::scopes::{
    APPOINTMENTS_BOOKING_EXECUTE, APPOINTMENTS_BOOKING_READ, APPOINTMENTS_BOOKING_WRITE,
};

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
}

#[derive(Debug, Clone, clap::Args)]
struct ConfirmArgs {
    #[command(flatten)]
    transition: TransitionArgs,
    /// Participants JSON array. Allowed only when confirming an automatic reservation.
    #[arg(long = "participants-file", value_name = "FILE")]
    participants_file: Option<String>,
}

fn transition_command(
    name: &'static str,
    summary: &'static str,
    status: &'static str,
    scopes: &'static [&'static str],
    auto_if_match: bool,
) -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<TransitionArgs, _, _, _>(
        CommandSpec::from_args::<TransitionArgs>(name, summary)
            .with_system("appointments")
            .with_tier(Tier::Mutate)
            .mutates(true)
            .handles_dry_run(true)
            .with_json_schema::<appointments_client::types::Booking>()
            .with_scopes(scopes),
        move |ctx, args: TransitionArgs| async move {
            run_transition(&ctx, &args, name, status, scopes, auto_if_match, None).await
        },
    )
}

async fn run_transition(
    ctx: &cli_engine::CommandContext,
    args: &TransitionArgs,
    name: &str,
    status: &str,
    scopes: &[&str],
    auto_if_match: bool,
    participants: Option<Value>,
) -> cli_engine::Result<CommandResult> {
    let tenant_id = resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
    let patch = booking_status_patch(status, participants)?;
    if ctx.dry_run() && !auto_if_match {
        return Ok(CommandResult::new(json!({
            "tenantId": tenant_id,
            "bookingId": args.booking_id,
            "action": name,
            "status": status,
        }))
        .with_dry_run());
    }
    let client = make_client(ctx, scopes).await?;
    if auto_if_match {
        require_if_match_for_idempotent_retry(
            args.if_match.if_match.as_deref(),
            args.idempotency.idempotency_key.as_deref(),
        )?;
    }
    let if_match = if auto_if_match {
        Some(
            resolve_booking_if_match(
                &client,
                &tenant_id,
                &args.booking_id,
                args.if_match.if_match.as_deref(),
            )
            .await?,
        )
    } else {
        args.if_match.if_match.clone()
    };
    if ctx.dry_run() {
        return Ok(CommandResult::new(json!({
            "tenantId": tenant_id,
            "bookingId": args.booking_id,
            "action": name,
            "status": status,
        }))
        .with_dry_run());
    }
    let booking = client
        .update_booking_status(
            &tenant_id,
            &args.booking_id,
            patch,
            &args.idempotency.resolve(),
            if_match.as_deref(),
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
}

fn read_participants_array(path: &str) -> cli_engine::Result<Value> {
    let value = read_json_input(path)?;
    if !value.is_array() {
        return Err(GddyError::validation(
            "participants file must be a JSON array of participants",
        )
        .with_fix(
            "Pass a JSON array, for example `[{\"name\":\"Jordan Lee\"}]`. Run: \
             gddy appointments booking example --for participants",
        )
        .into_cli_error());
    }
    Ok(value)
}

pub(super) fn submit_command() -> RuntimeCommandSpec {
    transition_command(
        "submit",
        "Submit a reserved booking for manual approval",
        "PENDING_APPROVAL",
        &[APPOINTMENTS_BOOKING_WRITE],
        false,
    )
}

pub(super) fn confirm_command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<ConfirmArgs, _, _, _>(
        CommandSpec::from_args::<ConfirmArgs>(
            "confirm",
            "Confirm an automatic reservation (or approve pending)",
        )
        .with_system("appointments")
        .with_tier(Tier::Mutate)
        .mutates(true)
        .handles_dry_run(true)
        .with_json_schema::<appointments_client::types::Booking>()
        .with_scopes(&[APPOINTMENTS_BOOKING_EXECUTE]),
        |ctx, args: ConfirmArgs| async move {
            let participants = match args.participants_file.as_deref() {
                Some(path) => Some(read_participants_array(path)?),
                None => None,
            };
            run_transition(
                &ctx,
                &args.transition,
                "confirm",
                "CONFIRMED",
                &[APPOINTMENTS_BOOKING_EXECUTE],
                false,
                participants,
            )
            .await
        },
    )
}

pub(super) fn approve_command() -> RuntimeCommandSpec {
    transition_command(
        "approve",
        "Approve a pending manual booking",
        "CONFIRMED",
        &[APPOINTMENTS_BOOKING_READ, APPOINTMENTS_BOOKING_EXECUTE],
        true,
    )
}

pub(super) fn decline_command() -> RuntimeCommandSpec {
    transition_command(
        "decline",
        "Decline a pending manual booking",
        "DECLINED",
        &[APPOINTMENTS_BOOKING_READ, APPOINTMENTS_BOOKING_EXECUTE],
        true,
    )
}

pub(super) fn cancel_command() -> RuntimeCommandSpec {
    transition_command(
        "cancel",
        "Cancel an active booking",
        "CANCELLED",
        &[APPOINTMENTS_BOOKING_WRITE],
        false,
    )
}

pub(super) fn complete_command() -> RuntimeCommandSpec {
    transition_command(
        "complete",
        "Mark a confirmed booking completed",
        "COMPLETED",
        &[APPOINTMENTS_BOOKING_EXECUTE],
        false,
    )
}

pub(super) fn no_show_command() -> RuntimeCommandSpec {
    transition_command(
        "no-show",
        "Mark a confirmed booking as no-show",
        "NO_SHOW",
        &[APPOINTMENTS_BOOKING_EXECUTE],
        false,
    )
}

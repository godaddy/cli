use appointments_client::types;
use cli_engine::{CliCoreError, CommandResult, CommandSpec, RuntimeCommandSpec, Tier};
use serde_json::json;

use crate::appointments::common::{
    IdempotencyKeyArg, IfMatchArg, TenantIdArg, make_client, map_version_conflict,
    require_if_match_for_idempotent_retry, resolve_booking_if_match, resolve_tenant_id,
    with_tenant_id,
};
use crate::appointments::flags;
use crate::scopes::{APPOINTMENTS_BOOKING_EXECUTE, APPOINTMENTS_BOOKING_READ};

const SCOPES: &[&str] = &[APPOINTMENTS_BOOKING_READ, APPOINTMENTS_BOOKING_EXECUTE];

#[derive(Debug, Clone, clap::Args)]
struct ReassignArgs {
    #[command(flatten)]
    tenant: TenantIdArg,
    #[arg(long = "booking-id", value_name = "BOOKING_ID")]
    booking_id: String,
    #[command(flatten)]
    if_match: IfMatchArg,
    #[command(flatten)]
    idempotency: IdempotencyKeyArg,
    /// JSON file (or `-`) instead of the field flags. Run `gddy appointments booking example --for reassign` for a starter.
    #[arg(
        long = "input",
        value_name = "FILE",
        conflicts_with_all = ["requirement_id", "quantity", "resource_ids"]
    )]
    input: Option<String>,
    /// Service requirement to reassign. Copy the id from `gddy appointments service get`.
    #[arg(
        long = "requirement-id",
        value_name = "REQUIREMENT_ID",
        required_unless_present = "input",
        conflicts_with = "input"
    )]
    requirement_id: Option<String>,
    /// How many distinct resources to assign. Defaults to the number of `--resource-id` values, or 1 when you omit them.
    #[arg(
        long = "quantity",
        value_name = "N",
        value_parser = clap::value_parser!(u32).range(1..),
        conflicts_with = "input"
    )]
    quantity: Option<u32>,
    /// Exact resource to assign. Repeat this flag for another resource. Copy ids from `gddy appointments resource list`. Omit to let Booking choose.
    #[arg(
        long = "resource-id",
        value_name = "RESOURCE_ID",
        conflicts_with = "input"
    )]
    resource_ids: Vec<String>,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<ReassignArgs, _, _, _>(
        CommandSpec::from_args::<ReassignArgs>(
            "reassign",
            "Reassign resources on a confirmed booking",
        )
        .with_system("appointments")
        .with_tier(Tier::Mutate)
        .mutates(true)
        .handles_dry_run(true)
        .with_json_schema::<types::Booking>()
        .with_scopes(SCOPES),
        |ctx, args: ReassignArgs| async move {
            let tenant_id =
                resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
            let body = reassign_body(&args)?;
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
                    "action": "reassign",
                }))
                .with_dry_run());
            }
            let booking = client
                .reassign_booking_resources(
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

fn reassign_body(args: &ReassignArgs) -> cli_engine::Result<types::ReassignBookingRequest> {
    if let Some(path) = args.input.as_deref() {
        return flags::from_input(path, "reassign request");
    }
    flags::reassign_request(
        flags::required_flag(args.requirement_id.as_deref(), "--requirement-id")?,
        args.quantity,
        &args.resource_ids,
    )
}

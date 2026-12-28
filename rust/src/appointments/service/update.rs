use cli_engine::{CliCoreError, CommandResult, CommandSpec, RuntimeCommandSpec, Tier};
use serde_json::{Value, json};

use crate::appointments::common::{
    IdempotencyKeyArg, IfMatchArg, TenantIdArg, make_client, map_version_conflict, read_json_input,
    require_if_match_for_idempotent_retry, resolve_service_if_match, resolve_tenant_id,
    with_tenant_id,
};
use crate::appointments::flags;
use crate::scopes::{APPOINTMENTS_SCHEDULE_READ, APPOINTMENTS_SCHEDULE_WRITE};

const SCOPES: &[&str] = &[APPOINTMENTS_SCHEDULE_READ, APPOINTMENTS_SCHEDULE_WRITE];

#[derive(Debug, Clone, clap::Args)]
struct UpdateArgs {
    #[command(flatten)]
    tenant: TenantIdArg,
    /// Service to update. Copy the id from `gddy appointments service list`.
    #[arg(long = "service-id", value_name = "SERVICE_ID")]
    service_id: String,
    #[command(flatten)]
    if_match: IfMatchArg,
    #[command(flatten)]
    idempotency: IdempotencyKeyArg,
    /// File of field changes (or `-` for stdin) instead of the field flags.
    #[arg(
        long = "patch-file",
        value_name = "FILE",
        conflicts_with_all = ["name", "duration", "approval_mode", "status"]
    )]
    patch_file: Option<String>,
    /// New display name.
    #[arg(long = "name", value_name = "NAME", conflicts_with = "patch_file")]
    name: Option<String>,
    /// How long the appointment lasts, for example PT30M (30 minutes) or PT1H (one hour).
    #[arg(
        long = "duration",
        value_name = "DURATION",
        conflicts_with = "patch_file"
    )]
    duration: Option<String>,
    /// AUTOMATIC confirms a reservation directly. MANUAL needs an approval step.
    #[arg(
        long = "approval-mode",
        value_name = "MODE",
        value_parser = ["AUTOMATIC", "MANUAL"],
        conflicts_with = "patch_file"
    )]
    approval_mode: Option<String>,
    /// ACTIVE accepts new bookings. INACTIVE doesn't.
    #[arg(
        long = "status",
        value_name = "STATUS",
        value_parser = ["ACTIVE", "INACTIVE"],
        conflicts_with = "patch_file"
    )]
    status: Option<String>,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<UpdateArgs, _, _, _>(
        CommandSpec::from_args::<UpdateArgs>("update", "Update a service")
            .with_system("appointments")
            .with_tier(Tier::Mutate)
            .mutates(true)
            .handles_dry_run(true)
            .with_json_schema::<appointments_client::types::Service>()
            .with_scopes(SCOPES),
        |ctx, args: UpdateArgs| async move {
            let tenant_id =
                resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
            let patch = service_patch(&args)?;
            crate::appointments::client::parse_json_patch(patch.clone())
                .map_err(crate::appointments::common::client_err)?;
            let client = make_client(&ctx, SCOPES).await?;
            require_if_match_for_idempotent_retry(
                args.if_match.if_match.as_deref(),
                args.idempotency.idempotency_key.as_deref(),
            )?;
            let if_match = resolve_service_if_match(
                &client,
                &tenant_id,
                &args.service_id,
                args.if_match.if_match.as_deref(),
            )
            .await?;
            if ctx.dry_run() {
                return Ok(CommandResult::new(json!({
                    "tenantId": tenant_id,
                    "serviceId": args.service_id,
                    "action": "update",
                }))
                .with_dry_run());
            }
            let service = client
                .update_service(
                    &tenant_id,
                    &args.service_id,
                    patch,
                    &args.idempotency.resolve(),
                    &if_match,
                )
                .await
                .map_err(|error| {
                    map_version_conflict(
                        error,
                        with_tenant_id(
                            format!(
                                "gddy appointments service get --service-id {}",
                                args.service_id
                            ),
                            &tenant_id,
                        ),
                    )
                })?;
            let value = serde_json::to_value(&service)
                .map_err(|e| CliCoreError::message(format!("failed to serialize service: {e}")))?;
            Ok(CommandResult::new(value))
        },
    )
}

fn service_patch(args: &UpdateArgs) -> cli_engine::Result<Value> {
    if let Some(path) = args.patch_file.as_deref() {
        return read_json_input(path);
    }
    let patch = flags::replace_ops(&[
        ("/name", args.name.clone().map(Value::String)),
        ("/duration", args.duration.clone().map(Value::String)),
        (
            "/approvalMode",
            args.approval_mode.clone().map(Value::String),
        ),
        ("/status", args.status.clone().map(Value::String)),
    ]);
    flags::require_changes(&patch, "--name, --duration, --approval-mode, or --status")?;
    Ok(patch)
}

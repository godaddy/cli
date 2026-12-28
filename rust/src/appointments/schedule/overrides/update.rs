use cli_engine::{CliCoreError, CommandResult, CommandSpec, RuntimeCommandSpec, Tier};
use serde_json::json;

use crate::appointments::common::{
    IdempotencyKeyArg, IfMatchArg, TenantIdArg, make_client, map_version_conflict, read_json_input,
    require_if_match_for_idempotent_retry, resolve_override_if_match, resolve_tenant_id,
    with_tenant_id,
};
use crate::scopes::{APPOINTMENTS_SCHEDULE_READ, APPOINTMENTS_SCHEDULE_WRITE};

const SCOPES: &[&str] = &[APPOINTMENTS_SCHEDULE_READ, APPOINTMENTS_SCHEDULE_WRITE];

#[derive(Debug, Clone, clap::Args)]
struct UpdateArgs {
    #[command(flatten)]
    tenant: TenantIdArg,
    #[arg(long = "schedule-id", value_name = "SCHEDULE_ID")]
    schedule_id: String,
    #[arg(long = "override-id", value_name = "OVERRIDE_ID")]
    override_id: String,
    #[command(flatten)]
    if_match: IfMatchArg,
    #[command(flatten)]
    idempotency: IdempotencyKeyArg,
    #[arg(long = "patch-file", value_name = "FILE")]
    patch_file: String,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<UpdateArgs, _, _, _>(
        CommandSpec::from_args::<UpdateArgs>("update", "Update a schedule override")
            .with_system("appointments")
            .with_tier(Tier::Mutate)
            .mutates(true)
            .handles_dry_run(true)
            .with_json_schema::<appointments_client::types::ScheduleOverride>()
            .with_scopes(SCOPES),
        |ctx, args: UpdateArgs| async move {
            let tenant_id =
                resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
            let patch = read_json_input(&args.patch_file)?;
            crate::appointments::client::parse_json_patch(patch.clone())
                .map_err(crate::appointments::common::client_err)?;
            let client = make_client(&ctx, SCOPES).await?;
            require_if_match_for_idempotent_retry(
                args.if_match.if_match.as_deref(),
                args.idempotency.idempotency_key.as_deref(),
            )?;
            let if_match = resolve_override_if_match(
                &client,
                &tenant_id,
                &args.schedule_id,
                &args.override_id,
                args.if_match.if_match.as_deref(),
            )
            .await?;
            if ctx.dry_run() {
                return Ok(CommandResult::new(json!({
                    "tenantId": tenant_id,
                    "scheduleId": args.schedule_id,
                    "overrideId": args.override_id,
                    "action": "update",
                }))
                .with_dry_run());
            }
            let item = client
                .update_schedule_override(
                    &tenant_id,
                    &args.schedule_id,
                    &args.override_id,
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
                                "gddy appointments schedule overrides get --schedule-id {} --override-id {}",
                                args.schedule_id, args.override_id
                            ),
                            &tenant_id,
                        ),
                    )
                })?;
            let value = serde_json::to_value(&item)
                .map_err(|e| CliCoreError::message(format!("failed to serialize override: {e}")))?;
            Ok(CommandResult::new(value))
        },
    )
}

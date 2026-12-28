use cli_engine::{CliCoreError, CommandResult, CommandSpec, RuntimeCommandSpec, Tier};
use serde_json::json;

use crate::appointments::common::{
    IdempotencyKeyArg, IfMatchArg, TenantIdArg, make_client, map_version_conflict, read_json_input,
    require_if_match_for_idempotent_retry, resolve_tenant_id, resolve_tenant_if_match,
    with_tenant_id,
};
use crate::scopes::{APPOINTMENTS_TENANT_READ, APPOINTMENTS_TENANT_WRITE};

const SCOPES: &[&str] = &[APPOINTMENTS_TENANT_READ, APPOINTMENTS_TENANT_WRITE];

#[derive(Debug, Clone, clap::Args)]
struct UpdateArgs {
    #[command(flatten)]
    tenant: TenantIdArg,
    #[command(flatten)]
    if_match: IfMatchArg,
    #[command(flatten)]
    idempotency: IdempotencyKeyArg,
    /// JSON file of field changes (or `-` for stdin).
    #[arg(long = "patch-file", value_name = "FILE")]
    patch_file: String,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<UpdateArgs, _, _, _>(
        CommandSpec::from_args::<UpdateArgs>("update", "Update a tenant")
            .with_system("appointments")
            .with_tier(Tier::Mutate)
            .mutates(true)
            .handles_dry_run(true)
            .with_json_schema::<appointments_client::types::Tenant>()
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
            let if_match =
                resolve_tenant_if_match(&client, &tenant_id, args.if_match.if_match.as_deref())
                    .await?;
            if ctx.dry_run() {
                return Ok(CommandResult::new(json!({
                    "tenantId": tenant_id,
                    "action": "update",
                }))
                .with_dry_run());
            }
            let tenant = client
                .update_tenant(&tenant_id, patch, &args.idempotency.resolve(), &if_match)
                .await
                .map_err(|error| {
                    map_version_conflict(
                        error,
                        with_tenant_id("gddy appointments tenant get", &tenant_id),
                    )
                })?;
            let value = serde_json::to_value(&tenant)
                .map_err(|e| CliCoreError::message(format!("failed to serialize tenant: {e}")))?;
            Ok(CommandResult::new(value))
        },
    )
}

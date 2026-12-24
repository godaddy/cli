use cli_engine::{CliCoreError, CommandResult, CommandSpec, RuntimeCommandSpec, Tier};
use serde_json::json;

use crate::appointments::client::ClientError;
use crate::appointments::common::{
    IdempotencyKeyArg, IfMatchArg, TenantIdArg, client_err, client_err_with_fix, make_client,
    read_json_input, resolve_resource_if_match, resolve_tenant_id, stale_version_fix,
    with_tenant_id,
};
use crate::scopes::APPOINTMENTS_RESOURCE_WRITE;

#[derive(Debug, Clone, clap::Args)]
struct UpdateArgs {
    #[command(flatten)]
    tenant: TenantIdArg,
    #[arg(long = "resource-id", value_name = "RESOURCE_ID")]
    resource_id: String,
    #[command(flatten)]
    if_match: IfMatchArg,
    #[command(flatten)]
    idempotency: IdempotencyKeyArg,
    #[arg(long = "patch-file", value_name = "FILE")]
    patch_file: String,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<UpdateArgs, _, _, _>(
        CommandSpec::from_args::<UpdateArgs>("update", "Update a resource with a JSON Patch")
            .with_system("appointments")
            .with_tier(Tier::Mutate)
            .mutates(true)
            .handles_dry_run(true)
            .with_json_schema::<appointments_client::types::Resource>()
            .with_scopes(&[APPOINTMENTS_RESOURCE_WRITE]),
        |ctx, args: UpdateArgs| async move {
            let tenant_id =
                resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
            let patch = read_json_input(&args.patch_file)?;
            crate::appointments::client::parse_json_patch(patch.clone()).map_err(client_err)?;
            if ctx.dry_run() {
                return Ok(CommandResult::new(json!({
                    "tenantId": tenant_id,
                    "resourceId": args.resource_id,
                    "action": "update",
                }))
                .with_dry_run());
            }
            let client = make_client(&ctx, &[APPOINTMENTS_RESOURCE_WRITE]).await?;
            let if_match = resolve_resource_if_match(
                &client,
                &tenant_id,
                &args.resource_id,
                args.if_match.if_match.as_deref(),
            )
            .await?;
            let resource = client
                .update_resource(
                    &tenant_id,
                    &args.resource_id,
                    patch,
                    &args.idempotency.resolve(),
                    &if_match,
                )
                .await
                .map_err(|e| match &e {
                    ClientError::Http { status, .. } if *status == 412 => client_err_with_fix(
                        e,
                        stale_version_fix(with_tenant_id(
                            format!(
                                "gddy appointments resource get --resource-id {}",
                                args.resource_id
                            ),
                            &tenant_id,
                        )),
                    ),
                    _ => client_err(e),
                })?;
            let value = serde_json::to_value(&resource)
                .map_err(|e| CliCoreError::message(format!("failed to serialize resource: {e}")))?;
            Ok(CommandResult::new(value))
        },
    )
}

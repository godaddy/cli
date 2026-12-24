use appointments_client::types;
use cli_engine::{
    CliCoreError, CommandResult, CommandSpec, NextActionParam, RuntimeCommandSpec, Tier,
};
use serde_json::json;

use crate::appointments::common::{
    IdempotencyKeyArg, TenantIdArg, client_err, follow_up, make_client, read_json_input,
    resolve_tenant_id,
};
use crate::scopes::APPOINTMENTS_RESOURCE_WRITE;

#[derive(Debug, Clone, clap::Args)]
struct CreateArgs {
    #[command(flatten)]
    tenant: TenantIdArg,
    #[command(flatten)]
    idempotency: IdempotencyKeyArg,
    /// JSON file (or `-`) with the resource fields. Run `gddy appointments resource example` for a starter.
    #[arg(long = "input", value_name = "FILE")]
    input: String,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<CreateArgs, _, _, _>(
        CommandSpec::from_args::<CreateArgs>("create", "Create a resource")
            .with_system("appointments")
            .with_tier(Tier::Mutate)
            .mutates(true)
            .handles_dry_run(true)
            .with_json_schema::<types::Resource>()
            .with_scopes(&[APPOINTMENTS_RESOURCE_WRITE]),
        |ctx, args: CreateArgs| async move {
            let tenant_id =
                resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
            let body: types::CreateResourceRequest =
                serde_json::from_value(read_json_input(&args.input)?).map_err(|e| {
                    CliCoreError::message(format!("invalid create-resource body: {e}"))
                })?;
            if ctx.dry_run() {
                return Ok(CommandResult::new(json!({
                    "tenantId": tenant_id,
                    "action": "create",
                }))
                .with_dry_run());
            }
            let client = make_client(&ctx, &[APPOINTMENTS_RESOURCE_WRITE]).await?;
            let resource = client
                .create_resource(&tenant_id, body, &args.idempotency.resolve())
                .await
                .map_err(client_err)?;
            let next = follow_up(
                "appointments resource get --resource-id <resource-id>",
                "Inspect the new resource",
                args.tenant.tenant_id.as_deref(),
            )
            .with_param(
                "resource-id",
                NextActionParam::value(resource.id.to_string()),
            );
            let value = serde_json::to_value(&resource)
                .map_err(|e| CliCoreError::message(format!("failed to serialize resource: {e}")))?;
            Ok(CommandResult::new(value).with_next_actions(vec![next]))
        },
    )
}

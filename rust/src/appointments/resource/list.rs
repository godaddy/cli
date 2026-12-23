use cli_engine::{CliCoreError, CommandResult, CommandSpec, RuntimeCommandSpec, TableColumn, Tier};

use crate::appointments::common::{
    PageArgs, TenantIdArg, client_err, make_client, resolve_tenant_id,
};
use crate::scopes::APPOINTMENTS_RESOURCE_READ;

#[derive(Debug, Clone, clap::Args)]
struct ListArgs {
    #[command(flatten)]
    tenant: TenantIdArg,
    #[command(flatten)]
    page: PageArgs,
    /// Filter by resource status.
    #[arg(long, value_name = "STATUS", value_parser = ["ACTIVE", "INACTIVE"])]
    status: Option<String>,
    /// Filter by resource type.
    #[arg(long = "type", value_name = "TYPE")]
    type_: Option<String>,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<ListArgs, _, _, _>(
        CommandSpec::from_args::<ListArgs>("list", "List resources for a tenant")
            .with_system("appointments")
            .with_tier(Tier::Read)
            .with_json_schema::<appointments_client::types::ResourcePage>()
            .with_scopes(&[APPOINTMENTS_RESOURCE_READ])
            .with_view(vec![TableColumn::new("items", "Resources").nested(vec![
                TableColumn::new("id", "Resource ID"),
                TableColumn::new("type", "Type"),
                TableColumn::new("status", "Status"),
                TableColumn::new("etag", "ETag"),
            ])])
            .with_default_fields("items"),
        |ctx, args: ListArgs| async move {
            let tenant_id =
                resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
            let client = make_client(&ctx, &[APPOINTMENTS_RESOURCE_READ]).await?;
            let page = client
                .list_resources(
                    &tenant_id,
                    args.page.page_size,
                    args.page.page_token.as_deref(),
                    args.page.total,
                    args.status.as_deref(),
                    args.type_.as_deref(),
                )
                .await
                .map_err(client_err)?;
            let value = serde_json::to_value(&page).map_err(|e| {
                CliCoreError::message(format!("failed to serialize resources: {e}"))
            })?;
            Ok(CommandResult::new(value))
        },
    )
}

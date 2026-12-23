use cli_engine::{
    CliCoreError, CommandResult, CommandSpec, NextActionParam, RuntimeCommandSpec, TableColumn,
    Tier,
};

use crate::appointments::common::{PageArgs, client_err, make_client};
use crate::next_action::next_action;
use crate::scopes::APPOINTMENTS_TENANT_READ;

#[derive(Debug, Clone, clap::Args)]
struct ListArgs {
    #[command(flatten)]
    page: PageArgs,
    /// Filter by tenant status.
    #[arg(long, value_name = "STATUS", value_parser = ["ACTIVE", "SUSPENDED"])]
    status: Option<String>,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<ListArgs, _, _, _>(
        CommandSpec::from_args::<ListArgs>("list", "List appointments tenants you can access")
            .with_system("appointments")
            .with_tier(Tier::Read)
            .with_json_schema::<appointments_client::types::TenantPage>()
            .with_scopes(&[APPOINTMENTS_TENANT_READ])
            .with_view(vec![TableColumn::new("items", "Tenants").nested(vec![
                TableColumn::new("id", "Tenant ID"),
                TableColumn::new("status", "Status"),
                TableColumn::new("etag", "ETag"),
                TableColumn::new("createdAt", "Created"),
            ])])
            .with_default_fields("items"),
        |ctx, args: ListArgs| async move {
            let client = make_client(&ctx, &[APPOINTMENTS_TENANT_READ]).await?;
            let page = client
                .list_tenants(
                    args.page.page_size,
                    args.page.page_token.as_deref(),
                    args.page.total,
                    args.status.as_deref(),
                )
                .await
                .map_err(client_err)?;
            let value = serde_json::to_value(&page)
                .map_err(|e| CliCoreError::message(format!("failed to serialize tenants: {e}")))?;
            Ok(CommandResult::new(value).with_next_actions(vec![
                next_action(
                    "appointments tenant use <tenant-id>",
                    "Select a tenant for later commands",
                )
                .with_param("tenant-id", NextActionParam::required()),
            ]))
        },
    )
}

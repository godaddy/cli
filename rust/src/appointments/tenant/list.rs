use cli_engine::{
    CliCoreError, CommandSpec, CursorConfig, NextActionParam, RuntimeCommandSpec, TableColumn, Tier,
};

use crate::appointments::common::{
    CURSOR_DEFAULT_LIMIT, CURSOR_MAX_LIMIT, TotalArg, client_err, cursor_page_size, make_client,
    paged_items_result,
};
use crate::next_action::next_action;
use crate::scopes::APPOINTMENTS_TENANT_READ;

#[derive(Debug, Clone, clap::Args)]
struct ListArgs {
    #[command(flatten)]
    total: TotalArg,
    /// Filter by workspace status.
    #[arg(long, value_name = "STATUS", value_parser = ["ACTIVE", "SUSPENDED"])]
    status: Option<String>,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<ListArgs, _, _, _>(
        CommandSpec::from_args::<ListArgs>("list", "List appointments workspaces you can access")
            .with_system("appointments")
            .with_tier(Tier::Read)
            .with_json_schema::<appointments_client::types::Tenant>()
            .with_scopes(&[APPOINTMENTS_TENANT_READ])
            .with_view(vec![
                TableColumn::new("id", "Workspace ID"),
                TableColumn::new("status", "Status"),
                TableColumn::new("etag", "ETag"),
                TableColumn::new("createdAt", "Created"),
            ])
            .with_default_fields("id,status,etag,createdAt")
            .with_cursor(CursorConfig::new(CURSOR_DEFAULT_LIMIT, CURSOR_MAX_LIMIT)),
        |ctx, args: ListArgs| async move {
            let client = make_client(&ctx, &[APPOINTMENTS_TENANT_READ]).await?;
            let page_size = cursor_page_size(ctx.middleware.cursor_limit)?;
            let page = client
                .list_tenants(
                    Some(page_size),
                    ctx.middleware.continue_token.as_deref(),
                    args.total.total,
                    args.status.as_deref(),
                )
                .await
                .map_err(client_err)?;
            let value = serde_json::to_value(&page)
                .map_err(|e| CliCoreError::message(format!("failed to serialize tenants: {e}")))?;
            Ok(
                paged_items_result(value, args.total.total)?.with_next_actions(vec![
                    next_action(
                        "appointments tenant use <tenant-id>",
                        "Select a workspace for later commands",
                    )
                    .with_param("tenant-id", NextActionParam::required()),
                ]),
            )
        },
    )
}

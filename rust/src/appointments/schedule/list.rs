use cli_engine::{CliCoreError, CommandResult, CommandSpec, RuntimeCommandSpec, TableColumn, Tier};

use crate::appointments::common::{
    PageArgs, TenantIdArg, client_err, make_client, resolve_tenant_id,
};
use crate::scopes::APPOINTMENTS_SCHEDULE_READ;

#[derive(Debug, Clone, clap::Args)]
struct ListArgs {
    #[command(flatten)]
    tenant: TenantIdArg,
    #[command(flatten)]
    page: PageArgs,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<ListArgs, _, _, _>(
        CommandSpec::from_args::<ListArgs>("list", "List schedules for a tenant")
            .with_system("appointments")
            .with_tier(Tier::Read)
            .with_json_schema::<appointments_client::types::SchedulePage>()
            .with_scopes(&[APPOINTMENTS_SCHEDULE_READ])
            .with_view(vec![TableColumn::new("items", "Schedules").nested(vec![
                TableColumn::new("id", "Schedule ID"),
                TableColumn::new("etag", "ETag"),
                TableColumn::new("createdAt", "Created"),
            ])])
            .with_default_fields("items"),
        |ctx, args: ListArgs| async move {
            let tenant_id =
                resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
            let client = make_client(&ctx, &[APPOINTMENTS_SCHEDULE_READ]).await?;
            let page = client
                .list_schedules(
                    &tenant_id,
                    args.page.page_size,
                    args.page.page_token.as_deref(),
                    args.page.total,
                )
                .await
                .map_err(client_err)?;
            let value = serde_json::to_value(&page).map_err(|e| {
                CliCoreError::message(format!("failed to serialize schedules: {e}"))
            })?;
            Ok(CommandResult::new(value))
        },
    )
}

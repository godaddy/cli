use cli_engine::{CliCoreError, CommandResult, CommandSpec, RuntimeCommandSpec, TableColumn, Tier};

use crate::appointments::common::{
    PageArgs, TenantIdArg, client_err, make_client, resolve_tenant_id,
};
use crate::scopes::APPOINTMENTS_SCHEDULE_READ;

#[derive(Debug, Clone, clap::Args)]
struct ListArgs {
    #[command(flatten)]
    tenant: TenantIdArg,
    #[arg(long = "schedule-id", value_name = "SCHEDULE_ID")]
    schedule_id: String,
    #[command(flatten)]
    page: PageArgs,
    /// Filter overrides starting at or after this time (RFC 3339).
    #[arg(long = "start-time", value_name = "RFC3339")]
    start_time: Option<String>,
    /// Filter overrides ending at or before this time (RFC 3339).
    #[arg(long = "end-time", value_name = "RFC3339")]
    end_time: Option<String>,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<ListArgs, _, _, _>(
        CommandSpec::from_args::<ListArgs>("list", "List overrides for a schedule")
            .with_system("appointments")
            .with_tier(Tier::Read)
            .with_json_schema::<appointments_client::types::ScheduleOverridePage>()
            .with_scopes(&[APPOINTMENTS_SCHEDULE_READ])
            .with_view(vec![TableColumn::new("items", "Overrides").nested(vec![
                TableColumn::new("id", "Override ID"),
                TableColumn::new("etag", "ETag"),
                TableColumn::new("createdAt", "Created"),
            ])])
            .with_default_fields("items"),
        |ctx, args: ListArgs| async move {
            let tenant_id =
                resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
            let client = make_client(&ctx, &[APPOINTMENTS_SCHEDULE_READ]).await?;
            let page = client
                .list_schedule_overrides(
                    &tenant_id,
                    &args.schedule_id,
                    args.page.page_size,
                    args.page.page_token.as_deref(),
                    args.page.total,
                    args.start_time.as_deref(),
                    args.end_time.as_deref(),
                )
                .await
                .map_err(client_err)?;
            let value = serde_json::to_value(&page).map_err(|e| {
                CliCoreError::message(format!("failed to serialize overrides: {e}"))
            })?;
            Ok(CommandResult::new(value))
        },
    )
}

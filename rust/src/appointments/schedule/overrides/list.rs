use cli_engine::{CliCoreError, CommandSpec, CursorConfig, RuntimeCommandSpec, TableColumn, Tier};

use crate::appointments::common::{
    CURSOR_DEFAULT_LIMIT, CURSOR_MAX_LIMIT, TenantIdArg, TotalArg, client_err, cursor_page_size,
    make_client, paged_items_result, resolve_tenant_id,
};
use crate::scopes::APPOINTMENTS_SCHEDULE_READ;

#[derive(Debug, Clone, clap::Args)]
struct ListArgs {
    #[command(flatten)]
    tenant: TenantIdArg,
    #[arg(long = "schedule-id", value_name = "SCHEDULE_ID")]
    schedule_id: String,
    #[command(flatten)]
    total: TotalArg,
    /// Inclusive start of a window that finds overlapping overrides (RFC 3339). Requires `--end-time`.
    #[arg(long = "start-time", value_name = "RFC3339", requires = "end_time")]
    start_time: Option<String>,
    /// Exclusive end of a window that finds overlapping overrides (RFC 3339). Requires `--start-time`.
    #[arg(long = "end-time", value_name = "RFC3339", requires = "start_time")]
    end_time: Option<String>,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<ListArgs, _, _, _>(
        CommandSpec::from_args::<ListArgs>("list", "List overrides for a schedule")
            .with_system("appointments")
            .with_tier(Tier::Read)
            .with_json_schema::<appointments_client::types::ScheduleOverride>()
            .with_scopes(&[APPOINTMENTS_SCHEDULE_READ])
            .with_view(vec![
                TableColumn::new("id", "Override ID"),
                TableColumn::new("etag", "ETag"),
                TableColumn::new("createdAt", "Created"),
            ])
            .with_default_fields("id,etag,createdAt")
            .with_cursor(CursorConfig::new(CURSOR_DEFAULT_LIMIT, CURSOR_MAX_LIMIT)),
        |ctx, args: ListArgs| async move {
            let tenant_id =
                resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
            let client = make_client(&ctx, &[APPOINTMENTS_SCHEDULE_READ]).await?;
            let page_size = cursor_page_size(ctx.middleware.cursor_limit)?;
            let page = client
                .list_schedule_overrides(
                    &tenant_id,
                    &args.schedule_id,
                    Some(page_size),
                    ctx.middleware.continue_token.as_deref(),
                    args.total.total,
                    args.start_time.as_deref(),
                    args.end_time.as_deref(),
                )
                .await
                .map_err(client_err)?;
            let value = serde_json::to_value(&page).map_err(|e| {
                CliCoreError::message(format!("failed to serialize overrides: {e}"))
            })?;
            paged_items_result(value, args.total.total)
        },
    )
}

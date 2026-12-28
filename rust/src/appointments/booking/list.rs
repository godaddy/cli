use cli_engine::{CliCoreError, CommandSpec, CursorConfig, RuntimeCommandSpec, TableColumn, Tier};

use crate::appointments::common::{
    CURSOR_DEFAULT_LIMIT, CURSOR_MAX_LIMIT, TenantIdArg, client_err, cursor_page_size, make_client,
    paged_items_result, resolve_tenant_id,
};
use crate::scopes::APPOINTMENTS_BOOKING_READ;

#[derive(Debug, Clone, clap::Args)]
struct ListArgs {
    #[command(flatten)]
    tenant: TenantIdArg,
    /// Inclusive lower bound of a booking interval filter (RFC 3339 UTC). Requires `--end-time`.
    #[arg(long = "start-time", value_name = "TIMESTAMP", requires = "end_time")]
    start_time: Option<String>,
    /// Exclusive upper bound of a booking interval filter (RFC 3339 UTC). Requires `--start-time`.
    #[arg(long = "end-time", value_name = "TIMESTAMP", requires = "start_time")]
    end_time: Option<String>,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<ListArgs, _, _, _>(
        CommandSpec::from_args::<ListArgs>("list", "List bookings for a tenant")
            .with_system("appointments")
            .with_tier(Tier::Read)
            .with_json_schema::<appointments_client::types::Booking>()
            .with_scopes(&[APPOINTMENTS_BOOKING_READ])
            .with_view(vec![
                TableColumn::new("id", "Booking ID"),
                TableColumn::new("status", "Status"),
                TableColumn::new("startTime", "Start"),
                TableColumn::new("endTime", "End"),
                TableColumn::new("etag", "ETag"),
            ])
            .with_default_fields("id,status,startTime,endTime,etag")
            .with_cursor(CursorConfig::new(CURSOR_DEFAULT_LIMIT, CURSOR_MAX_LIMIT)),
        |ctx, args: ListArgs| async move {
            let tenant_id =
                resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
            let client = make_client(&ctx, &[APPOINTMENTS_BOOKING_READ]).await?;
            let page_size = cursor_page_size(ctx.middleware.cursor_limit)?;
            let page = client
                .list_bookings(
                    &tenant_id,
                    Some(page_size),
                    ctx.middleware.continue_token.as_deref(),
                    args.start_time.as_deref(),
                    args.end_time.as_deref(),
                )
                .await
                .map_err(client_err)?;
            let value = serde_json::to_value(&page)
                .map_err(|e| CliCoreError::message(format!("failed to serialize bookings: {e}")))?;
            paged_items_result(value, false)
        },
    )
}

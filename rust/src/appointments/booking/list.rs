use cli_engine::{CliCoreError, CommandResult, CommandSpec, RuntimeCommandSpec, TableColumn, Tier};

use crate::appointments::common::{
    PageArgs, TenantIdArg, client_err, make_client, resolve_tenant_id,
};
use crate::scopes::APPOINTMENTS_BOOKING_READ;

#[derive(Debug, Clone, clap::Args)]
struct ListArgs {
    #[command(flatten)]
    tenant: TenantIdArg,
    #[command(flatten)]
    page: PageArgs,
    /// Inclusive lower bound (RFC 3339 UTC).
    #[arg(long = "start-time", value_name = "TIMESTAMP")]
    start_time: Option<String>,
    /// Exclusive upper bound (RFC 3339 UTC).
    #[arg(long = "end-time", value_name = "TIMESTAMP")]
    end_time: Option<String>,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<ListArgs, _, _, _>(
        CommandSpec::from_args::<ListArgs>("list", "List bookings for a tenant")
            .with_system("appointments")
            .with_tier(Tier::Read)
            .with_json_schema::<appointments_client::types::BookingPage>()
            .with_scopes(&[APPOINTMENTS_BOOKING_READ])
            .with_view(vec![TableColumn::new("items", "Bookings").nested(vec![
                TableColumn::new("id", "Booking ID"),
                TableColumn::new("status", "Status"),
                TableColumn::new("startTime", "Start"),
                TableColumn::new("endTime", "End"),
                TableColumn::new("etag", "ETag"),
            ])])
            .with_default_fields("items"),
        |ctx, args: ListArgs| async move {
            let tenant_id =
                resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
            let client = make_client(&ctx, &[APPOINTMENTS_BOOKING_READ]).await?;
            let page = client
                .list_bookings(
                    &tenant_id,
                    args.page.page_size,
                    args.page.page_token.as_deref(),
                    args.start_time.as_deref(),
                    args.end_time.as_deref(),
                )
                .await
                .map_err(client_err)?;
            let value = serde_json::to_value(&page)
                .map_err(|e| CliCoreError::message(format!("failed to serialize bookings: {e}")))?;
            Ok(CommandResult::new(value))
        },
    )
}

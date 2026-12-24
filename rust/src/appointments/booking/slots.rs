use appointments_client::types;
use cli_engine::{CliCoreError, CommandSpec, CursorConfig, RuntimeCommandSpec, Tier};

use crate::appointments::common::{
    CURSOR_DEFAULT_LIMIT, CURSOR_MAX_LIMIT, TenantIdArg, client_err, cursor_page_size, make_client,
    paged_items_result, read_json_input, resolve_tenant_id,
};
use crate::scopes::APPOINTMENTS_SCHEDULE_READ;

#[derive(Debug, Clone, clap::Args)]
struct SlotsArgs {
    #[command(flatten)]
    tenant: TenantIdArg,
    /// JSON file (or `-`) with the slots query. Run `gddy appointments booking example --for slots` for a starter.
    #[arg(long = "input", value_name = "FILE")]
    input: String,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<SlotsArgs, _, _, _>(
        CommandSpec::from_args::<SlotsArgs>("slots", "Find available booking slots")
            .with_system("appointments")
            .with_tier(Tier::Read)
            .with_json_schema::<types::AvailableSlot>()
            .with_scopes(&[APPOINTMENTS_SCHEDULE_READ])
            .with_cursor(CursorConfig::new(CURSOR_DEFAULT_LIMIT, CURSOR_MAX_LIMIT)),
        |ctx, args: SlotsArgs| async move {
            let tenant_id =
                resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
            let body: types::FindAvailableSlotsRequest =
                serde_json::from_value(read_json_input(&args.input)?).map_err(|e| {
                    CliCoreError::message(format!("invalid slots request body: {e}"))
                })?;
            let client = make_client(&ctx, &[APPOINTMENTS_SCHEDULE_READ]).await?;
            let page_size = cursor_page_size(ctx.middleware.cursor_limit)?;
            let page = client
                .find_available_slots(
                    &tenant_id,
                    body,
                    Some(page_size),
                    ctx.middleware.continue_token.as_deref(),
                )
                .await
                .map_err(client_err)?;
            let value = serde_json::to_value(&page)
                .map_err(|e| CliCoreError::message(format!("failed to serialize slots: {e}")))?;
            paged_items_result(value, false)
        },
    )
}

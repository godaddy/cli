use appointments_client::types;
use cli_engine::{CliCoreError, CommandSpec, CursorConfig, RuntimeCommandSpec, Tier};

use crate::appointments::common::{
    CURSOR_DEFAULT_LIMIT, CURSOR_MAX_LIMIT, TenantIdArg, client_err, cursor_page_size, make_client,
    paged_slots_result, resolve_tenant_id,
};
use crate::appointments::flags;
use crate::scopes::APPOINTMENTS_SCHEDULE_READ;

#[derive(Debug, Clone, clap::Args)]
struct SlotsArgs {
    #[command(flatten)]
    tenant: TenantIdArg,
    /// JSON file (or `-`) instead of the field flags. Run `gddy appointments booking example --for slots` for a starter.
    #[arg(
        long = "input",
        value_name = "FILE",
        conflicts_with_all = ["service_id", "start_time", "end_time"]
    )]
    input: Option<String>,
    /// Service to search. Copy the id from `gddy appointments service list`.
    #[arg(
        long = "service-id",
        value_name = "SERVICE_ID",
        required_unless_present = "input",
        conflicts_with = "input"
    )]
    service_id: Option<String>,
    /// Earliest start to include, for example 2027-01-12T15:00:00Z.
    #[arg(
        long = "start-time",
        value_name = "TIMESTAMP",
        required_unless_present = "input",
        conflicts_with = "input"
    )]
    start_time: Option<String>,
    /// Latest start to include. A slot can end after this time.
    #[arg(
        long = "end-time",
        value_name = "TIMESTAMP",
        required_unless_present = "input",
        conflicts_with = "input"
    )]
    end_time: Option<String>,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<SlotsArgs, _, _, _>(
        CommandSpec::from_args::<SlotsArgs>("slots", "Find available booking slots")
            .with_system("appointments")
            .with_tier(Tier::Read)
            .with_json_schema::<types::AvailableSlotsPage>()
            .with_scopes(&[APPOINTMENTS_SCHEDULE_READ])
            .with_cursor(CursorConfig::new(CURSOR_DEFAULT_LIMIT, CURSOR_MAX_LIMIT)),
        |ctx, args: SlotsArgs| async move {
            let tenant_id =
                resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
            let body = slots_body(&args)?;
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
            paged_slots_result(value)
        },
    )
}

fn slots_body(args: &SlotsArgs) -> cli_engine::Result<types::FindAvailableSlotsRequest> {
    if let Some(path) = args.input.as_deref() {
        return flags::from_input(path, "slots query");
    }
    flags::slots_request(
        flags::required_flag(args.service_id.as_deref(), "--service-id")?,
        flags::required_flag(args.start_time.as_deref(), "--start-time")?,
        flags::required_flag(args.end_time.as_deref(), "--end-time")?,
    )
}

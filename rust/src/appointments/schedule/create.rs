use appointments_client::types;
use cli_engine::{
    CliCoreError, CommandResult, CommandSpec, NextActionParam, RuntimeCommandSpec, Tier,
};
use serde_json::json;

use crate::appointments::common::{
    IdempotencyKeyArg, TenantIdArg, client_err, follow_up, make_client, resolve_tenant_id,
};
use crate::appointments::flags;
use crate::scopes::APPOINTMENTS_SCHEDULE_WRITE;

#[derive(Debug, Clone, clap::Args)]
struct CreateArgs {
    #[command(flatten)]
    tenant: TenantIdArg,
    #[command(flatten)]
    idempotency: IdempotencyKeyArg,
    /// JSON file (or `-`) instead of the field flags. Run `gddy appointments schedule example` for a starter.
    #[arg(
        long = "input",
        value_name = "FILE",
        conflicts_with_all = ["owner_id", "start_time", "duration", "recurrence"]
    )]
    input: Option<String>,
    /// Tenant that owns the schedule. The default is the selected tenant.
    #[arg(long = "owner-id", value_name = "TENANT_ID", conflicts_with = "input")]
    owner_id: Option<String>,
    /// First opening, in UTC, for example 2027-01-04T15:00:00Z.
    #[arg(
        long = "start-time",
        value_name = "TIMESTAMP",
        required_unless_present = "input",
        conflicts_with = "input"
    )]
    start_time: Option<String>,
    /// Length of each opening, for example PT8H (eight hours).
    #[arg(
        long = "duration",
        value_name = "DURATION",
        required_unless_present = "input",
        conflicts_with = "input"
    )]
    duration: Option<String>,
    /// When the hours repeat, for example `FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR` for weekdays.
    #[arg(
        long = "recurrence",
        value_name = "RULE",
        required_unless_present = "input",
        conflicts_with = "input"
    )]
    recurrence: Option<String>,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<CreateArgs, _, _, _>(
        CommandSpec::from_args::<CreateArgs>("create", "Create a schedule")
            .with_system("appointments")
            .with_tier(Tier::Mutate)
            .mutates(true)
            .handles_dry_run(true)
            .with_json_schema::<types::Schedule>()
            .with_scopes(&[APPOINTMENTS_SCHEDULE_WRITE]),
        |ctx, args: CreateArgs| async move {
            let tenant_id =
                resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
            let body = schedule_body(&args, &tenant_id)?;
            if ctx.dry_run() {
                return Ok(CommandResult::new(json!({
                    "tenantId": tenant_id,
                    "action": "create",
                }))
                .with_dry_run());
            }
            let client = make_client(&ctx, &[APPOINTMENTS_SCHEDULE_WRITE]).await?;
            let schedule = client
                .create_schedule(&tenant_id, body, &args.idempotency.resolve())
                .await
                .map_err(client_err)?;
            let next = follow_up(
                "appointments schedule get --schedule-id <schedule-id>",
                "Inspect the new schedule",
                args.tenant.tenant_id.as_deref(),
            )
            .with_param(
                "schedule-id",
                NextActionParam::value(schedule.id.to_string()),
            );
            let value = serde_json::to_value(&schedule)
                .map_err(|e| CliCoreError::message(format!("failed to serialize schedule: {e}")))?;
            Ok(CommandResult::new(value).with_next_actions(vec![next]))
        },
    )
}

fn schedule_body(
    args: &CreateArgs,
    tenant_id: &str,
) -> cli_engine::Result<types::CreateScheduleRequest> {
    if let Some(path) = args.input.as_deref() {
        return flags::from_input(path, "schedule");
    }
    let owner_id = args.owner_id.as_deref().unwrap_or(tenant_id);
    flags::create_schedule_request(
        owner_id,
        flags::required_flag(args.start_time.as_deref(), "--start-time")?,
        flags::required_flag(args.duration.as_deref(), "--duration")?,
        flags::required_flag(args.recurrence.as_deref(), "--recurrence")?,
    )
}

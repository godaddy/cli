use appointments_client::types;
use cli_engine::{
    CliCoreError, CommandResult, CommandSpec, NextActionParam, RuntimeCommandSpec, Tier,
};
use serde_json::json;

use crate::appointments::common::{
    IdempotencyKeyArg, TenantIdArg, client_err, follow_up, make_client, read_json_input,
    resolve_tenant_id,
};
use crate::scopes::APPOINTMENTS_SCHEDULE_WRITE;

#[derive(Debug, Clone, clap::Args)]
struct CreateArgs {
    #[command(flatten)]
    tenant: TenantIdArg,
    #[command(flatten)]
    idempotency: IdempotencyKeyArg,
    /// JSON file (or `-`) with the schedule fields. Run `gddy appointments schedule example` for a starter.
    #[arg(long = "input", value_name = "FILE")]
    input: String,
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
            let body: types::CreateScheduleRequest =
                serde_json::from_value(read_json_input(&args.input)?).map_err(|e| {
                    CliCoreError::message(format!("invalid create-schedule body: {e}"))
                })?;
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

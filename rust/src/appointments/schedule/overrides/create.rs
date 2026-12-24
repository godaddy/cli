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
    #[arg(long = "schedule-id", value_name = "SCHEDULE_ID")]
    schedule_id: String,
    #[command(flatten)]
    idempotency: IdempotencyKeyArg,
    /// JSON file (or `-`) with the override fields. Run `gddy appointments schedule overrides example` for a starter.
    #[arg(long = "input", value_name = "FILE")]
    input: String,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<CreateArgs, _, _, _>(
        CommandSpec::from_args::<CreateArgs>("create", "Create a schedule override")
            .with_system("appointments")
            .with_tier(Tier::Mutate)
            .mutates(true)
            .handles_dry_run(true)
            .with_json_schema::<types::ScheduleOverride>()
            .with_scopes(&[APPOINTMENTS_SCHEDULE_WRITE]),
        |ctx, args: CreateArgs| async move {
            let tenant_id =
                resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
            let body: types::CreateScheduleOverrideRequest =
                serde_json::from_value(read_json_input(&args.input)?).map_err(|e| {
                    CliCoreError::message(format!("invalid create-override body: {e}"))
                })?;
            if ctx.dry_run() {
                return Ok(CommandResult::new(json!({
                    "tenantId": tenant_id,
                    "scheduleId": args.schedule_id,
                    "action": "create",
                }))
                .with_dry_run());
            }
            let client = make_client(&ctx, &[APPOINTMENTS_SCHEDULE_WRITE]).await?;
            let item = client
                .create_schedule_override(
                    &tenant_id,
                    &args.schedule_id,
                    body,
                    &args.idempotency.resolve(),
                )
                .await
                .map_err(client_err)?;
            let next = follow_up(
                "appointments schedule overrides get --schedule-id <schedule-id> --override-id <override-id>",
                "Inspect the new schedule override",
                args.tenant.tenant_id.as_deref(),
            )
            .with_param("schedule-id", NextActionParam::value(args.schedule_id.clone()))
            .with_param("override-id", NextActionParam::value(item.id.to_string()));
            let value = serde_json::to_value(&item)
                .map_err(|e| CliCoreError::message(format!("failed to serialize override: {e}")))?;
            Ok(CommandResult::new(value).with_next_actions(vec![next]))
        },
    )
}

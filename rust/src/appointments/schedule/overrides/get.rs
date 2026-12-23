use cli_engine::{CliCoreError, CommandResult, CommandSpec, RuntimeCommandSpec, TableColumn, Tier};

use crate::appointments::common::{TenantIdArg, client_err, make_client, resolve_tenant_id};
use crate::scopes::APPOINTMENTS_SCHEDULE_READ;

#[derive(Debug, Clone, clap::Args)]
struct GetArgs {
    #[command(flatten)]
    tenant: TenantIdArg,
    #[arg(long = "schedule-id", value_name = "SCHEDULE_ID")]
    schedule_id: String,
    #[arg(long = "override-id", value_name = "OVERRIDE_ID")]
    override_id: String,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<GetArgs, _, _, _>(
        CommandSpec::from_args::<GetArgs>("get", "Get a schedule override by id")
            .with_system("appointments")
            .with_tier(Tier::Read)
            .with_json_schema::<appointments_client::types::ScheduleOverride>()
            .with_scopes(&[APPOINTMENTS_SCHEDULE_READ])
            .with_view(vec![
                TableColumn::new("id", "Override ID"),
                TableColumn::new("etag", "ETag"),
                TableColumn::new("updatedAt", "Updated"),
            ]),
        |ctx, args: GetArgs| async move {
            let tenant_id =
                resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
            let client = make_client(&ctx, &[APPOINTMENTS_SCHEDULE_READ]).await?;
            let item = client
                .get_schedule_override(&tenant_id, &args.schedule_id, &args.override_id)
                .await
                .map_err(client_err)?;
            let value = serde_json::to_value(&item)
                .map_err(|e| CliCoreError::message(format!("failed to serialize override: {e}")))?;
            Ok(CommandResult::new(value))
        },
    )
}

use cli_engine::{CliCoreError, CommandResult, CommandSpec, RuntimeCommandSpec, TableColumn, Tier};

use crate::appointments::common::{TenantIdArg, client_err, make_client, resolve_tenant_id};
use crate::scopes::APPOINTMENTS_SCHEDULE_READ;

#[derive(Debug, Clone, clap::Args)]
struct GetArgs {
    #[command(flatten)]
    tenant: TenantIdArg,
    #[arg(long = "service-id", value_name = "SERVICE_ID")]
    service_id: String,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<GetArgs, _, _, _>(
        CommandSpec::from_args::<GetArgs>("get", "Get a service by id")
            .with_system("appointments")
            .with_tier(Tier::Read)
            .with_json_schema::<appointments_client::types::Service>()
            .with_scopes(&[APPOINTMENTS_SCHEDULE_READ])
            .with_view(vec![
                TableColumn::new("id", "Service ID"),
                TableColumn::new("name", "Name"),
                TableColumn::new("status", "Status"),
                TableColumn::new("etag", "ETag"),
            ]),
        |ctx, args: GetArgs| async move {
            let tenant_id =
                resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
            let client = make_client(&ctx, &[APPOINTMENTS_SCHEDULE_READ]).await?;
            let service = client
                .get_service(&tenant_id, &args.service_id)
                .await
                .map_err(client_err)?;
            let value = serde_json::to_value(&service)
                .map_err(|e| CliCoreError::message(format!("failed to serialize service: {e}")))?;
            Ok(CommandResult::new(value))
        },
    )
}

use appointments_client::types;
use cli_engine::{
    CliCoreError, CommandResult, CommandSpec, NextActionParam, RuntimeCommandSpec, Tier,
};
use serde_json::json;

use crate::appointments::common::{
    IdempotencyKeyArg, TenantIdArg, client_err, follow_up, make_client, resolve_tenant_id,
};
use crate::appointments::flags::{self, resource_type};
use crate::scopes::APPOINTMENTS_RESOURCE_WRITE;

#[derive(Debug, Clone, clap::Args)]
struct CreateArgs {
    #[command(flatten)]
    tenant: TenantIdArg,
    #[command(flatten)]
    idempotency: IdempotencyKeyArg,
    /// JSON file (or `-`) instead of the field flags. Run `gddy appointments resource example` for a starter.
    #[arg(
        long = "input",
        value_name = "FILE",
        conflicts_with_all = ["name", "resource_type", "capacity", "allocation_mode", "status"]
    )]
    input: Option<String>,
    /// Display name.
    #[arg(
        long = "name",
        value_name = "NAME",
        required_unless_present = "input",
        conflicts_with = "input"
    )]
    name: Option<String>,
    /// Kind of resource, for example STAFF, ROOM, or EQUIPMENT.
    #[arg(
        long = "type",
        value_name = "TYPE",
        value_parser = resource_type,
        required_unless_present = "input",
        conflicts_with = "input"
    )]
    resource_type: Option<String>,
    /// How many bookings can use this resource at the same time. The default is 1.
    #[arg(
        long = "capacity",
        value_name = "N",
        value_parser = clap::value_parser!(u32).range(1..),
        conflicts_with = "input"
    )]
    capacity: Option<u32>,
    /// EXCLUSIVE allows one overlapping booking. SHARED allows several, up to capacity. Defaults to SHARED.
    #[arg(
        long = "allocation-mode",
        value_name = "MODE",
        value_parser = ["EXCLUSIVE", "SHARED"],
        conflicts_with = "input"
    )]
    allocation_mode: Option<String>,
    /// ACTIVE accepts new bookings. INACTIVE doesn't. The default is ACTIVE.
    #[arg(
        long = "status",
        value_name = "STATUS",
        value_parser = ["ACTIVE", "INACTIVE"],
        conflicts_with = "input"
    )]
    status: Option<String>,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<CreateArgs, _, _, _>(
        CommandSpec::from_args::<CreateArgs>("create", "Create a resource")
            .with_system("appointments")
            .with_tier(Tier::Mutate)
            .mutates(true)
            .handles_dry_run(true)
            .with_json_schema::<types::Resource>()
            .with_scopes(&[APPOINTMENTS_RESOURCE_WRITE]),
        |ctx, args: CreateArgs| async move {
            let tenant_id =
                resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
            let body = resource_body(&args)?;
            if ctx.dry_run() {
                return Ok(CommandResult::new(json!({
                    "tenantId": tenant_id,
                    "action": "create",
                }))
                .with_dry_run());
            }
            let client = make_client(&ctx, &[APPOINTMENTS_RESOURCE_WRITE]).await?;
            let resource = client
                .create_resource(&tenant_id, body, &args.idempotency.resolve())
                .await
                .map_err(client_err)?;
            let next = follow_up(
                "appointments resource get --resource-id <resource-id>",
                "Inspect the new resource",
                args.tenant.tenant_id.as_deref(),
            )
            .with_param(
                "resource-id",
                NextActionParam::value(resource.id.to_string()),
            );
            let value = serde_json::to_value(&resource)
                .map_err(|e| CliCoreError::message(format!("failed to serialize resource: {e}")))?;
            Ok(CommandResult::new(value).with_next_actions(vec![next]))
        },
    )
}

fn resource_body(args: &CreateArgs) -> cli_engine::Result<types::CreateResourceRequest> {
    if let Some(path) = args.input.as_deref() {
        return flags::from_input(path, "resource");
    }
    flags::create_resource_request(
        flags::required_flag(args.name.as_deref(), "--name")?,
        flags::required_flag(args.resource_type.as_deref(), "--type")?,
        args.capacity,
        args.allocation_mode.as_deref(),
        args.status.as_deref(),
    )
}

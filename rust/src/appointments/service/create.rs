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
    /// JSON file (or `-`) instead of the field flags. Run `gddy appointments service example` for a starter.
    #[arg(
        long = "input",
        value_name = "FILE",
        conflicts_with_all = [
            "name",
            "duration",
            "approval_mode",
            "status",
            "resource_ids",
            "min_quantity",
            "max_quantity",
            "capacity_units"
        ]
    )]
    input: Option<String>,
    /// Display name.
    #[arg(long = "name", value_name = "NAME", conflicts_with = "input")]
    name: Option<String>,
    /// How long the appointment lasts, for example PT30M (30 minutes) or PT1H (one hour).
    #[arg(
        long = "duration",
        value_name = "DURATION",
        required_unless_present = "input",
        conflicts_with = "input"
    )]
    duration: Option<String>,
    /// AUTOMATIC confirms a reservation directly. MANUAL needs an approval step. The default is AUTOMATIC.
    #[arg(
        long = "approval-mode",
        value_name = "MODE",
        value_parser = ["AUTOMATIC", "MANUAL"],
        conflicts_with = "input"
    )]
    approval_mode: Option<String>,
    /// ACTIVE accepts new bookings. INACTIVE doesn't. The default is ACTIVE.
    #[arg(
        long = "status",
        value_name = "STATUS",
        value_parser = ["ACTIVE", "INACTIVE"],
        conflicts_with = "input"
    )]
    status: Option<String>,
    /// Resource this service needs. Repeat this flag for another resource. Copy the id from `gddy appointments resource list`.
    #[arg(
        long = "resource-id",
        value_name = "RESOURCE_ID",
        required_unless_present = "input",
        conflicts_with = "input"
    )]
    resource_ids: Vec<String>,
    /// Fewest distinct resources this requirement needs. The default is 1.
    #[arg(
        long = "min-quantity",
        value_name = "N",
        value_parser = clap::value_parser!(u32).range(1..),
        conflicts_with = "input"
    )]
    min_quantity: Option<u32>,
    /// Most distinct resources this requirement allows. Defaults to `--min-quantity` when omitted.
    #[arg(
        long = "max-quantity",
        value_name = "N",
        value_parser = clap::value_parser!(u32).range(1..),
        conflicts_with = "input"
    )]
    max_quantity: Option<u32>,
    /// Capacity units taken from each selected resource for the whole booking. The default is 1.
    #[arg(
        long = "capacity-units",
        value_name = "N",
        value_parser = clap::value_parser!(u32).range(1..),
        conflicts_with = "input"
    )]
    capacity_units: Option<u32>,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<CreateArgs, _, _, _>(
        CommandSpec::from_args::<CreateArgs>("create", "Create a service")
            .with_system("appointments")
            .with_tier(Tier::Mutate)
            .mutates(true)
            .handles_dry_run(true)
            .with_json_schema::<types::Service>()
            .with_scopes(&[APPOINTMENTS_SCHEDULE_WRITE]),
        |ctx, args: CreateArgs| async move {
            let tenant_id =
                resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
            let body = service_body(&args)?;
            if ctx.dry_run() {
                return Ok(CommandResult::new(json!({
                    "tenantId": tenant_id,
                    "action": "create",
                }))
                .with_dry_run());
            }
            let client = make_client(&ctx, &[APPOINTMENTS_SCHEDULE_WRITE]).await?;
            let service = client
                .create_service(&tenant_id, body, &args.idempotency.resolve())
                .await
                .map_err(client_err)?;
            let next = follow_up(
                "appointments service get --service-id <service-id>",
                "Inspect the new service",
                args.tenant.tenant_id.as_deref(),
            )
            .with_param("service-id", NextActionParam::value(service.id.to_string()));
            let value = serde_json::to_value(&service)
                .map_err(|e| CliCoreError::message(format!("failed to serialize service: {e}")))?;
            Ok(CommandResult::new(value).with_next_actions(vec![next]))
        },
    )
}

fn service_body(args: &CreateArgs) -> cli_engine::Result<types::CreateServiceRequest> {
    if let Some(path) = args.input.as_deref() {
        return flags::from_input(path, "service");
    }
    flags::create_service_request(
        args.name.as_deref(),
        flags::required_flag(args.duration.as_deref(), "--duration")?,
        args.approval_mode.as_deref(),
        args.status.as_deref(),
        &args.resource_ids,
        flags::ServiceRequirementQuantities {
            min_quantity: args.min_quantity,
            max_quantity: args.max_quantity,
            capacity_units: args.capacity_units,
        },
    )
}

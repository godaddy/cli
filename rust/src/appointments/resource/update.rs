use cli_engine::{CliCoreError, CommandResult, CommandSpec, RuntimeCommandSpec, Tier};
use serde_json::{Value, json};

use crate::appointments::common::{
    IdempotencyKeyArg, IfMatchArg, TenantIdArg, make_client, map_version_conflict, read_json_input,
    require_if_match_for_idempotent_retry, resolve_resource_if_match, resolve_tenant_id,
    with_tenant_id,
};
use crate::appointments::flags;
use crate::scopes::{APPOINTMENTS_RESOURCE_READ, APPOINTMENTS_RESOURCE_WRITE};

const SCOPES: &[&str] = &[APPOINTMENTS_RESOURCE_READ, APPOINTMENTS_RESOURCE_WRITE];

#[derive(Debug, Clone, clap::Args)]
struct UpdateArgs {
    #[command(flatten)]
    tenant: TenantIdArg,
    /// Resource to update. Copy the id from `gddy appointments resource list`.
    #[arg(long = "resource-id", value_name = "RESOURCE_ID")]
    resource_id: String,
    #[command(flatten)]
    if_match: IfMatchArg,
    #[command(flatten)]
    idempotency: IdempotencyKeyArg,
    /// File of field changes (or `-` for stdin) instead of the field flags.
    #[arg(
        long = "patch-file",
        value_name = "FILE",
        conflicts_with_all = ["name", "status", "capacity", "allocation_mode"]
    )]
    patch_file: Option<String>,
    /// New display name.
    #[arg(long = "name", value_name = "NAME", conflicts_with = "patch_file")]
    name: Option<String>,
    /// ACTIVE accepts new bookings. INACTIVE doesn't.
    #[arg(
        long = "status",
        value_name = "STATUS",
        value_parser = ["ACTIVE", "INACTIVE"],
        conflicts_with = "patch_file"
    )]
    status: Option<String>,
    /// How many bookings can use this resource at the same time. Minimum 1.
    #[arg(
        long = "capacity",
        value_name = "N",
        value_parser = clap::value_parser!(u32).range(1..),
        conflicts_with = "patch_file"
    )]
    capacity: Option<u32>,
    /// EXCLUSIVE allows one overlapping booking. SHARED allows several, up to capacity.
    #[arg(
        long = "allocation-mode",
        value_name = "MODE",
        value_parser = ["EXCLUSIVE", "SHARED"],
        conflicts_with = "patch_file"
    )]
    allocation_mode: Option<String>,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<UpdateArgs, _, _, _>(
        CommandSpec::from_args::<UpdateArgs>("update", "Update a resource")
            .with_system("appointments")
            .with_tier(Tier::Mutate)
            .mutates(true)
            .handles_dry_run(true)
            .with_json_schema::<appointments_client::types::Resource>()
            .with_scopes(SCOPES),
        |ctx, args: UpdateArgs| async move {
            let tenant_id =
                resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
            let patch = resource_patch(&args)?;
            crate::appointments::client::parse_json_patch(patch.clone())
                .map_err(crate::appointments::common::client_err)?;
            let client = make_client(&ctx, SCOPES).await?;
            require_if_match_for_idempotent_retry(
                args.if_match.if_match.as_deref(),
                args.idempotency.idempotency_key.as_deref(),
            )?;
            let if_match = resolve_resource_if_match(
                &client,
                &tenant_id,
                &args.resource_id,
                args.if_match.if_match.as_deref(),
            )
            .await?;
            if ctx.dry_run() {
                return Ok(CommandResult::new(json!({
                    "tenantId": tenant_id,
                    "resourceId": args.resource_id,
                    "action": "update",
                }))
                .with_dry_run());
            }
            let resource = client
                .update_resource(
                    &tenant_id,
                    &args.resource_id,
                    patch,
                    &args.idempotency.resolve(),
                    &if_match,
                )
                .await
                .map_err(|error| {
                    map_version_conflict(
                        error,
                        with_tenant_id(
                            format!(
                                "gddy appointments resource get --resource-id {}",
                                args.resource_id
                            ),
                            &tenant_id,
                        ),
                    )
                })?;
            let value = serde_json::to_value(&resource)
                .map_err(|e| CliCoreError::message(format!("failed to serialize resource: {e}")))?;
            Ok(CommandResult::new(value))
        },
    )
}

fn resource_patch(args: &UpdateArgs) -> cli_engine::Result<Value> {
    if let Some(path) = args.patch_file.as_deref() {
        return read_json_input(path);
    }
    let patch = flags::replace_ops(&[
        ("/name", args.name.clone().map(Value::String)),
        ("/status", args.status.clone().map(Value::String)),
        ("/capacity", args.capacity.map(|capacity| json!(capacity))),
        (
            "/allocationMode",
            args.allocation_mode.clone().map(Value::String),
        ),
    ]);
    flags::require_changes(&patch, "--name, --status, --capacity, or --allocation-mode")?;
    Ok(patch)
}

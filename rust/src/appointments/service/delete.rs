use cli_engine::{CommandResult, CommandSpec, RuntimeCommandSpec, Tier};
use serde_json::json;

use crate::appointments::common::{
    IdempotencyKeyArg, IfMatchArg, TenantIdArg, make_client, map_version_conflict,
    require_if_match_for_idempotent_retry, resolve_service_if_match, resolve_tenant_id,
    with_tenant_id,
};
use crate::scopes::{APPOINTMENTS_SCHEDULE_DELETE, APPOINTMENTS_SCHEDULE_READ};

const SCOPES: &[&str] = &[APPOINTMENTS_SCHEDULE_READ, APPOINTMENTS_SCHEDULE_DELETE];

#[derive(Debug, Clone, clap::Args)]
struct DeleteArgs {
    #[command(flatten)]
    tenant: TenantIdArg,
    #[arg(long = "service-id", value_name = "SERVICE_ID")]
    service_id: String,
    #[command(flatten)]
    if_match: IfMatchArg,
    #[command(flatten)]
    idempotency: IdempotencyKeyArg,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<DeleteArgs, _, _, _>(
        CommandSpec::from_args::<DeleteArgs>("delete", "Delete a service")
            .with_system("appointments")
            .with_tier(Tier::Destructive)
            .mutates(true)
            .handles_dry_run(true)
            .with_scopes(SCOPES),
        |ctx, args: DeleteArgs| async move {
            let tenant_id =
                resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
            let client = make_client(&ctx, SCOPES).await?;
            require_if_match_for_idempotent_retry(
                args.if_match.if_match.as_deref(),
                args.idempotency.idempotency_key.as_deref(),
            )?;
            let if_match = resolve_service_if_match(
                &client,
                &tenant_id,
                &args.service_id,
                args.if_match.if_match.as_deref(),
            )
            .await?;
            if ctx.dry_run() {
                return Ok(CommandResult::new(json!({
                    "tenantId": tenant_id,
                    "serviceId": args.service_id,
                    "action": "delete",
                }))
                .with_dry_run());
            }
            client
                .delete_service(
                    &tenant_id,
                    &args.service_id,
                    &args.idempotency.resolve(),
                    &if_match,
                )
                .await
                .map_err(|error| {
                    map_version_conflict(
                        error,
                        with_tenant_id(
                            format!(
                                "gddy appointments service get --service-id {}",
                                args.service_id
                            ),
                            &tenant_id,
                        ),
                    )
                })?;
            Ok(CommandResult::new(json!({
                "tenantId": tenant_id,
                "serviceId": args.service_id,
                "action": "deleted",
            })))
        },
    )
}

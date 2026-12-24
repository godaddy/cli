use cli_engine::{CommandResult, CommandSpec, RuntimeCommandSpec, Tier};
use serde_json::json;

use crate::appointments::client::ClientError;
use crate::appointments::common::{
    IdempotencyKeyArg, IfMatchArg, TenantIdArg, client_err, client_err_with_fix, make_client,
    resolve_service_if_match, resolve_tenant_id, stale_version_fix, with_tenant_id,
};
use crate::scopes::APPOINTMENTS_SCHEDULE_DELETE;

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
            .with_scopes(&[APPOINTMENTS_SCHEDULE_DELETE]),
        |ctx, args: DeleteArgs| async move {
            let tenant_id =
                resolve_tenant_id(&ctx.middleware.env, args.tenant.tenant_id.as_deref())?;
            if ctx.dry_run() {
                return Ok(CommandResult::new(json!({
                    "tenantId": tenant_id,
                    "serviceId": args.service_id,
                    "action": "delete",
                }))
                .with_dry_run());
            }
            let client = make_client(&ctx, &[APPOINTMENTS_SCHEDULE_DELETE]).await?;
            let if_match = resolve_service_if_match(
                &client,
                &tenant_id,
                &args.service_id,
                args.if_match.if_match.as_deref(),
            )
            .await?;
            client
                .delete_service(
                    &tenant_id,
                    &args.service_id,
                    &args.idempotency.resolve(),
                    &if_match,
                )
                .await
                .map_err(|e| match &e {
                    ClientError::Http { status, .. } if *status == 412 => client_err_with_fix(
                        e,
                        stale_version_fix(with_tenant_id(
                            format!(
                                "gddy appointments service get --service-id {}",
                                args.service_id
                            ),
                            &tenant_id,
                        )),
                    ),
                    _ => client_err(e),
                })?;
            Ok(CommandResult::new(json!({
                "tenantId": tenant_id,
                "serviceId": args.service_id,
                "action": "deleted",
            })))
        },
    )
}

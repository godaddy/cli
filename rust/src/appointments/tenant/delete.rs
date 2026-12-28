use cli_engine::{CommandResult, CommandSpec, RuntimeCommandSpec, Tier};
use serde_json::json;

use crate::appointments::common::{
    IdempotencyKeyArg, IfMatchArg, TenantIdArg, make_client, map_version_conflict,
    require_if_match_for_idempotent_retry, resolve_tenant_id, resolve_tenant_if_match,
    with_tenant_id,
};
use crate::scopes::{APPOINTMENTS_TENANT_DELETE, APPOINTMENTS_TENANT_READ};

const SCOPES: &[&str] = &[APPOINTMENTS_TENANT_READ, APPOINTMENTS_TENANT_DELETE];

#[derive(Debug, Clone, clap::Args)]
struct DeleteArgs {
    #[command(flatten)]
    tenant: TenantIdArg,
    #[command(flatten)]
    if_match: IfMatchArg,
    #[command(flatten)]
    idempotency: IdempotencyKeyArg,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<DeleteArgs, _, _, _>(
        CommandSpec::from_args::<DeleteArgs>("delete", "Delete a tenant")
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
            let if_match =
                resolve_tenant_if_match(&client, &tenant_id, args.if_match.if_match.as_deref())
                    .await?;
            if ctx.dry_run() {
                return Ok(CommandResult::new(json!({
                    "tenantId": tenant_id,
                    "action": "delete",
                }))
                .with_dry_run());
            }
            client
                .delete_tenant(&tenant_id, &args.idempotency.resolve(), &if_match)
                .await
                .map_err(|error| {
                    map_version_conflict(
                        error,
                        with_tenant_id("gddy appointments tenant get", &tenant_id),
                    )
                })?;
            Ok(CommandResult::new(json!({
                "tenantId": tenant_id,
                "action": "deleted",
            })))
        },
    )
}

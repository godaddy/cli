use cli_engine::{CommandResult, CommandSpec, RuntimeCommandSpec, Tier};
use serde_json::json;

use crate::appointments::common::{client_err, make_client};
use crate::appointments::context::{self, TenantEntry, TenantIdInput};
use crate::error::GddyError;
use crate::next_action::next_action;
use crate::scopes::APPOINTMENTS_TENANT_READ;

#[derive(Debug, Clone, clap::Args)]
struct UseArgs {
    /// Workspace (tenant ID) to work on from now on for this environment.
    #[arg(value_name = "TENANT_ID")]
    tenant_id: String,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<UseArgs, _, _, _>(
        CommandSpec::from_args::<UseArgs>("use", "Select the default appointments workspace")
            .with_system("appointments")
            .with_tier(Tier::Mutate)
            .mutates(true)
            .handles_dry_run(true)
            .with_scopes(&[APPOINTMENTS_TENANT_READ]),
        |ctx, args: UseArgs| async move {
            let env = ctx.middleware.env.clone();
            let tenant_id = context::lookup(&env, Some(&args.tenant_id), TenantIdInput::Argument)?
                .map(|resolved| resolved.tenant_id)
                .ok_or_else(|| GddyError::validation("tenant id is required").into_cli_error())?;
            let client = make_client(&ctx, &[APPOINTMENTS_TENANT_READ]).await?;
            let tenant = client.get_tenant(&tenant_id).await.map_err(client_err)?;
            if ctx.dry_run() {
                context::check_can_save()?;
                return Ok(CommandResult::new(json!({
                    "tenantId": tenant_id,
                    "environment": env,
                    "action": "use",
                }))
                .with_dry_run());
            }
            context::save_tenant(
                &env,
                TenantEntry {
                    tenant_id: tenant_id.clone(),
                },
            )?;
            Ok(CommandResult::new(json!({
                "tenantId": tenant_id,
                "status": tenant.status.to_string(),
                "environment": env,
                "action": "selected",
            }))
            .with_next_actions(vec![next_action(
                "appointments tenant current",
                "Confirm the selected tenant",
            )]))
        },
    )
}

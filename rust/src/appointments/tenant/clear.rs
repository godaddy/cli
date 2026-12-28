use cli_engine::{CommandResult, CommandSpec, RuntimeCommandSpec, Tier};
use serde_json::json;

use crate::appointments::context;

#[derive(Debug, Clone, clap::Args)]
struct ClearArgs {}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<ClearArgs, _, _, _>(
        CommandSpec::from_args::<ClearArgs>(
            "clear",
            "Clear the saved appointments tenant for this environment",
        )
        .with_system("appointments")
        .with_tier(Tier::Mutate)
        .mutates(true)
        .handles_dry_run(true)
        .no_auth(true),
        |ctx, _args: ClearArgs| async move {
            let env = ctx.middleware.env.clone();
            if ctx.dry_run() {
                let saved = context::saved_tenant(&env)?;
                return Ok(CommandResult::new(json!({
                    "environment": env,
                    "tenantId": saved.map(|e| e.tenant_id),
                    "action": "clear",
                }))
                .with_dry_run());
            }
            let removed = context::clear_tenant(&env)?;
            Ok(CommandResult::new(json!({
                "environment": env,
                "tenantId": removed.map(|e| e.tenant_id),
                "action": "cleared",
            })))
        },
    )
}

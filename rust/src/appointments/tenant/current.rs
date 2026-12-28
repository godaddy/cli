use cli_engine::{CommandResult, CommandSpec, RuntimeCommandSpec, Tier};
use serde_json::json;

use crate::appointments::context::{self, TenantIdInput};

#[derive(Debug, Clone, clap::Args)]
struct CurrentArgs {}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<CurrentArgs, _, _, _>(
        CommandSpec::from_args::<CurrentArgs>(
            "current",
            "Show the selected appointments tenant for this environment",
        )
        .with_system("appointments")
        .with_tier(Tier::Read)
        .no_auth(true),
        |ctx, _args: CurrentArgs| async move {
            let env = ctx.middleware.env.clone();
            let resolved = context::lookup(&env, None, TenantIdInput::Flag)?;
            Ok(CommandResult::new(match resolved {
                Some(resolved) => json!({
                    "selected": true,
                    "tenantId": resolved.tenant_id,
                    "environment": env,
                    "source": resolved.source.as_str(),
                }),
                None => json!({
                    "selected": false,
                    "environment": env,
                }),
            }))
        },
    )
}

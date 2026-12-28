use appointments_client::types;
use cli_engine::{
    CliCoreError, CommandResult, CommandSpec, NextActionParam, RuntimeCommandSpec, Tier,
};
use serde_json::json;

use crate::appointments::common::{IdempotencyKeyArg, client_err, make_client, read_json_input};
use crate::next_action::next_action;
use crate::scopes::APPOINTMENTS_TENANT_WRITE;

#[derive(Debug, Clone, clap::Args)]
struct CreateArgs {
    /// JSON file (or `-` for stdin) with optional tenant fields, for example a contact.
    #[arg(long = "input", value_name = "FILE")]
    input: Option<String>,
    #[command(flatten)]
    idempotency: IdempotencyKeyArg,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<CreateArgs, _, _, _>(
        CommandSpec::from_args::<CreateArgs>("create", "Create an appointments tenant")
            .with_system("appointments")
            .with_tier(Tier::Mutate)
            .mutates(true)
            .handles_dry_run(true)
            .with_json_schema::<types::Tenant>()
            .with_scopes(&[APPOINTMENTS_TENANT_WRITE]),
        |ctx, args: CreateArgs| async move {
            let had_input = args.input.is_some();
            let body = match args.input.as_deref() {
                Some(path) => {
                    let value = read_json_input(path)?;
                    serde_json::from_value::<types::CreateTenantRequest>(value).map_err(|e| {
                        CliCoreError::message(format!("invalid create-tenant body: {e}"))
                    })?
                }
                None => types::CreateTenantRequest::default(),
            };
            if ctx.dry_run() {
                let mut payload = json!({ "action": "create" });
                if had_input {
                    payload["body"] = serde_json::to_value(&body).map_err(|e| {
                        CliCoreError::message(format!("failed to serialize request: {e}"))
                    })?;
                }
                return Ok(CommandResult::new(payload).with_dry_run());
            }
            let client = make_client(&ctx, &[APPOINTMENTS_TENANT_WRITE]).await?;
            let tenant = client
                .create_tenant(body, &args.idempotency.resolve())
                .await
                .map_err(client_err)?;
            let next = {
                let id = tenant.id.to_string();
                next_action(
                    "appointments tenant use <tenant-id>",
                    "Select this tenant for later commands",
                )
                .with_param("tenant-id", NextActionParam::value(id))
            };
            let value = serde_json::to_value(&tenant)
                .map_err(|e| CliCoreError::message(format!("failed to serialize tenant: {e}")))?;
            Ok(CommandResult::new(value).with_next_actions(vec![next]))
        },
    )
}

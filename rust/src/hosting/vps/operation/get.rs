use cli_engine::{
    CommandResult, CommandSpec, NextAction, NextActionParam, RuntimeCommandSpec, Tier,
};
use serde_json::Value;

use crate::error::GddyError;
use crate::hosting::client::ClientError;
use crate::hosting::common::{HostingServerOperation, make_client, server_client_err};
use crate::next_action::next_action;
use crate::scopes::HOSTING_SERVER_READ as SERVER_READ;

#[derive(Debug, Clone, clap::Args)]
struct OperationGetArgs {
    /// Server ID, as shown by `hosting vps list`.
    #[arg(long = "server-id", value_name = "SERVER_ID", value_parser = super::super::input::server_id)]
    server_id: String,

    /// Operation ID returned by start, stop or restart.
    #[arg(long = "operation-id", value_name = "OPERATION_ID", value_parser = super::super::input::operation_id)]
    operation_id: String,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<OperationGetArgs, _, _, _>(
        CommandSpec::from_args::<OperationGetArgs>("get", "Show the state of a server operation")
            .with_long(
                "Show the state of an operation started by `hosting vps start`, `stop` or \
                 `restart`: PENDING, IN_PROGRESS, COMPLETED or FAILED. A FAILED operation \
                 carries the reason.",
            )
            .with_system("hosting")
            .with_tier(Tier::Read)
            .with_scopes(&[SERVER_READ])
            .with_default_fields("operationId,type,status,createdAt,completedAt")
            .with_output_schema::<HostingServerOperation>(),
        |ctx, args: OperationGetArgs| async move {
            let client = make_client(&ctx, &[SERVER_READ]).await?;
            let data = client
                .get_server_operation(&args.server_id, &args.operation_id)
                .await
                .map_err(|e| operation_client_err(e, &args.server_id, &args.operation_id))?;
            let actions = next_actions(&data, &args.server_id, &args.operation_id);
            Ok(CommandResult::new(data).with_next_actions(actions))
        },
    )
}

/// A `404` here means the operation is missing. Other failures read as they
/// do for the server commands.
fn operation_client_err(
    e: ClientError,
    server_id: &str,
    operation_id: &str,
) -> cli_engine::CliCoreError {
    if matches!(e, ClientError::Http { status: 404, .. }) {
        return GddyError::not_found(format!(
            "No operation {operation_id} on server {server_id}."
        ))
        .with_fix(format!(
            "Operation IDs come from start, stop or restart. Check the server's status with: gddy hosting vps get --server-id {server_id}"
        ))
        .with_system("hosting")
        .into_cli_error();
    }
    server_client_err(e, server_id)
}

fn next_actions(data: &Value, server_id: &str, operation_id: &str) -> Vec<NextAction> {
    let server = NextActionParam::value(server_id);
    if super::super::power::is_finished(data) {
        let description = if data["status"] == "FAILED" {
            "Check the server state, then retry the action"
        } else {
            "Show the server"
        };
        return vec![
            next_action("hosting vps get --server-id <server-id>", description)
                .with_param("server-id", server),
        ];
    }
    vec![
        next_action(
            "hosting vps operation get --server-id <server-id> --operation-id <operation-id>",
            "Still running. Check again in a few seconds",
        )
        .with_param("server-id", server)
        .with_param("operation-id", NextActionParam::value(operation_id)),
    ]
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_running_operation_points_back_at_itself() {
        let actions = next_actions(&json!({ "status": "IN_PROGRESS" }), "VPS-phx3-a", "7");
        assert!(actions[0].command.contains("operation get"));
    }

    #[test]
    fn a_finished_operation_points_at_the_server() {
        for status in ["COMPLETED", "FAILED"] {
            let actions = next_actions(&json!({ "status": status }), "VPS-phx3-a", "7");
            assert!(actions[0].command.contains("vps get"), "{status}");
        }
    }

    fn http(status: u16) -> ClientError {
        ClientError::Http {
            status,
            body: String::new(),
            retry_after: None,
        }
    }

    #[test]
    fn a_missing_operation_does_not_point_at_the_server_list() {
        let err = operation_client_err(http(404), "VPS-phx3-a", "12");
        let env = cli_engine::build_error_envelope(&err, "hosting");
        assert_eq!(
            env.error.as_ref().map(|e| e.message.as_str()),
            Some("No operation 12 on server VPS-phx3-a.")
        );
        let fix = env.fix.unwrap_or_default();
        assert!(
            fix.contains("gddy hosting vps get --server-id VPS-phx3-a"),
            "{fix}"
        );
        assert!(!fix.contains("vps list"), "{fix}");
    }

    #[test]
    fn other_failures_read_like_the_server_commands() {
        let err = operation_client_err(http(409), "VPS-phx3-a", "12");
        let env = cli_engine::build_error_envelope(&err, "hosting");
        assert_eq!(
            env.error.as_ref().map(|e| e.code.as_str()),
            Some("CONFLICT")
        );
    }
}

//! Shared start, stop and restart flow: confirm gate, request, then wait.
use std::future::Future;
use std::time::Duration;

use cli_engine::{CommandContext, CommandResult, NextActionParam};
use serde_json::Value;

use crate::error::GddyError;
use crate::hosting::client::{ClientError, HostingClient};
use crate::hosting::common::{client_err_with_fix, empty_auth_err, make_client, server_client_err};
use crate::next_action::next_action;
use crate::scopes::{HOSTING_SERVER_EXECUTE as SERVER_EXECUTE, HOSTING_SERVER_READ as SERVER_READ};

const POLL_EVERY: Duration = Duration::from_secs(5);
const GIVE_UP_AFTER: Duration = Duration::from_secs(15 * 60);

/// Shown where an AI assistant driving `stop` or `restart` might look: the
/// command help, the missing `--confirm` error and the `get` next steps.
pub(super) const AGENT_POWER_CONFIRMATION_INSTRUCTIONS: &str = "AI assistants: Before using --confirm, tell the user which server will go offline \
    and get their explicit yes. Do not infer it from a request to look at a server or to fix a problem.";

#[derive(Debug, Clone, Copy)]
pub(super) enum Power {
    Start,
    Stop,
    Restart,
}

impl Power {
    fn path(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Restart => "restart",
        }
    }

    /// Why the action needs `--confirm`; `None` when it does not.
    pub(super) fn warning(self) -> Option<&'static str> {
        match self {
            Self::Start => None,
            Self::Stop => Some("Stopping this server will also stop all services running on it."),
            Self::Restart => {
                Some("Restarting this server will temporarily stop it and all running services.")
            }
        }
    }
}

/// Stop and restart send nothing without `--confirm`.
/// `show_agent_note` is `false` for `--output human`: a person at their own
/// terminal doesn't need to be told to ask themselves.
pub(super) fn require_confirm(
    power: Power,
    confirm: bool,
    show_agent_note: bool,
) -> cli_engine::Result<()> {
    match power.warning() {
        Some(warning) if !confirm => {
            let note = if show_agent_note {
                format!(" {AGENT_POWER_CONFIRMATION_INSTRUCTIONS}")
            } else {
                String::new()
            };
            Err(GddyError::validation(format!(
                "{warning}\n\nRun the command again with --confirm to proceed.{note}"
            ))
            .with_fix("Confirm with the user, then run the command again with --confirm.")
            .into_cli_error())
        }
        _ => Ok(()),
    }
}

pub(super) async fn run(
    ctx: &CommandContext,
    power: Power,
    server_id: String,
    confirm: bool,
    no_wait: bool,
) -> cli_engine::Result<CommandResult> {
    require_confirm(power, confirm, ctx.middleware.output_format != "human")?;
    let client = make_client(ctx, &[SERVER_EXECUTE, SERVER_READ]).await?;
    let started = send(&client, &server_id, power).await?;
    let operation_id = operation_id_of(power, &started)?;
    if no_wait {
        return Ok(outcome(&server_id, started));
    }
    let done = wait_until_done(
        started,
        || client.get_server_operation(&server_id, &operation_id),
        POLL_EVERY,
        GIVE_UP_AFTER,
    )
    .await
    .map_err(|e| match e {
        WaitError::Client(e) => poll_failed(e, &server_id, &operation_id),
        WaitError::TimedOut => timed_out(&server_id, &operation_id),
    })?;
    if done["status"] == "FAILED" {
        return Err(failed(&server_id, &done));
    }
    Ok(outcome(&server_id, done))
}

/// Sends the power action. A 404 points at `hosting vps list`.
async fn send(client: &HostingClient, server_id: &str, power: Power) -> cli_engine::Result<Value> {
    client
        .server_action(server_id, power.path())
        .await
        .map_err(|e| server_client_err(e, server_id))
}

pub(super) enum WaitError {
    Client(ClientError),
    TimedOut,
}

/// Polls `fetch` until the operation is COMPLETED or FAILED.
pub(super) async fn wait_until_done<F, Fut>(
    first: Value,
    mut fetch: F,
    every: Duration,
    give_up_after: Duration,
) -> Result<Value, WaitError>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<Value, ClientError>>,
{
    let started = std::time::Instant::now();
    let mut current = first;
    while !is_finished(&current) {
        if started.elapsed() >= give_up_after {
            return Err(WaitError::TimedOut);
        }
        tokio::time::sleep(every).await;
        current = fetch().await.map_err(WaitError::Client)?;
    }
    Ok(current)
}

pub(super) fn is_finished(operation: &Value) -> bool {
    matches!(operation["status"].as_str(), Some("COMPLETED" | "FAILED"))
}

/// The accepted operation's ID; an empty 202 means nothing was confirmed.
fn operation_id_of(power: Power, accepted: &Value) -> cli_engine::Result<String> {
    match accepted["operationId"].as_str() {
        Some(id) if !id.is_empty() => Ok(id.to_owned()),
        _ => Err(GddyError::unexpected(format!(
            "the {} request returned no operation ID",
            power.path()
        ))
        .with_fix("Check the server's status with: gddy hosting vps get --server-id <server-id>")
        .into_cli_error()),
    }
}

/// Command that checks the operation; repeating the action could repeat the reboot.
fn check_operation_fix(server_id: &str, operation_id: &str) -> String {
    format!(
        "Run: gddy hosting vps operation get --server-id {server_id} --operation-id {operation_id} (do not repeat the original command, it can reboot the server again)"
    )
}

fn poll_failed(e: ClientError, server_id: &str, operation_id: &str) -> cli_engine::CliCoreError {
    let check = check_operation_fix(server_id, operation_id);
    match empty_auth_err(&e) {
        Some(err) => err
            .with_fix(format!("Run: gddy auth login. Then {check}"))
            .into_cli_error(),
        None => client_err_with_fix(e, check),
    }
}

fn timed_out(server_id: &str, operation_id: &str) -> cli_engine::CliCoreError {
    GddyError::unexpected("still running after 15 minutes; check with operation get")
        .with_fix(check_operation_fix(server_id, operation_id))
        .into_cli_error()
}

fn failed(server_id: &str, operation: &Value) -> cli_engine::CliCoreError {
    let reason = operation["error"]["details"][0]["issue"]
        .as_str()
        .or_else(|| operation["error"]["message"].as_str())
        .unwrap_or("unknown");
    GddyError::unexpected(format!(
        "operation {} ({}) failed: {reason}",
        operation["operationId"].as_str().unwrap_or_default(),
        operation["type"].as_str().unwrap_or_default(),
    ))
    .with_fix(format!(
        "Check the server's status with: gddy hosting vps get --server-id {server_id}, then retry"
    ))
    .into_cli_error()
}

fn outcome(server_id: &str, operation: Value) -> CommandResult {
    let actions = if is_finished(&operation) {
        vec![
            next_action("hosting vps get --server-id <server-id>", "Show the server")
                .with_param("server-id", NextActionParam::value(server_id)),
        ]
    } else {
        vec![
            next_action(
                "hosting vps operation get --server-id <server-id> --operation-id <operation-id>",
                "Check the operation until it finishes",
            )
            .with_param("server-id", NextActionParam::value(server_id))
            .with_param(
                "operation-id",
                NextActionParam::value(operation["operationId"].as_str().unwrap_or_default()),
            ),
        ]
    };
    CommandResult::new(operation).with_next_actions(actions)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use serde_json::json;

    use super::*;

    #[test]
    fn stop_and_restart_need_confirm_but_start_does_not() {
        assert!(require_confirm(Power::Start, false, true).is_ok());
        for power in [Power::Stop, Power::Restart] {
            assert!(require_confirm(power, false, true).is_err());
            assert!(require_confirm(power, true, true).is_ok());
        }
    }

    #[test]
    fn the_missing_confirm_error_tells_an_assistant_to_ask_first() {
        let message = |show| {
            let err = require_confirm(Power::Stop, false, show).expect_err("needs confirm");
            cli_engine::build_error_envelope(&err, "hosting")
                .error
                .map(|e| e.message)
                .unwrap_or_default()
        };
        assert!(message(true).contains("AI assistants:"));
        assert!(!message(false).contains("AI assistants:"));
    }

    #[tokio::test]
    async fn waits_until_the_operation_completes() {
        let polls = Cell::new(0);
        let done = wait_until_done(
            json!({ "operationId": "1", "status": "PENDING" }),
            || {
                polls.set(polls.get() + 1);
                let status = if polls.get() < 3 {
                    "IN_PROGRESS"
                } else {
                    "COMPLETED"
                };
                async move { Ok(json!({ "operationId": "1", "status": status })) }
            },
            Duration::ZERO,
            Duration::from_secs(60),
        )
        .await
        .map_err(|_| "wait failed")
        .expect("completes");
        assert_eq!(done["status"], "COMPLETED");
        assert_eq!(polls.get(), 3);
    }

    #[tokio::test]
    async fn a_finished_operation_is_not_polled() {
        let done = wait_until_done(
            json!({ "status": "COMPLETED" }),
            || async { Err(ClientError::Request("must not poll".to_owned())) },
            Duration::ZERO,
            Duration::ZERO,
        )
        .await
        .map_err(|_| "polled a finished operation")
        .expect("no poll");
        assert_eq!(done["status"], "COMPLETED");
    }

    #[tokio::test]
    async fn gives_up_when_it_never_finishes() {
        let result = wait_until_done(
            json!({ "status": "PENDING" }),
            || async { Ok(json!({ "status": "IN_PROGRESS" })) },
            Duration::ZERO,
            Duration::ZERO,
        )
        .await;
        assert!(matches!(result, Err(WaitError::TimedOut)));
    }

    #[test]
    fn an_empty_202_is_rejected_before_either_path() {
        for body in [
            json!({}),
            json!({ "operationId": "" }),
            json!({ "operationId": 7 }),
        ] {
            assert!(operation_id_of(Power::Restart, &body).is_err(), "{body}");
        }
        let id = operation_id_of(Power::Restart, &json!({ "operationId": "9" }));
        assert_eq!(id.ok().as_deref(), Some("9"));
    }

    #[test]
    fn an_empty_403_while_polling_asks_for_a_login_and_keeps_the_warning() {
        let err = poll_failed(
            ClientError::Http {
                status: 403,
                body: String::new(),
                retry_after: None,
            },
            "VPS-phx3-a",
            "9",
        );
        let envelope = cli_engine::build_error_envelope(&err, "hosting");
        assert_eq!(
            envelope.error.as_ref().map(|e| e.code.as_str()),
            Some("AUTH_REQUIRED")
        );
        let fix = envelope.fix.unwrap_or_default();
        assert!(fix.contains("gddy auth login"), "{fix}");
        assert!(fix.contains("--operation-id 9"), "{fix}");
        assert!(fix.contains("do not repeat"), "{fix}");
    }

    #[test]
    fn a_polling_error_names_the_operation_and_keeps_the_status() {
        let err = poll_failed(
            ClientError::Http {
                status: 503,
                body: r#"{"message":"down"}"#.to_owned(),
                retry_after: None,
            },
            "VPS-phx3-a",
            "op-9",
        );
        let envelope = cli_engine::build_error_envelope(&err, "hosting");
        assert!(
            envelope
                .error
                .as_ref()
                .is_some_and(|e| e.message.contains("503"))
        );
        let fix = envelope.fix.unwrap_or_default();
        assert!(
            fix.contains(
                "gddy hosting vps operation get --server-id VPS-phx3-a --operation-id op-9"
            )
        );
        assert!(fix.contains("do not repeat the original command"));
    }

    #[test]
    fn a_failed_operation_shows_its_reason() {
        let err = failed(
            "VPS-phx3-a",
            &json!({ "operationId": "9", "type": "RESTART", "status": "FAILED",
                     "error": { "message": "host unreachable" } }),
        );
        let envelope = cli_engine::build_error_envelope(&err, "hosting");
        let message = envelope.error.map(|e| e.message).unwrap_or_default();
        assert!(message.contains("host unreachable"), "{message}");
        assert!(err.to_string().contains("host unreachable"));
    }

    #[test]
    fn a_pending_operation_points_at_operation_get() {
        let result = outcome(
            "VPS-phx3-a",
            json!({ "operationId": "9", "status": "PENDING" }),
        );
        let action = &result.metadata.next_actions[0];
        assert!(action.command.contains("operation get"));
        assert_eq!(action.params["operation-id"].value.as_deref(), Some("9"));
    }

    #[tokio::test]
    async fn a_missing_server_on_a_power_action_points_at_the_vps_list() {
        let server = httpmock::MockServer::start_async().await;
        server
            .mock_async(|when, then| {
                when.method(httpmock::Method::POST)
                    .path("/v1/hosting/servers/VPS-phx3-a/stops");
                then.status(404).body("{}");
            })
            .await;
        let client = HostingClient::new(server.base_url(), "test-token");
        let err = send(&client, "VPS-phx3-a", Power::Stop)
            .await
            .expect_err("a missing server fails");
        let envelope = cli_engine::build_error_envelope(&err, "hosting");
        assert_eq!(envelope.fix.as_deref(), Some("Run: gddy hosting vps list"));
    }

    #[test]
    fn a_finished_operation_suggests_get_for_the_same_server() {
        let result = outcome(
            "VPS-phx3-a",
            json!({ "operationId": "9", "status": "COMPLETED" }),
        );
        let action = &result.metadata.next_actions[0];
        assert!(action.command.contains("vps get"));
        assert_eq!(
            action.params["server-id"].value.as_deref(),
            Some("VPS-phx3-a")
        );
    }
}

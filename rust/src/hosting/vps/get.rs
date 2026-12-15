use cli_engine::{
    CommandResult, CommandSpec, NextAction, NextActionParam, RuntimeCommandSpec, Tier,
};
use serde_json::Value;

use super::power::AGENT_POWER_CONFIRMATION_INSTRUCTIONS;
use crate::hosting::common::{HostingServer, make_client, server_client_err};
use crate::next_action::next_action;
use crate::scopes::HOSTING_SERVER_READ as SERVER_READ;

#[derive(Debug, Clone, clap::Args)]
pub(super) struct ServerIdArgs {
    /// Server ID, as shown by `hosting vps list`.
    #[arg(long = "server-id", value_name = "SERVER_ID", value_parser = super::input::server_id)]
    pub server_id: String,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<ServerIdArgs, _, _, _>(
        CommandSpec::from_args::<ServerIdArgs>("get", "Show one server in detail")
            .with_long(
                "Show one server: its ID, name, status, plan, current OS, control panel and \
                 IP address. Only the primary IP address is shown. `currentOs` is the installed \
                 system, for example AlmaLinux 10. `controlPanel` is cpanel, plesk or none. `status` is the platform's own value, for example ACTIVE \
                 (running) or STOPPED.",
            )
            .with_system("hosting")
            .with_tier(Tier::Read)
            .with_scopes(&[SERVER_READ])
            .with_default_fields("id,name,status,plan,currentOs,controlPanel,primaryIpAddress,createdAt")
            .with_output_schema::<HostingServer>(),
        |ctx, args: ServerIdArgs| async move {
            let client = make_client(&ctx, &[SERVER_READ]).await?;
            let data = client
                .get_server(&args.server_id)
                .await
                .map_err(|e| server_client_err(e, &args.server_id))?;
            let actions = next_actions(
                &data,
                data["id"].as_str().unwrap_or(&args.server_id),
                ctx.middleware.output_format != "human",
            );
            Ok(CommandResult::new(data).with_next_actions(actions))
        },
    )
}

/// Suggests only the power actions the server's state allows.
fn next_actions(data: &Value, server_id: &str, show_agent_note: bool) -> Vec<NextAction> {
    let server = NextActionParam::value(server_id);
    let action = |verb: &str, description: &str| {
        next_action(
            format!("hosting vps {verb} --server-id <server-id>"),
            description,
        )
        .with_param("server-id", server.clone())
    };
    match data["status"].as_str() {
        Some("ACTIVE") => vec![
            action("stop", &with_note(STOP, show_agent_note)),
            action("restart", &with_note(RESTART, show_agent_note)),
        ],
        Some("STOPPED") => vec![action("start", "Start this server.")],
        _ => Vec::new(),
    }
}

fn with_note(description: &str, show_agent_note: bool) -> String {
    if show_agent_note {
        format!("{description} {AGENT_POWER_CONFIRMATION_INSTRUCTIONS}")
    } else {
        description.to_owned()
    }
}

// The commands leave --confirm out, so the descriptions say it is needed.
const STOP: &str = "Stop this server. Requires --confirm.";
const RESTART: &str = "Restart this server. Requires --confirm.";

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::next_actions;
    use crate::hosting::client::ClientError;
    use crate::hosting::common::{client_err, server_client_err, vps_client_err};
    use crate::hosting::test_support::run_hosting;
    use cli_engine::NextActionParam;
    use cli_engine::build_error_envelope;

    fn commands(status: serde_json::Value) -> Vec<String> {
        let data = json!({ "status": status });
        next_actions(&data, "VPS-phx3-a", true)
            .into_iter()
            .map(|a| a.command)
            .collect()
    }

    #[test]
    fn an_active_server_offers_stop_and_restart() {
        let commands = commands(json!("ACTIVE"));
        assert_eq!(commands.len(), 2);
        assert!(commands[0].contains("vps stop"));
        assert!(commands[1].contains("vps restart"));
    }

    #[test]
    fn a_stopped_server_offers_start() {
        let commands = commands(json!("STOPPED"));
        assert_eq!(commands.len(), 1);
        assert!(commands[0].contains("vps start"));
    }

    #[test]
    fn an_unknown_or_missing_status_offers_nothing() {
        assert!(commands(json!("PROVISIONING")).is_empty());
        assert!(commands(json!(null)).is_empty());
    }

    #[test]
    fn suggestions_leave_confirm_to_the_caller() {
        for status in ["ACTIVE", "STOPPED"] {
            assert!(
                commands(json!(status))
                    .iter()
                    .all(|c| !c.contains("--confirm"))
            );
        }
    }

    #[test]
    fn stop_and_restart_say_they_need_confirm() {
        let data = json!({ "status": "ACTIVE" });
        for action in next_actions(&data, "VPS-phx3-a", true) {
            assert!(
                action.description.contains("Requires --confirm."),
                "{}",
                action.description
            );
        }
    }

    #[test]
    fn a_missing_server_points_at_the_vps_list() {
        let http = || ClientError::Http {
            status: 404,
            body: "{}".to_owned(),
            retry_after: None,
        };
        let fix = |e| build_error_envelope(&e, "hosting").fix;
        assert_eq!(
            fix(server_client_err(http(), "VPS-phx3-a")).as_deref(),
            Some("Run: gddy hosting vps list")
        );
        assert_eq!(
            fix(client_err(http())).as_deref(),
            Some("Use: gddy hosting app list")
        );
    }

    fn envelope(status: u16, body: &str) -> cli_engine::Envelope {
        let e = ClientError::Http {
            status,
            body: body.to_owned(),
            retry_after: None,
        };
        build_error_envelope(&server_client_err(e, "VPS-phx3-a"), "hosting")
    }

    #[test]
    fn a_409_points_at_the_server_and_is_a_conflict() {
        let busy = envelope(
            409,
            r#"{"message":"x","details":[{"issue":"CONFLICTING_INCOMPLETE_ACTION"}]}"#,
        );
        let state = envelope(409, r#"{"details":[{"issue":"INVALID_STATUS"}]}"#);
        for (env, text) in [(busy, "Another operation"), (state, "current state")] {
            let error = env.error.as_ref().expect("error");
            assert_eq!(error.code, "CONFLICT");
            assert!(error.message.contains(text), "{}", error.message);
            assert_eq!(
                env.fix.as_deref(),
                Some("Check the server's status with: gddy hosting vps get --server-id VPS-phx3-a")
            );
        }
    }

    #[test]
    fn an_empty_401_or_403_asks_for_a_login() {
        let unauthorized = envelope(401, "");
        assert_eq!(unauthorized.fix.as_deref(), Some("Run: gddy auth login"));
        let forbidden = envelope(403, "");
        let message = forbidden.error.as_ref().expect("error").message.clone();
        assert!(!message.contains("HTTP error"), "{message}");
        assert!(
            forbidden
                .fix
                .as_deref()
                .unwrap_or_default()
                .contains("gddy auth login")
        );
    }

    #[test]
    fn the_agent_note_is_left_out_for_a_human() {
        let data = json!({ "status": "ACTIVE" });
        let text = |show| {
            next_actions(&data, "VPS-phx3-a", show)
                .into_iter()
                .map(|a| a.description)
                .collect::<String>()
        };
        assert!(text(true).contains("AI assistants:"));
        assert!(!text(false).contains("AI assistants:"));
    }

    #[test]
    fn a_request_without_a_server_maps_an_empty_403_too() {
        let e = ClientError::Http {
            status: 403,
            body: String::new(),
            retry_after: None,
        };
        let env = build_error_envelope(&vps_client_err(e), "hosting");
        assert_eq!(
            env.error.as_ref().map(|e| e.code.as_str()),
            Some("AUTH_REQUIRED")
        );
    }

    #[test]
    fn a_missing_server_is_named_in_the_message() {
        let env = envelope(404, "{}");
        let error = env.error.as_ref().expect("error");
        assert_eq!(error.code, "NOT_FOUND");
        assert_eq!(error.message, "No server VPS-phx3-a in your account.");
    }

    #[test]
    fn next_steps_use_the_id_the_api_returned() {
        let data = json!({ "id": "VPS-sin2-a", "status": "ACTIVE" });
        let id = NextActionParam::value("VPS-sin2-a");
        let actions = next_actions(&data, "VPS-sin2-a", true);
        assert!(
            actions
                .iter()
                .all(|a| a.params.get("server-id") == Some(&id))
        );
    }

    #[tokio::test]
    async fn bad_ids_and_limits_are_rejected_before_any_request() {
        let cli = crate::hosting::test_support::cli();
        for args in [
            vec!["vps", "get", "--server-id", "VPS-xyz-123"],
            vec!["vps", "get", "--server-id", ""],
            vec![
                "vps",
                "operation",
                "get",
                "--server-id",
                "VPS-ams3-97dfed08-93bb-484c-b213-11f0f12d022e",
                "--operation-id",
                "abc",
            ],
            vec!["vps", "list", "--limit", "0"],
        ] {
            let out = run_hosting(&cli, &args).await;
            assert!(
                out.contains("not a server ID")
                    || out.contains("can't be empty")
                    || out.contains("not an operation ID")
                    || out.contains("must be 1 or more"),
                "{args:?}: {out}"
            );
        }
    }

    #[tokio::test]
    async fn get_help_names_the_fields() {
        let help = run_hosting(
            &crate::hosting::test_support::cli(),
            &["vps", "get", "--help"],
        )
        .await;
        for field in [
            "--server-id",
            "status",
            "plan",
            "current OS",
            "control panel",
        ] {
            assert!(help.contains(field), "missing {field}: {help}");
        }
    }
}

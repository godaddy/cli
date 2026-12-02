use cli_engine::{
    CommandResult, CommandSpec, NextAction, NextActionParam, RuntimeCommandSpec, Tier,
};
use serde_json::Value;

use crate::hosting::common::{HostingServer, make_client, server_client_err};
use crate::next_action::next_action;
use crate::scopes::HOSTING_SERVER_READ as SERVER_READ;

#[derive(Debug, Clone, clap::Args)]
pub(super) struct ServerIdArgs {
    /// Server ID, as shown by `hosting vps list`.
    #[arg(long = "server-id", value_name = "SERVER_ID")]
    pub server_id: String,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<ServerIdArgs, _, _, _>(
        CommandSpec::from_args::<ServerIdArgs>("get", "Show one server in detail")
            .with_long(
                "Show one server: its ID, name, status, image, plan and \
                 IP address. Only the primary IP address is shown. `status` is the platform's own value, for example ACTIVE \
                 (running) or STOPPED.",
            )
            .with_system("hosting")
            .with_tier(Tier::Read)
            .with_scopes(&[SERVER_READ])
            .with_default_fields("id,name,status,imageName,plan,primaryIpAddress,createdAt")
            .with_output_schema::<HostingServer>(),
        |ctx, args: ServerIdArgs| async move {
            let client = make_client(&ctx, &[SERVER_READ]).await?;
            let data = client
                .get_server(&args.server_id)
                .await
                .map_err(server_client_err)?;
            let actions = next_actions(&data, &args.server_id);
            Ok(CommandResult::new(data).with_next_actions(actions))
        },
    )
}

/// Suggests only the power actions the server's state allows.
fn next_actions(data: &Value, server_id: &str) -> Vec<NextAction> {
    let server = NextActionParam::value(server_id);
    let action = |verb: &str| {
        next_action(
            format!("hosting vps {verb} --server-id <server-id>"),
            format!("{} this server", verb[..1].to_uppercase() + &verb[1..]),
        )
        .with_param("server-id", server.clone())
    };
    match data["status"].as_str() {
        Some("ACTIVE") => vec![action("stop"), action("restart")],
        Some("STOPPED") => vec![action("start")],
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::next_actions;
    use crate::hosting::client::ClientError;
    use crate::hosting::common::{client_err, server_client_err};
    use crate::hosting::test_support::run_hosting;
    use cli_engine::build_error_envelope;

    fn commands(status: serde_json::Value) -> Vec<String> {
        let data = json!({ "status": status });
        next_actions(&data, "VPS-phx3-a")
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
    fn a_missing_server_points_at_the_vps_list() {
        let http = || ClientError::Http {
            status: 404,
            body: "{}".to_owned(),
            retry_after: None,
        };
        let fix = |e| build_error_envelope(&e, "hosting").fix;
        assert_eq!(
            fix(server_client_err(http())).as_deref(),
            Some("Use: gddy hosting vps list")
        );
        assert_eq!(
            fix(client_err(http())).as_deref(),
            Some("Use: gddy hosting app list")
        );
    }

    #[tokio::test]
    async fn get_help_names_the_fields() {
        let help = run_hosting(
            &super::super::tests::cli_with_vps(),
            &["vps", "get", "--help"],
        )
        .await;
        for field in ["--server-id", "status", "imageName", "plan"] {
            assert!(help.contains(field), "missing {field}: {help}");
        }
    }
}

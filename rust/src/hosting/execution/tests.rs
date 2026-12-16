use std::sync::{Arc, Mutex};

use cli_engine::{
    Cli, CliConfig, CliCoreError, Credential, CredentialRequest, EnvTable, Environments, Stage,
    auth::AuthProvider,
};
use httpmock::{
    Method::{GET, POST},
    MockServer,
};
use serde_json::json;

use super::{Action, BODY_LIMIT, Execution, Tier, serialized_request, valid_slug};
use crate::{
    hosting::test_support::{cli, run_guide, run_hosting},
    scopes::{HOSTING_EXECUTION_EXECUTE as EXECUTE, HOSTING_EXECUTION_READ as READ},
};

const APP: &str = "MHWP-a1b2c3d4e5";

#[test]
fn validates_the_encoded_size_and_plugin_slug() {
    let exact = |word: String| Execution {
        command: Some(vec![word]),
        ..Execution::default()
    };
    let overhead = serialized_request(&exact(String::new()))
        .expect("empty command serializes")
        .len();
    for filler in ["é", "\""] {
        // Both are two bytes on the wire. Quotes need escaping and é is UTF-8.
        let word =
            filler.repeat((BODY_LIMIT - overhead) / 2) + &"x".repeat((BODY_LIMIT - overhead) % 2);
        assert_eq!(
            serialized_request(&exact(word.clone()))
                .expect("limit is inclusive")
                .len(),
            BODY_LIMIT
        );
        assert!(serialized_request(&exact(word + "x")).is_err());
    }
    for slug in [
        "",
        "_slug",
        "-slug",
        "bad slug",
        "tést",
        "plugin;ls",
        &"a".repeat(1025),
    ] {
        assert!(!valid_slug(slug), "{slug:?}");
    }
    for slug in ["akismet", "3-Plugin_name", &"a".repeat(1024)] {
        assert!(valid_slug(slug), "{slug:?}");
    }
    let action = Action::new("plugin", "update", "plugin.update", true, Tier::Mutate);
    let (body, _) = action.request(Some("akismet")).expect("valid plugin");
    assert_eq!(
        json!(body),
        json!({
            "runner": "WP_CLI", "action": "plugin.update", "command": ["plugin", "update", "akismet"]
        })
    );
}

#[tokio::test]
async fn the_flag_controls_command_discovery_and_the_guide() {
    let hidden = cli();
    let shown = Cli::new(
        CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
            .with_min_stage(Stage::Ga)
            .with_feature_override(super::FLAG, Stage::Ga)
            .with_module(crate::hosting::module()),
    );
    for (group, leaf) in [
        ("plugin", "list"),
        ("plugin", "update"),
        ("plugin", "activate"),
        ("plugin", "deactivate"),
        ("theme", "list"),
        ("core", "version"),
        ("cache", "flush"),
    ] {
        let args = ["gddy", "hosting", group, leaf, "--help"];
        assert_ne!(hidden.run(args).await.exit_code, 0, "{group} {leaf}");
        let help = shown.run(args).await;
        assert_eq!(help.exit_code, 0, "{}", help.rendered);
        for flag in [
            "--app-id",
            "--no-wait",
            "--dry-run",
            "--resume",
            "--resolve-recovery",
            "--confirm-no-run",
            "--wait-timeout",
        ] {
            assert!(
                help.rendered.contains(flag),
                "{group} {leaf}: {}",
                help.rendered
            );
        }
    }
    let hidden_guide = run_guide(&hidden, Some("hosting-wordpress")).await;
    assert!(!hidden_guide.contains("hosting plugin list"));
    assert!(hidden_guide.contains("Turn on experimental WordPress commands"));
    let visible_guide = run_guide(&shown, Some("hosting-wordpress")).await;
    assert!(visible_guide.contains("hosting plugin list"));

    let bad = run_hosting(&shown, &["plugin", "update", "--app-id", APP]).await;
    assert!(bad.contains("--plugin"), "{bad}");
    for other in [
        &["--plugin", "akismet"][..],
        &["--dry-run"][..],
        &["--no-wait"][..],
    ] {
        let mut args = vec![
            "plugin", "update", "--app-id", APP, "--resume", "run-id", "--output", "json",
        ];
        args.extend_from_slice(other);
        let output = run_hosting(&shown, &args).await;
        assert!(output.contains("VALIDATION_ERROR"), "{output}");
    }
    for other in [
        &["--resume", "run-id"][..],
        &["--dry-run"][..],
        &["--no-wait"][..],
        &["--confirm-no-run"][..],
    ] {
        let mut args = vec![
            "plugin",
            "list",
            "--app-id",
            APP,
            "--resolve-recovery",
            "run-id",
            "--output",
            "json",
        ];
        args.extend_from_slice(other);
        let output = run_hosting(&shown, &args).await;
        assert!(output.contains("VALIDATION_ERROR"), "{output}");
    }
    for other in [
        &["--resume", "run-id"][..],
        &["--dry-run"][..],
        &["--no-wait"][..],
    ] {
        let mut args = vec![
            "plugin",
            "list",
            "--app-id",
            APP,
            "--confirm-no-run",
            "--output",
            "json",
        ];
        args.extend_from_slice(other);
        let output = run_hosting(&shown, &args).await;
        assert!(output.contains("VALIDATION_ERROR"), "{output}");
    }
    for invalid in ["NODEJS-app", "MHWP-a1b2C3d4e5", "MHWP-short"] {
        let args = ["plugin", "list", "--app-id", invalid, "--output", "json"];
        let output = run_hosting(&shown, &args).await;
        assert!(output.contains("VALIDATION_ERROR"), "{output}");
    }
}

#[derive(Debug, Default)]
struct ScopeRecorder {
    history: Mutex<Vec<Vec<String>>>,
    allow_step_up: bool,
}

#[async_trait::async_trait]
impl AuthProvider for ScopeRecorder {
    fn name(&self) -> &str {
        "scope-recorder"
    }

    async fn get_credential(&self, _: &str, _: &str, _: &str) -> cli_engine::Result<Credential> {
        Err(CliCoreError::message(
            "the workflow must request scopes explicitly",
        ))
    }

    async fn get_credential_for(
        &self,
        request: &CredentialRequest<'_>,
    ) -> cli_engine::Result<Credential> {
        let scopes = &request.meta.scopes;
        self.history
            .lock()
            .expect("scope history")
            .push(scopes.clone());
        let stepping_up = scopes.iter().any(|scope| scope == EXECUTE);
        if stepping_up && !self.allow_step_up {
            return Err(CliCoreError::message("step-up denied by fixture"));
        }
        Ok(Credential {
            sub: "mock-customer".to_owned(),
            provider: self.name().to_owned(),
            token: if stepping_up {
                "mock-stepped-up"
            } else {
                "mock-read"
            }
            .to_owned(),
            ..Credential::default()
        })
    }

    async fn status(&self, _: &str) -> cli_engine::Result<Credential> {
        unreachable!()
    }
    async fn logout(&self, _: &str) -> cli_engine::Result<()> {
        unreachable!()
    }
    async fn list_environments(&self) -> cli_engine::Result<Vec<String>> {
        unreachable!()
    }
}

fn scope_test_cli(server: &MockServer, provider: Arc<ScopeRecorder>) -> Cli {
    let envs = Environments::new("mock").with_environment(
        "mock",
        EnvTable::new()
            .with("api_url", server.base_url())
            .with("client_id", "fake"),
    );
    Cli::new(
        CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
            .with_min_stage(Stage::Experimental)
            .with_default_auth_provider("scope-recorder")
            .with_auth_provider(provider)
            .with_environments(Arc::new(envs))
            .with_module(crate::hosting::module()),
    )
}

#[tokio::test]
async fn action_discovery_precedes_step_up_and_a_denial_prevents_post() {
    let server = MockServer::start_async().await;
    let discovery = server
        .mock_async(|when, then| {
            when.method(GET)
                .path(format!("/v1/hosting/apps/{APP}/execution-runners"))
                .header("authorization", "Bearer mock-read");
            then.status(200).json_body(json!({"items": [{
                "runner": "WP_CLI", "acceptsCommand": true, "actions": [{"key": "plugin.list"}]
            }]}));
        })
        .await;
    let post = server
        .mock_async(|when, then| {
            when.method(POST)
                .path(format!("/v1/hosting/apps/{APP}/executions"));
            then.status(202);
        })
        .await;
    let provider = Arc::new(ScopeRecorder::default());
    let config = tempfile::tempdir().expect("isolated recovery state");
    let _lock = crate::environments::test_support::ENV_LOCK.lock().await;
    let _xdg = crate::environments::test_support::EnvGuard::set(
        "XDG_CONFIG_HOME",
        config.path().to_str().expect("UTF-8 temp path"),
    );
    let cli = scope_test_cli(&server, provider.clone());
    let args = [
        "hosting", "plugin", "list", "--app-id", APP, "--output", "json",
    ];
    let output = run_hosting(&cli, &args[1..]).await;
    assert!(output.contains("step-up denied by fixture"), "{output}");
    discovery.assert_async().await;
    post.assert_calls_async(0).await;
    assert_eq!(
        *provider.history.lock().expect("scope history"),
        vec![vec![READ], vec![READ, EXECUTE]]
    );

    provider.history.lock().expect("scope history").clear();
    let output = run_hosting(
        &cli,
        &["theme", "list", "--app-id", APP, "--output", "json"],
    )
    .await;
    assert!(output.contains("COMMAND_UNAVAILABLE"), "{output}");
    assert_eq!(
        *provider.history.lock().expect("scope history"),
        vec![vec![READ]]
    );
    post.assert_calls_async(0).await;
}

#[tokio::test]
async fn wait_and_output_use_the_fresh_credential_after_step_up() {
    let server = MockServer::start_async().await;
    let base = format!("/v1/hosting/apps/{APP}");
    let detail_path = format!("{base}/executions/mock-run");
    let execution = |status, available| {
        json!({
            "executionId": "mock-run", "appId": APP, "runner": "WP_CLI", "action": "plugin.list",
            "status": status, "outputAvailable": available,
        })
    };
    let runners = server
        .mock_async(|when, then| {
            when.method(GET)
                .path(format!("{base}/execution-runners"))
                .header("authorization", "Bearer mock-read");
            then.status(200).json_body(json!({"items": [{
                "runner": "WP_CLI", "acceptsCommand": true, "actions": [{"key": "plugin.list"}],
            }]}));
        })
        .await;
    let post = server
        .mock_async(|when, then| {
            when.method(POST)
                .path(format!("{base}/executions"))
                .header("authorization", "Bearer mock-stepped-up");
            then.status(202)
                .header("retry-after", "0")
                .json_body(execution("PENDING", false));
        })
        .await;
    let poll = server
        .mock_async(|when, then| {
            when.method(GET)
                .path(&detail_path)
                .header("authorization", "Bearer mock-stepped-up");
            then.status(200).json_body(execution("COMPLETED", true));
        })
        .await;
    let output_path = format!("{detail_path}/output");
    let (stdout, stderr) = tokio::join!(
        server.mock_async(|when, then| {
            when.method(GET)
                .path(&output_path)
                .query_param("stream", "STDOUT")
                .header("authorization", "Bearer mock-stepped-up");
            then.status(200).json_body(
                json!({"executionId": "mock-run", "stream": "STDOUT", "content": "plugin output"}),
            );
        }),
        server.mock_async(|when, then| {
            when.method(GET)
                .path(&output_path)
                .query_param("stream", "STDERR")
                .header("authorization", "Bearer mock-stepped-up");
            then.status(200)
                .json_body(json!({"executionId": "mock-run", "stream": "STDERR", "content": ""}));
        }),
    );
    let provider = Arc::new(ScopeRecorder {
        allow_step_up: true,
        ..Default::default()
    });
    let config = tempfile::tempdir().expect("isolated recovery state");
    let _lock = crate::environments::test_support::ENV_LOCK.lock().await;
    let _xdg = crate::environments::test_support::EnvGuard::set(
        "XDG_CONFIG_HOME",
        config.path().to_str().expect("UTF-8 temp path"),
    );
    let cli = scope_test_cli(&server, provider.clone());
    let result = cli
        .run([
            "gddy", "hosting", "plugin", "list", "--app-id", APP, "--output", "json",
        ])
        .await;
    assert_eq!(result.exit_code, 0, "{}", result.rendered);
    assert!(result.rendered.contains("plugin output"));
    assert_eq!(
        *provider.history.lock().expect("scope history"),
        vec![vec![READ], vec![READ, EXECUTE]]
    );
    for mock in [runners, post, poll, stdout, stderr] {
        mock.assert_async().await;
    }
}

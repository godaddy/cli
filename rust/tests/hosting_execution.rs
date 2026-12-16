use std::{
    fs,
    path::PathBuf,
    process::{Command, Output, Stdio},
    time::Duration,
};

use httpmock::{
    Method::{GET, POST},
    Mock, MockServer,
};
use serde_json::{Value, json};

const APP: &str = "MHWP-a1b2c3d4e5";
const APPS: &str = "/v1/hosting/apps/MHWP-a1b2c3d4e5";
const ID: &str = "k3x9m2q7ab";
const READ: &str = "hosting.execution:read";
const EXECUTE: &str = "hosting.execution:execute";
const ARGUMENT: &str = "private-plugin-argument";
const CAPTURE: &str = "private-captured-output";
const TOKEN: &str = "mock-oauth-access";

struct Fixture {
    server: MockServer,
    config: tempfile::TempDir,
    apps_path: String,
}

impl Fixture {
    fn new() -> Self {
        Self::with_api_prefix("")
    }

    fn with_api_prefix(api_prefix: &str) -> Self {
        Self::with_base_paths(api_prefix, &format!("{api_prefix}/v1/hosting"))
    }

    fn with_base_paths(api_prefix: &str, hosting_path: &str) -> Self {
        let fixture = Self {
            server: MockServer::start(),
            config: tempfile::tempdir().expect("temporary config directory"),
            apps_path: format!("{api_prefix}{APPS}"),
        };
        fs::create_dir_all(fixture.config.path().join("gddy/credentials"))
            .expect("credential directory");
        let origin = fixture.server.base_url();
        fs::write(fixture.config.path().join("gddy/environments.toml"), format!(
            "[mock]\napi_url = \"{origin}{api_prefix}\"\nhosting_api_url = \"{origin}{hosting_path}\"\nclient_id = \"mock-client\"\n\n[mock.feature_overrides]\nhosting-execution = \"ga\"\n"
        )).expect("configure the loopback environment");
        fixture.scopes(&[READ, EXECUTE]);
        fixture
    }

    fn scopes(&self, scopes: &[&str]) {
        // The process uses the normal OAuth file store. This ID token contains
        // only the fixture subject {"sub":"customer-one"}.
        let path = self
            .config
            .path()
            .join("gddy/credentials/godaddy-mock.json");
        cli_engine::fs::write_string_atomic(
            &path,
            &json!({
                "access_token": TOKEN,
                "id_token": "e30.eyJzdWIiOiJjdXN0b21lci1vbmUifQ.signature",
                "expires_at": chrono::Utc::now().timestamp() + 3600,
                "scopes": scopes,
            })
            .to_string(),
        )
        .expect("write OAuth test credential");
    }

    fn journal(&self) -> PathBuf {
        self.config
            .path()
            .join("gddy/hosting-execution/recovery.json")
    }

    fn cli(&self, args: &[&str]) -> Command {
        let mut command = self.process();
        command.args(["--env", "mock"]).args(args);
        command
    }

    fn process(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_gddy"));
        command
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("XDG_CONFIG_HOME", self.config.path())
            .env("TMPDIR", self.config.path())
            .env("TMP", self.config.path())
            .env("TEMP", self.config.path())
            .env("GDDY_CREDENTIAL_STORE", "file")
            .env("TOKIO_WORKER_THREADS", "2")
            .current_dir(self.config.path())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    fn named(&self, args: &[&str]) -> Output {
        self.cli(args).output().expect("run gddy")
    }

    fn runners<'a>(&'a self, action: &str) -> Mock<'a> {
        self.server.mock(|when, then| {
            when.method(GET).path(format!("{}/execution-runners", self.apps_path))
                .header("authorization", format!("Bearer {TOKEN}"));
            then.status(200).header("x-request-id", "runner-req").json_body(json!({
                "items": [{"runner": "WP_CLI", "acceptsCommand": true, "actions": [{"key": action}]}]
            }));
        })
    }

    fn submit<'a>(
        &'a self,
        action: &str,
        command: &[&str],
        status: &str,
        output_available: bool,
    ) -> Mock<'a> {
        self.server.mock(|when, then| {
            when.method(POST)
                .path(format!("{}/executions", self.apps_path))
                .header("authorization", format!("Bearer {TOKEN}"))
                .header_exists("idempotency-key")
                .json_body(json!({"runner": "WP_CLI", "action": action, "command": command}));
            then.status(202)
                .header("x-request-id", "submit-req")
                .header("retry-after", "0")
                .json_body(execution(action, status, output_available));
        })
    }

    fn output<'a>(&'a self, stream: &str, text: &str) -> Mock<'a> {
        self.server.mock(|when, then| {
            when.method(GET).path(format!("{}/executions/{ID}/output", self.apps_path)).query_param("stream", stream)
                .header("authorization", format!("Bearer {TOKEN}"));
            then.status(200).header("x-request-id", format!("output-{stream}"))
                .json_body(json!({"executionId": ID, "stream": stream, "content": text, "truncated": false}));
        })
    }
}

fn execution(action: &str, status: &str, available: bool) -> Value {
    let mut run = json!({"appId": APP, "executionId": ID, "runner": "WP_CLI", "action": action,
        "status": status, "outputAvailable": available, "truncated": false});
    if status == "FAILED" {
        run["exitCode"] = json!(7);
        run["error"] = json!({"message": CAPTURE, "details": [{"issue": "COMMAND_NON_ZERO_EXIT"}]});
    }
    run
}

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).expect("valid UTF-8")
}

fn result(output: &Output, exit: i32) -> Value {
    assert_eq!(
        output.status.code(),
        Some(exit),
        "stdout: {}\nstderr: {}",
        text(&output.stdout),
        text(&output.stderr)
    );
    let parsed = serde_json::from_slice(&output.stdout);
    assert!(
        parsed.is_ok(),
        "{parsed:?}; stdout: {}\nstderr: {}",
        text(&output.stdout),
        text(&output.stderr)
    );
    parsed.expect("parse a single JSON result")
}

#[test]
fn plugin_list_discovers_submits_polls_and_fetches_both_streams() {
    let f = Fixture::new();
    let runners = f.runners("plugin.list");
    let submit = f.submit("plugin.list", &["plugin", "list"], "PENDING", false);
    let poll = f.server.mock(|when, then| {
        when.method(GET).path(format!("{APPS}/executions/{ID}"));
        then.status(200)
            .json_body(execution("plugin.list", "COMPLETED", true));
    });
    let stdout = f.output("STDOUT", CAPTURE);
    let stderr = f.output("STDERR", "captured stderr\n");
    let output = f.named(&[
        "hosting", "plugin", "list", "--app-id", APP, "--output", "json",
    ]);
    let document = result(&output, 0);
    assert_eq!(document["data"]["execution"]["executionId"], ID);
    assert_eq!(document["data"]["stdout"], CAPTURE);
    assert_eq!(document["data"]["stderr"], "captured stderr\n");
    assert!(text(&output.stderr).contains(&format!("--app-id {APP} --resume {ID}")));
    for mock in [runners, submit, poll, stdout, stderr] {
        mock.assert();
    }
    let journal = fs::read_to_string(f.journal()).expect("saved recovery data");
    assert!(journal.contains(ID));
    assert!(
        !journal.contains("plugin.list") && !journal.contains(TOKEN) && !journal.contains(CAPTURE)
    );
}

#[test]
fn plugin_list_preview_and_resume_need_only_read_scope() {
    let f = Fixture::new();
    f.scopes(&[READ]);
    let runners = f.runners("plugin.list");
    let submit = f.submit("plugin.list", &["plugin", "list"], "PENDING", false);
    let output = f.named(&[
        "hosting",
        "plugin",
        "list",
        "--app-id",
        "mhwp-a1b2c3d4e5",
        "--dry-run",
        "--output",
        "json",
    ]);
    let preview = result(&output, 0);
    assert_eq!(
        preview["data"],
        json!({
            "appId": APP, "site":"live", "runner":"WP_CLI", "action":"plugin.list", "command":["plugin","list"]
        })
    );
    assert!(!f.journal().exists());
    let poll = f.server.mock(|when, then| {
        when.method(GET).path(format!("{APPS}/executions/{ID}"));
        then.status(200)
            .json_body(execution("plugin.list", "COMPLETED", false));
    });
    let output = f.named(&[
        "hosting", "plugin", "list", "--app-id", APP, "--resume", ID, "--output", "json",
    ]);
    assert_eq!(result(&output, 0)["data"]["execution"]["executionId"], ID);
    assert!(!f.journal().exists());
    runners.assert();
    poll.assert();
    submit.assert_calls(0);
}

#[path = "hosting_execution/process.rs"]
mod process;
#[path = "hosting_execution/recovery.rs"]
mod recovery;
#[path = "hosting_execution/trace.rs"]
mod trace;

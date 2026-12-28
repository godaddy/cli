//! `hosting log list` prints text that anyone visiting a customer's site can
//! influence (request paths, user agents). It must reach a terminal as visible
//! text, never as terminal control sequences.

use std::{
    fs,
    process::{Command, Output, Stdio},
};

use httpmock::{Method::GET, MockServer};
use serde_json::json;

const APP: &str = "MHWP-a1b2c3d4e5";
const TOKEN: &str = "mock-oauth-access";
const READ: &str = "hosting.log:read";

/// Title change, line erase, carriage return, C1 CSI and a bidi override.
const HOSTILE: &str = "GET /\u{1b}]0;pwned\u{7}\u{1b}[2K\rfine \u{9b}31m \u{202e}gnp.exe";

struct Fixture {
    server: MockServer,
    config: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let fixture = Self {
            server: MockServer::start(),
            config: tempfile::tempdir().expect("temporary config directory"),
        };
        let credentials = fixture.config.path().join("gddy/credentials");
        fs::create_dir_all(&credentials).expect("credential directory");
        let origin = fixture.server.base_url();
        fs::write(
            fixture.config.path().join("gddy/environments.toml"),
            format!(
                "[mock]\napi_url = \"{origin}\"\nhosting_api_url = \"{origin}/v1/hosting\"\nclient_id = \"mock-client\"\n"
            ),
        )
        .expect("configure the loopback environment");
        cli_engine::fs::write_string_atomic(
            &credentials.join("godaddy-mock.json"),
            &json!({
                "access_token": TOKEN,
                "id_token": "e30.eyJzdWIiOiJjdXN0b21lci1vbmUifQ.signature",
                "expires_at": chrono::Utc::now().timestamp() + 3600,
                "scopes": [READ],
            })
            .to_string(),
        )
        .expect("write OAuth test credential");
        fixture
    }

    fn log_list(&self, output: &str) -> Output {
        Command::new(env!("CARGO_BIN_EXE_gddy"))
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("XDG_CONFIG_HOME", self.config.path())
            .env("TMPDIR", self.config.path())
            .env("GDDY_CREDENTIAL_STORE", "file")
            .current_dir(self.config.path())
            .args(["--env", "mock", "hosting", "log", "list"])
            .args(["--app-id", APP, "--output", output])
            .args(["--fields", "timestamp,level,message"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .expect("run gddy")
    }
}

fn serve_hostile_log(fixture: &Fixture) {
    fixture.server.mock(|when, then| {
        when.method(GET)
            .path(format!("/v1/hosting/apps/{APP}/logs"))
            .header("authorization", format!("Bearer {TOKEN}"));
        then.status(200).json_body(json!({
            "items": [{
                "timestamp": "2026-12-28T00:00:00Z",
                "level": "INFO",
                "source": "STDOUT",
                "message": HOSTILE,
            }],
            "links": [],
        }));
    });
}

fn is_terminal_active(ch: char) -> bool {
    (ch.is_control() && !matches!(ch, '\n' | '\t'))
        || matches!(ch, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

#[test]
fn human_output_shows_control_characters_as_visible_escapes() {
    let fixture = Fixture::new();
    serve_hostile_log(&fixture);

    let output = fixture.log_list("human");

    let stdout = String::from_utf8(output.stdout).expect("utf-8 output");
    assert!(output.status.success(), "{stdout}");
    assert!(
        !stdout.chars().any(is_terminal_active),
        "terminal-active characters reached the output: {stdout:?}"
    );
    assert!(stdout.contains("\\u{1b}]0;pwned"), "{stdout}");
}

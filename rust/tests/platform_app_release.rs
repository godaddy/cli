//! Exercise release planning and submission through the real command pipeline.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::{Arc, Mutex},
};

use httpmock::{Method::POST, MockServer};
use serde_json::{Value, json};

const APPLICATION_ID: &str = "00000000-0000-4000-8000-000000000002";
const VERSION: &str = "1.2.3";
const TOKEN: &str = "release-mock-access";
const MANIFEST: &str = r#"name = "release-fixture"
client_id = "00000000-0000-4000-8000-000000000001"
description = "Tracked application description"
version = "0.1.0"
url = "https://gpa.example.com"
proxy_url = "https://gpa.example.com"
authorization_scopes = ["openid"]

[[actions]]
name = "commerce.shipping-rates.calculate"
url = "/actions/shipping"

[[subscriptions.webhook]]
name = "order-created"
events = ["commerce.order.created"]
url = "/webhooks/orders"

[[dependencies]]
[[dependencies.feature]]
name = "checkout"
state = "REQUIRED"

[[settings]]
group = "shipping"
slug = "shipping-preferences"
title = "Shipping preferences"
entryPath = "/settings/shipping"
capabilities = ["read", "open"]
presentationFile = "presentation.json"
"#;

fn presentation() -> Value {
    json!({
        "type": "link",
        "schemaVersion": "settings-link-v1",
        "label": "Configure shipping",
        "openMode": "new-window"
    })
}

struct Fixture {
    root: tempfile::TempDir,
    project: PathBuf,
    config: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().expect("temporary release fixture");
        let project = root.path().join("project");
        let config = root.path().join("config");
        fs::create_dir_all(project.join("gpa")).expect("manifest directory");
        fs::create_dir_all(&config).expect("empty CLI configuration directory");
        let project = fs::canonicalize(project).expect("canonical project directory");
        let config = fs::canonicalize(config).expect("canonical configuration directory");
        fs::write(project.join("gpa/godaddy.toml"), MANIFEST).expect("write manifest");
        fs::write(
            project.join("gpa/presentation.json"),
            serde_json::to_vec(&presentation()).expect("encode presentation"),
        )
        .expect("write presentation");
        Self {
            root,
            project,
            config,
        }
    }

    fn mock_environment(&self, server: &MockServer) {
        fs::create_dir_all(self.config.join("gddy")).expect("environment directory");
        fs::write(
            self.config.join("gddy/environments.toml"),
            format!(
                "[mock]\napi_url = {:?}\nclient_id = \"mock-client\"\n",
                server.base_url()
            ),
        )
        .expect("write loopback environment");
    }

    fn credentials(&self) {
        let directory = self.config.join("gddy/credentials");
        fs::create_dir_all(&directory).expect("credential directory");
        cli_engine::fs::write_string_atomic(
            &directory.join("godaddy-mock.json"),
            &json!({
                "access_token": TOKEN,
                "id_token": "e30.eyJzdWIiOiJjdXN0b21lci1vbmUifQ.signature",
                "expires_at": chrono::Utc::now().timestamp() + 3600,
                "scopes": ["apps.app-registry:read", "apps.app-registry:write"]
            })
            .to_string(),
        )
        .expect("write nonexpired fixture credential");
    }

    fn release(
        &self,
        environment: &str,
        dry_run: bool,
        manifest: Option<&str>,
        description: Option<&str>,
    ) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_gddy"));
        command
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("XDG_CONFIG_HOME", &self.config)
            .env("TMPDIR", self.root.path())
            .env("TMP", self.root.path())
            .env("TEMP", self.root.path())
            .env("CI", "true")
            .env("GDDY_CREDENTIAL_STORE", "file")
            .env("TOKIO_WORKER_THREADS", "2")
            .current_dir(&self.project)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .args([
                "--env",
                environment,
                "platform",
                "app",
                "release",
                "--application-id",
                APPLICATION_ID,
                "--version",
                VERSION,
                "--output",
                "json",
            ]);
        if dry_run {
            command.arg("--dry-run");
        }
        if let Some(path) = manifest {
            command.args(["--config", path]);
        }
        if let Some(description) = description {
            command.args(["--description", description]);
        }
        command
    }

    fn snapshot(&self) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
        fn visit(root: &Path, directory: &Path, entries: &mut BTreeMap<PathBuf, Option<Vec<u8>>>) {
            for entry in fs::read_dir(directory).expect("read fixture directory") {
                let entry = entry.expect("fixture entry");
                let path = entry.path();
                let relative = path.strip_prefix(root).expect("fixture-relative path");
                if entry.file_type().expect("fixture entry type").is_dir() {
                    entries.insert(relative.to_owned(), None);
                    visit(root, &path, entries);
                } else {
                    entries.insert(
                        relative.to_owned(),
                        Some(fs::read(&path).expect("read fixture file")),
                    );
                }
            }
        }
        let mut entries = BTreeMap::new();
        visit(self.root.path(), self.root.path(), &mut entries);
        entries
    }
}

fn document(output: &Output, success: bool) -> Value {
    assert_eq!(
        output.status.success(),
        success,
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let payload = if success {
        &output.stdout
    } else {
        &output.stderr
    };
    let parsed = serde_json::from_slice::<Value>(payload);
    assert!(
        parsed.is_ok(),
        "expected one JSON envelope: {parsed:?}; stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    parsed.expect("parse one JSON envelope")
}

#[test]
fn dry_run_without_auth_configuration_preserves_files_and_renders_the_complete_plan() {
    let fixture = Fixture::new();
    let before = fixture.snapshot();
    let output = fixture
        .release(
            "prod",
            true,
            Some("gpa/godaddy.toml"),
            Some("Release description from the command"),
        )
        .output()
        .expect("run unauthenticated preview");
    let envelope = document(&output, true);
    let plan = &envelope["data"];
    assert_eq!(plan["command"], "platform:app:release");
    assert_eq!(plan["action"], "dry-run: would execute");
    assert_eq!(plan["planVersion"], 1);
    assert_eq!(plan["operation"], "createRelease");
    assert_eq!(
        plan["manifestPath"],
        fixture
            .project
            .join("gpa/godaddy.toml")
            .to_str()
            .expect("temporary manifest path is UTF-8")
    );
    assert_eq!(plan["version"], VERSION);
    assert_eq!(plan["input"]["applicationId"], APPLICATION_ID);
    assert_eq!(plan["input"]["version"], VERSION);
    assert_eq!(
        plan["input"]["description"],
        "Release description from the command"
    );
    assert_eq!(
        plan["input"]["actions"],
        json!([{
            "name": "commerce.shipping-rates.calculate",
            "url": "/actions/shipping"
        }])
    );
    assert_eq!(
        plan["input"]["subscriptions"][0]["events"],
        json!(["commerce.order.created"])
    );
    assert_eq!(
        plan["input"]["featureDependencies"],
        json!([{ "name": "checkout", "state": "REQUIRED" }])
    );
    assert_eq!(plan["input"]["settings"][0]["presentation"], presentation());
    assert_eq!(
        plan["bindings"],
        json!({
            "applicationId": "--application-id",
            "version": "--version",
            "description": "--description"
        })
    );
    assert_eq!(
        plan["validation"],
        json!({ "local": "passed", "remote": "notChecked" })
    );
    assert_eq!(plan["warnings"], json!([]));
    assert!(
        envelope["next_actions"]
            .as_array()
            .is_none_or(Vec::is_empty)
    );
    let verbose = fixture
        .release("prod", true, Some("gpa/godaddy.toml"), None)
        .arg("--verbose=dry_run")
        .output()
        .expect("run preview with dry-run metadata");
    assert_eq!(document(&verbose, true)["metadata"]["dry_run"], true);
    assert_eq!(fixture.snapshot(), before, "preview changed fixture files");
}

#[test]
fn preview_input_exactly_matches_the_authenticated_registry_request() {
    for description in [None, Some("Explicit release description")] {
        let fixture = Fixture::new();
        let server = MockServer::start();
        fixture.mock_environment(&server);
        let captured = Arc::new(Mutex::new(None));
        let received = Arc::clone(&captured);
        let submission = server.mock(|when, then| {
            when.method(POST)
                .path("/v1/apps/app-registry-subgraph")
                .header("authorization", format!("Bearer {TOKEN}"))
                .is_true(move |request| {
                    let Ok(body) = serde_json::from_str::<Value>(&request.body_string()) else {
                        return false;
                    };
                    *received.lock().expect("capture request lock") =
                        Some(body["variables"]["input"].clone());
                    true
                });
            then.status(200).json_body(json!({
                "data": {
                    "createRelease": {
                        "id": "release-123",
                        "version": VERSION,
                        "description": null,
                        "createdAt": "2026-12-16T12:00:00Z",
                        "uiExtensions": [],
                        "nativeExtensions": [],
                        "settings": []
                    }
                }
            }));
        });
        let before = fixture.snapshot();
        let preview = fixture
            .release("mock", true, Some("gpa/godaddy.toml"), description)
            .output()
            .expect("run preview without a credential");
        let plan = document(&preview, true)["data"].clone();
        submission.assert_calls(0);
        assert_eq!(fixture.snapshot(), before);
        assert_eq!(plan["input"]["description"].as_str(), description);
        assert_eq!(
            plan["bindings"].get("description").is_some(),
            description.is_some()
        );

        fixture.credentials();
        let submitted = fixture
            .release("mock", false, Some("gpa/godaddy.toml"), description)
            .output()
            .expect("submit to loopback Registry");
        let envelope = document(&submitted, true);
        submission.assert_calls(1);
        assert_eq!(
            captured.lock().expect("capture lock").as_ref(),
            Some(&plan["input"]),
            "preview must contain the exact serialized submission input"
        );
        assert_eq!(envelope["data"]["id"], "release-123");
        assert_eq!(envelope["data"]["version"], VERSION);
        assert!(envelope["data"].get("planVersion").is_none());
        assert_ne!(envelope["metadata"]["dry_run"], true);
    }
}

#[test]
fn referenced_presentation_errors_are_identical_before_preview_or_submission_auth() {
    for (contents, expected) in [
        (None, "could not be read"),
        (Some("{ invalid JSON"), "is invalid"),
        (
            Some(r#"{"label":"Configure","openMode":"sideways"}"#),
            "is invalid",
        ),
    ] {
        let fixture = Fixture::new();
        let server = MockServer::start();
        fixture.mock_environment(&server);
        let network = server.mock(|when, then| {
            when.any_request();
            then.status(500);
        });
        let path = fixture.project.join("gpa/presentation.json");
        if let Some(contents) = contents {
            fs::write(&path, contents).expect("write invalid presentation");
        } else {
            fs::remove_file(&path).expect("remove referenced presentation");
        }
        let before = fixture.snapshot();
        let errors = [true, false].map(|dry_run| {
            let output = fixture
                .release("mock", dry_run, Some("gpa/godaddy.toml"), None)
                .output()
                .expect("run release with invalid referenced presentation");
            let envelope = document(&output, false);
            assert_eq!(envelope["error"]["code"], "VALIDATION_ERROR");
            let message = envelope["error"]["message"]
                .as_str()
                .expect("validation error contains a message string");
            assert!(message.contains("presentation"), "{message}");
            assert!(message.contains(expected), "{message}");
            envelope["error"].clone()
        });
        assert_eq!(errors[0], errors[1]);
        network.assert_calls(0);
        assert_eq!(fixture.snapshot(), before);
    }
}

#[test]
fn malformed_manifest_fails_identically_before_preview_or_submission_auth() {
    let fixture = Fixture::new();
    let server = MockServer::start();
    fixture.mock_environment(&server);
    let network = server.mock(|when, then| {
        when.any_request();
        then.status(500);
    });
    fs::write(
        fixture.project.join("gpa/godaddy.toml"),
        MANIFEST.replace("name = \"release-fixture\"", "name = \"Invalid Name\""),
    )
    .expect("write invalid manifest");
    let before = fixture.snapshot();
    let errors = [true, false].map(|dry_run| {
        let output = fixture
            .release("mock", dry_run, Some("gpa/godaddy.toml"), None)
            .output()
            .expect("run release with malformed manifest");
        let envelope = document(&output, false);
        assert_eq!(envelope["error"]["code"], "CONFIG_ERROR");
        assert!(
            envelope["error"]["message"]
                .as_str()
                .expect("manifest error contains a message string")
                .contains("name must match")
        );
        envelope["error"].clone()
    });
    assert_eq!(errors[0], errors[1]);
    network.assert_calls(0);
    assert_eq!(fixture.snapshot(), before);
}

#[test]
fn an_explicit_missing_manifest_is_rejected_before_auth_in_both_modes() {
    let fixture = Fixture::new();
    let server = MockServer::start();
    fixture.mock_environment(&server);
    let network = server.mock(|when, then| {
        when.any_request();
        then.status(500);
    });
    let before = fixture.snapshot();
    let errors = [true, false].map(|dry_run| {
        let output = fixture
            .release("mock", dry_run, Some("missing.toml"), None)
            .output()
            .expect("run release with explicit missing manifest");
        let envelope = document(&output, false);
        assert_eq!(envelope["error"]["code"], "CONFIG_ERROR");
        let message = envelope["error"]["message"]
            .as_str()
            .expect("validation error contains a message string");
        assert!(message.contains("missing.toml"), "{message}");
        assert!(message.contains("not found"), "{message}");
        envelope["error"].clone()
    });
    assert_eq!(errors[0], errors[1]);
    network.assert_calls(0);
    assert_eq!(fixture.snapshot(), before);
}

#[test]
fn the_selected_environment_still_selects_the_default_manifest() {
    let fixture = Fixture::new();
    let server = MockServer::start();
    fixture.mock_environment(&server);
    let network = server.mock(|when, then| {
        when.any_request();
        then.status(500);
    });
    let path = fixture.project.join("godaddy.mock.toml");
    fs::write(
        &path,
        MANIFEST.replace(
            "presentationFile = \"presentation.json\"",
            "presentationFile = \"gpa/presentation.json\"",
        ),
    )
    .expect("write selected environment manifest");
    let before = fixture.snapshot();
    let output = fixture
        .release("mock", true, None, None)
        .output()
        .expect("preview selected environment manifest");
    let envelope = document(&output, true);
    assert_eq!(
        envelope["data"]["manifestPath"],
        path.to_str().expect("temporary manifest path is UTF-8")
    );
    assert_eq!(
        envelope["data"]["input"]["settings"][0]["presentation"],
        presentation()
    );
    network.assert_calls(0);
    assert_eq!(fixture.snapshot(), before);
}

#[test]
fn an_absent_default_manifest_preserves_the_empty_release_preview_fallback() {
    let fixture = Fixture::new();
    let server = MockServer::start();
    fixture.mock_environment(&server);
    let network = server.mock(|when, then| {
        when.any_request();
        then.status(500);
    });
    let before = fixture.snapshot();
    let output = fixture
        .release("mock", true, None, None)
        .output()
        .expect("preview the legacy empty release fallback");
    let envelope = document(&output, true);
    let plan = &envelope["data"];
    assert_eq!(
        plan["manifestPath"],
        fixture
            .project
            .join("godaddy.mock.toml")
            .to_str()
            .expect("temporary manifest path is UTF-8")
    );
    assert_eq!(plan["input"]["applicationId"], APPLICATION_ID);
    assert_eq!(plan["input"]["version"], VERSION);
    for field in [
        "actions",
        "subscriptions",
        "settings",
        "featureDependencies",
        "uiExtensions",
    ] {
        assert_eq!(plan["input"][field], json!([]), "{field}");
    }
    assert!(
        plan["warnings"]
            .as_array()
            .expect("preview warnings")
            .iter()
            .any(|warning| warning.as_str().is_some_and(
                |text| text.contains("no manifest found") && text.contains("godaddy.mock.toml")
            ))
    );
    network.assert_calls(0);
    assert_eq!(fixture.snapshot(), before);
}

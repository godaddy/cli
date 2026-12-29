//! `shopping checkout complete` places an order only for the checkout session
//! the customer reviewed. These tests run the real command against a mock
//! Shopping API and count the requests that would place an order.

use std::{
    fs,
    process::{Command, Output, Stdio},
};

use httpmock::{
    Method::{GET, POST},
    Mock, MockServer,
};
use serde_json::{Value, json};

const CHECKOUT: &str = "checkout-1";
const TOKEN: &str = "mock-oauth-access";
const SCOPES: [&str; 2] = ["shopping.checkout:execute", "shopping.order:read"];

struct Fixture {
    server: MockServer,
    config: tempfile::TempDir,
}

fn session(status: &str, total: i64) -> Value {
    json!({
        "id": CHECKOUT,
        "status": status,
        "currency": "USD",
        "totals": [
            {"type": "subtotal", "amount": total},
            {"type": "total", "amount": total}
        ],
        "line_items": [{
            "id": "line-1",
            "quantity": 1,
            "item": {
                "id": "domain",
                "common_name": "example.com",
                "display_name": "example.com",
                "price": total,
                "title": ".com Domain Registration"
            },
            "totals": [{"type": "total", "amount": total}]
        }],
        "required_agreements": [{
            "key": "universal_terms_and_conditions",
            "title": "Universal Terms and Conditions",
            "url": "https://example.test/terms",
            "required": true
        }],
        "payment": {"instruments": [{"id": "payment-1", "selected": true}]}
    })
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
            format!("[mock]\napi_url = \"{origin}\"\nclient_id = \"mock-client\"\n"),
        )
        .expect("configure the loopback environment");
        cli_engine::fs::write_string_atomic(
            &credentials.join("godaddy-mock.json"),
            &json!({
                "access_token": TOKEN,
                "id_token": "e30.eyJzdWIiOiJjdXN0b21lci1vbmUifQ.signature",
                "expires_at": chrono::Utc::now().timestamp() + 3600,
                "scopes": SCOPES,
            })
            .to_string(),
        )
        .expect("write OAuth test credential");
        fixture
    }

    /// Serves `body` as the checkout session until replaced by a later call.
    fn serve_session(&self, body: &Value) -> Mock<'_> {
        self.server.mock(|when, then| {
            when.method(GET)
                .path(format!("/v1/shopping/checkout-sessions/{CHECKOUT}"));
            then.status(200).json_body(body.clone());
        })
    }

    /// Counts requests that place an order.
    fn serve_completion(&self) -> Mock<'_> {
        self.server.mock(|when, then| {
            when.method(POST).path(format!(
                "/v1/shopping/checkout-sessions/{CHECKOUT}/complete"
            ));
            then.status(200).json_body(json!({
                "id": CHECKOUT,
                "status": "completed",
                "order": {"id": "order-1"}
            }));
        })
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_gddy"))
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("XDG_CONFIG_HOME", self.config.path())
            .env("TMPDIR", self.config.path())
            .env("GDDY_CREDENTIAL_STORE", "file")
            .current_dir(self.config.path())
            .args(["--env", "mock", "shopping", "checkout"])
            .args(args)
            .args(["--output", "json"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .expect("run gddy")
    }

    /// The confirmation code `checkout get` shows for the session as served now.
    fn reviewed_code(&self) -> String {
        let output = self.run(&["get", CHECKOUT]);
        assert!(output.status.success(), "{}", text(&output));
        let shown: Value = serde_json::from_slice(&output.stdout).expect("JSON output");
        shown["data"]["confirmation_code"]
            .as_str()
            .expect("a ready session shows a confirmation code")
            .to_owned()
    }
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

#[test]
fn a_missing_code_never_reaches_the_order_service() {
    let fixture = Fixture::new();
    fixture.serve_session(&session("ready_for_complete", 939));
    let completion = fixture.serve_completion();

    let output = fixture.run(&["complete", CHECKOUT, "--agree"]);

    assert!(!output.status.success(), "{}", text(&output));
    assert!(text(&output).contains("--confirm"), "{}", text(&output));
    completion.assert_calls(0);
}

#[test]
fn a_code_for_a_changed_session_never_reaches_the_order_service() {
    let fixture = Fixture::new();
    let mut reviewed = fixture.serve_session(&session("ready_for_complete", 939));
    let code = fixture.reviewed_code();
    reviewed.delete();
    fixture.serve_session(&session("ready_for_complete", 1_939));
    let completion = fixture.serve_completion();

    let output = fixture.run(&["complete", CHECKOUT, "--agree", "--confirm", &code]);

    assert!(!output.status.success(), "{}", text(&output));
    assert!(
        text(&output).contains("changed since it was reviewed"),
        "{}",
        text(&output)
    );
    completion.assert_calls(0);
}

#[test]
fn a_session_that_is_not_ready_never_reaches_the_order_service() {
    for (status, reason) in [
        ("incomplete", "isn't ready to place an order"),
        (
            "complete_in_progress",
            "already been placed or is being placed",
        ),
        ("completed", "already been placed or is being placed"),
    ] {
        let fixture = Fixture::new();
        fixture.serve_session(&session(status, 939));
        let completion = fixture.serve_completion();

        let output = fixture.run(&[
            "complete",
            CHECKOUT,
            "--agree",
            "--confirm",
            "0123456789abcdef",
        ]);

        assert!(!output.status.success(), "{status}: {}", text(&output));
        assert!(
            text(&output).contains(reason),
            "{status}: {}",
            text(&output)
        );
        completion.assert_calls(0);
    }
}

#[test]
fn a_different_payment_method_than_the_reviewed_one_never_reaches_the_order_service() {
    let fixture = Fixture::new();
    fixture.serve_session(&session("ready_for_complete", 939));
    let completion = fixture.serve_completion();
    let code = fixture.reviewed_code();

    let output = fixture.run(&[
        "complete",
        CHECKOUT,
        "--agree",
        "--confirm",
        &code,
        "--payment-instrument",
        "payment-2",
    ]);

    assert!(!output.status.success(), "{}", text(&output));
    assert!(
        text(&output).contains("different payment method"),
        "{}",
        text(&output)
    );
    completion.assert_calls(0);
}

#[test]
fn a_payment_method_can_fill_in_when_none_is_selected() {
    let fixture = Fixture::new();
    let mut unselected = session("ready_for_complete", 939);
    unselected["payment"] = json!({"instruments": [{"id": "payment-1", "selected": false}]});
    fixture.serve_session(&unselected);
    let completion = fixture.serve_completion();
    let code = fixture.reviewed_code();

    let output = fixture.run(&[
        "complete",
        CHECKOUT,
        "--agree",
        "--confirm",
        &code,
        "--payment-instrument",
        "payment-1",
        "--dry-run",
    ]);

    assert!(output.status.success(), "{}", text(&output));
    completion.assert_calls(0);
}

#[test]
fn a_dry_run_with_the_reviewed_code_places_nothing() {
    let fixture = Fixture::new();
    fixture.serve_session(&session("ready_for_complete", 939));
    let completion = fixture.serve_completion();
    let code = fixture.reviewed_code();

    let output = fixture.run(&[
        "complete",
        CHECKOUT,
        "--agree",
        "--confirm",
        &code,
        "--dry-run",
    ]);

    assert!(output.status.success(), "{}", text(&output));
    assert!(text(&output).contains("dry-run"), "{}", text(&output));
    completion.assert_calls(0);
}

#[test]
fn the_reviewed_code_places_one_order_with_agreement_consent() {
    let fixture = Fixture::new();
    fixture.serve_session(&session("ready_for_complete", 939));
    let code = fixture.reviewed_code();
    let completion = fixture.server.mock(|when, then| {
        when.method(POST)
            .path(format!(
                "/v1/shopping/checkout-sessions/{CHECKOUT}/complete"
            ))
            .header_exists("idempotency-key")
            .json_body_includes(
                json!({"consent": {"agreement_types": ["universal_terms_and_conditions"]}})
                    .to_string(),
            );
        then.status(200).json_body(json!({
            "id": CHECKOUT,
            "status": "completed",
            "order": {"id": "order-1"}
        }));
    });

    let output = fixture.run(&["complete", CHECKOUT, "--agree", "--confirm", &code]);

    assert!(output.status.success(), "{}", text(&output));
    completion.assert_calls(1);
}

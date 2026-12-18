use clap::Parser;
use cli_engine::{OutputSchema, Tier};
use httpmock::prelude::*;
use serde_json::{Value, json};

use super::super::super::common::test_client;
use super::super::test_support::{code_of, error_body, fix_of, host_path, refused_body};
use super::*;

#[derive(Parser)]
struct Harness {
    #[command(flatten)]
    args: Args,
}

fn parse(values: &[&str]) -> Result<Args, clap::Error> {
    Harness::try_parse_from(["delete"].iter().chain(values)).map(|harness| harness.args)
}

fn hostnames(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

/// The service removes `hostname`.
async fn removes<'a>(server: &'a MockServer, hostname: &str) -> httpmock::Mock<'a> {
    let path = host_path(hostname);
    server
        .mock_async(move |when, then| {
            when.method(DELETE).path(path);
            then.status(204);
        })
        .await
}

/// The service answers a removal of `hostname` with an error.
async fn refuses<'a>(
    server: &'a MockServer,
    hostname: &str,
    status: u16,
    body: Value,
) -> httpmock::Mock<'a> {
    let path = host_path(hostname);
    server
        .mock_async(move |when, then| {
            when.method(DELETE).path(path);
            then.status(status).json_body(body);
        })
        .await
}

fn not_registered() -> Value {
    error_body("NOT_FOUND", "hostname is not onboarded")
}

#[test]
fn the_arguments_take_one_or_more_hostnames_in_the_form_the_service_stores() {
    let args = parse(&["Shop.Example.com", "*.Example.net."]).expect("parses");
    assert_eq!(args.hostname, ["shop.example.com", "*.example.net"]);

    let none = parse(&[]).expect_err("a hostname is required");
    assert_eq!(none.kind(), clap::error::ErrorKind::MissingRequiredArgument);

    let path = parse(&["shop.example.com/cart"]).expect_err("not a hostname");
    assert_eq!(path.kind(), clap::error::ErrorKind::ValueValidation);
}

#[tokio::test]
async fn delete_removes_each_hostname_and_reports_one_that_was_never_registered() {
    let server = MockServer::start_async().await;
    let wildcard = removes(&server, "*.example.net").await;
    let absent = refuses(&server, "shop.example.com", 404, not_registered()).await;
    let all = hostnames(&["*.example.net", "shop.example.com"]);

    let result = delete(&test_client(&server), &all, DomainForm::Unicode, false)
        .await
        .expect("a hostname that was never registered is not a failure");

    wildcard.assert_async().await;
    absent.assert_async().await;
    assert_eq!(
        result.data["hostnames"],
        json!([
            { "hostname": "*.example.net", "status": "removed" },
            { "hostname": "shop.example.com", "status": "not registered" },
        ])
    );
    assert_eq!(result.data["message"], TAKES_EFFECT);
    assert!(result.data.get("termsUrl").is_none(), "{}", result.data);
    assert!(!result.metadata.dry_run);
    assert_eq!(
        result.metadata.next_actions[0].command,
        "gddy domain-connect widget-host list"
    );
}

#[tokio::test]
async fn nothing_is_said_about_waiting_when_nothing_was_removed() {
    let server = MockServer::start_async().await;
    refuses(&server, "shop.example.com", 404, not_registered()).await;

    let result = delete(
        &test_client(&server),
        &hostnames(&["shop.example.com"]),
        DomainForm::Unicode,
        false,
    )
    .await
    .expect("ok");

    assert!(result.data.get("message").is_none(), "{}", result.data);
}

#[tokio::test]
async fn a_refused_hostname_fails_the_command_after_the_others_are_tried() {
    let server = MockServer::start_async().await;
    let refused = refuses(
        &server,
        "co.uk",
        400,
        refused_body(
            "path",
            "hostname must be under a registrable domain, not a public suffix",
        ),
    )
    .await;
    let removed = removes(&server, "shop.example.com").await;
    let all = hostnames(&["co.uk", "shop.example.com"]);

    let err = delete(&test_client(&server), &all, DomainForm::Unicode, false)
        .await
        .expect_err("one hostname was refused");

    refused.assert_async().await;
    removed.assert_async().await;
    assert_eq!(code_of(&err), "VALIDATION_ERROR");
    assert_eq!(
        err.to_string(),
        "Not every hostname was removed:\n  \
         co.uk: failed\n    \
         hostname must be under a registrable domain, not a public suffix\n  \
         shop.example.com: removed"
    );
}

#[tokio::test]
async fn a_failure_about_the_account_stops_before_the_hostnames_that_are_left() {
    let server = MockServer::start_async().await;
    let first = removes(&server, "a.example.com").await;
    let limited = refuses(
        &server,
        "b.example.com",
        429,
        error_body("TOO_MANY_REQUESTS", "Too many requests"),
    )
    .await;
    let third = removes(&server, "c.example.com").await;
    let all = hostnames(&["a.example.com", "b.example.com", "c.example.com"]);

    let err = delete(&test_client(&server), &all, DomainForm::Unicode, false)
        .await
        .expect_err("rate limited");

    first.assert_async().await;
    limited.assert_async().await;
    third.assert_calls_async(0).await;
    assert_eq!(code_of(&err), "NETWORK_ERROR");
    assert!(fix_of(&err).contains("Wait a minute"), "{}", fix_of(&err));
    let text = err.to_string();
    assert!(text.contains("a.example.com: removed"), "{text}");
    assert!(text.contains("b.example.com: failed"), "{text}");
    assert!(text.contains("c.example.com: not tried"), "{text}");
    assert!(
        fix_of(&err).contains("was not removed. Run the command again for it."),
        "{}",
        fix_of(&err)
    );
}

#[tokio::test]
async fn a_404_that_is_not_the_services_own_is_not_read_as_not_registered() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(DELETE);
            then.status(404).body("<html>Not Found</html>");
        })
        .await;

    let err = delete(
        &test_client(&server),
        &hostnames(&["shop.example.com"]),
        DomainForm::Unicode,
        false,
    )
    .await
    .expect_err("the service was not reached");

    assert_eq!(code_of(&err), "NOT_FOUND");
    assert!(fix_of(&err).contains("gddy env get"), "{}", fix_of(&err));
}

#[tokio::test]
async fn a_dry_run_removes_nothing_and_says_what_a_real_run_would_do() {
    let server = MockServer::start_async().await;
    let writes = server
        .mock_async(|when, then| {
            when.method(DELETE);
            then.status(204);
        })
        .await;
    let present = server
        .mock_async(|when, then| {
            when.method(GET).path(host_path("*.example.net"));
            then.status(200).json_body(
                json!({ "hostname": "*.example.net", "createdAt": "2026-12-01T10:00:00Z" }),
            );
        })
        .await;
    let absent = server
        .mock_async(|when, then| {
            when.method(GET).path(host_path("shop.example.com"));
            then.status(404).json_body(not_registered());
        })
        .await;
    let all = hostnames(&["*.example.net", "shop.example.com"]);

    let result = delete(&test_client(&server), &all, DomainForm::Unicode, true)
        .await
        .expect("ok");

    present.assert_async().await;
    absent.assert_async().await;
    writes.assert_calls_async(0).await;
    assert!(result.metadata.dry_run);
    assert_eq!(
        result.data["hostnames"],
        json!([
            { "hostname": "*.example.net", "status": "would remove" },
            { "hostname": "shop.example.com", "status": "not registered" },
        ])
    );
    assert!(result.data.get("message").is_none(), "{}", result.data);
    assert!(result.metadata.next_actions.is_empty());
}

#[tokio::test]
async fn a_dry_run_fails_where_the_real_run_would() {
    let server = MockServer::start_async().await;
    let denied = server
        .mock_async(|when, then| {
            when.method(GET);
            then.status(403)
                .json_body(error_body("FORBIDDEN", "Token type is not allowed"));
        })
        .await;
    let all = hostnames(&["a.example.com", "b.example.com"]);

    let err = delete(&test_client(&server), &all, DomainForm::Unicode, true)
        .await
        .expect_err("not allowed");

    denied.assert_calls_async(1).await;
    assert!(fix_of(&err).contains("gddy auth login"), "{}", fix_of(&err));
    assert!(
        err.to_string()
            .starts_with("Not every hostname can be removed:"),
        "{err}"
    );
}

#[test]
fn every_schema_field_is_a_field_of_the_result() {
    // What `delete` returns when a hostname was removed.
    let data = json!({
        "hostnames": [{ "hostname": "shop.example.com", "status": REMOVED }],
        "message": TAKES_EFFECT,
    });

    for field in DeleteOutput::fields() {
        assert!(data.get(field.name).is_some(), "{}", field.name);
    }
}

#[test]
fn delete_is_destructive_handles_dry_run_itself_and_asks_for_both_permissions() {
    let spec = command().spec;
    assert_eq!(spec.tier, Some(Tier::Destructive));
    let meta = spec.metadata();
    assert!(meta.dry_run_prompt);
    assert!(meta.handles_dry_run);
    assert_eq!(
        meta.scopes,
        [DOMAIN_CONNECT_TEMPLATE_READ, DOMAIN_CONNECT_TEMPLATE_WRITE]
    );
}

#[test]
fn the_help_says_nothing_is_asked_and_how_to_look_first() {
    let long = command().spec.long.unwrap_or_default();

    assert!(long.contains("doesn't ask before it removes"), "{long}");
    assert!(long.contains("--dry-run"), "{long}");
    assert!(long.contains("widget-host list"), "{long}");
    assert!(long.contains("'*.example.com'"), "{long}");
    // It says what the result says about waiting.
    assert!(long.contains("a minute or two"), "{long}");
    assert!(TAKES_EFFECT.contains("a minute or two"));
}

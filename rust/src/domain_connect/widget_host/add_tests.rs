use clap::Parser;
use cli_engine::OutputSchema;
use httpmock::prelude::*;
use serde_json::{Value, json};

use super::super::super::common::test_client;
use super::super::test_support::{
    HOSTS, code_of, envelope, error_body, fix_of, host_path, refused_body,
};
use super::*;

#[derive(Parser)]
struct Harness {
    #[command(flatten)]
    args: Args,
}

fn parse(values: &[&str]) -> Result<Args, clap::Error> {
    Harness::try_parse_from(["add"].iter().chain(values)).map(|harness| harness.args)
}

fn hostnames(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

/// The service registers `hostname`.
async fn registers<'a>(server: &'a MockServer, hostname: &str) -> httpmock::Mock<'a> {
    let hostname = hostname.to_owned();
    server
        .mock_async(move |when, then| {
            when.method(POST)
                .path(HOSTS)
                .json_body(json!({ "hostname": hostname }));
            then.status(201)
                .json_body(json!({ "hostname": hostname, "createdAt": "2026-12-01T10:00:00Z" }));
        })
        .await
}

/// The service answers a registration of `hostname` with an error.
async fn refuses<'a>(
    server: &'a MockServer,
    hostname: &str,
    status: u16,
    body: Value,
) -> httpmock::Mock<'a> {
    let hostname = hostname.to_owned();
    server
        .mock_async(move |when, then| {
            when.method(POST)
                .path(HOSTS)
                .json_body(json!({ "hostname": hostname }));
            then.status(status).json_body(body);
        })
        .await
}

#[test]
fn the_arguments_take_one_or_more_hostnames_in_the_form_the_service_stores() {
    let args = parse(&["Shop.Example.com", "*.Example.net."]).expect("parses");
    assert_eq!(args.hostname, ["shop.example.com", "*.example.net"]);

    let none = parse(&[]).expect_err("a hostname is required");
    assert_eq!(none.kind(), clap::error::ErrorKind::MissingRequiredArgument);

    let url = parse(&["https://shop.example.com"]).expect_err("not a hostname");
    assert_eq!(url.kind(), clap::error::ErrorKind::ValueValidation);
    assert!(url.to_string().contains("without https://"), "{url}");
}

#[tokio::test]
async fn add_registers_each_hostname_and_reports_one_the_account_already_has() {
    let server = MockServer::start_async().await;
    let first = registers(&server, "shop.example.com").await;
    let second = refuses(
        &server,
        "*.example.net",
        409,
        error_body("CONFLICT", "hostname is already onboarded by this shopper"),
    )
    .await;
    let all = hostnames(&["shop.example.com", "*.example.net"]);

    let result = add(&test_client(&server), &all, DomainForm::Unicode, false)
        .await
        .expect("an existing hostname is not a failure");

    first.assert_async().await;
    second.assert_async().await;
    assert_eq!(
        result.data["hostnames"],
        json!([
            { "hostname": "shop.example.com", "status": "added" },
            { "hostname": "*.example.net", "status": "already registered" },
        ])
    );
    assert_eq!(result.data["termsUrl"], TERMS_URL);
    assert_eq!(result.data["message"], TAKES_EFFECT);
    assert!(!result.metadata.dry_run);
    assert_eq!(
        result.metadata.next_actions[0].command,
        "gddy domain-connect widget-host list"
    );
}

#[tokio::test]
async fn nothing_is_said_about_waiting_when_nothing_was_added() {
    let server = MockServer::start_async().await;
    refuses(
        &server,
        "shop.example.com",
        409,
        error_body("CONFLICT", "hostname is already onboarded by this shopper"),
    )
    .await;

    let result = add(
        &test_client(&server),
        &hostnames(&["shop.example.com"]),
        DomainForm::Unicode,
        false,
    )
    .await
    .expect("ok");

    assert!(result.data.get("message").is_none(), "{}", result.data);
    assert_eq!(result.data["termsUrl"], TERMS_URL);
}

#[tokio::test]
async fn a_refused_hostname_fails_the_command_after_the_others_are_tried() {
    let server = MockServer::start_async().await;
    let refused = refuses(
        &server,
        "co.uk",
        400,
        refused_body(
            "body",
            "hostname must be under a registrable domain, not a public suffix",
        ),
    )
    .await;
    let registered = registers(&server, "shop.example.com").await;
    let all = hostnames(&["co.uk", "shop.example.com"]);

    let err = add(&test_client(&server), &all, DomainForm::Unicode, false)
        .await
        .expect_err("one hostname was refused");

    refused.assert_async().await;
    registered.assert_async().await;
    assert_eq!(code_of(&err), "VALIDATION_ERROR");
    assert_eq!(
        err.to_string(),
        "Not every hostname was registered:\n  \
         co.uk: failed\n    \
         hostname must be under a registrable domain, not a public suffix\n  \
         shop.example.com: added"
    );
    assert!(fix_of(&err).contains("co.uk"), "{}", fix_of(&err));
    assert!(
        fix_of(&err).contains("was not registered. Run the command again for it."),
        "{}",
        fix_of(&err)
    );
}

#[tokio::test]
async fn reaching_the_limit_stops_before_the_hostnames_that_are_left() {
    let server = MockServer::start_async().await;
    let first = registers(&server, "a.example.com").await;
    let limit = refuses(
        &server,
        "b.example.com",
        422,
        error_body(
            "UNPROCESSABLE_ENTITY",
            "a shopper may onboard at most 50 hostnames",
        ),
    )
    .await;
    let third = registers(&server, "c.example.com").await;
    let all = hostnames(&["a.example.com", "b.example.com", "c.example.com"]);

    let err = add(&test_client(&server), &all, DomainForm::Unicode, false)
        .await
        .expect_err("at the limit");

    first.assert_async().await;
    limit.assert_async().await;
    third.assert_calls_async(0).await;
    assert_eq!(code_of(&err), "CONFLICT");
    let text = err.to_string();
    assert!(text.contains("a.example.com: added"), "{text}");
    assert!(text.contains("b.example.com: failed"), "{text}");
    assert!(text.contains("limit of registered hostnames"), "{text}");
    assert!(text.contains("c.example.com: not tried"), "{text}");
    assert!(!text.contains("shopper"), "{text}");
    assert!(
        fix_of(&err).contains("widget-host delete"),
        "{}",
        fix_of(&err)
    );
    assert_eq!(
        envelope(&err).next_actions[0].command,
        "gddy domain-connect widget-host list"
    );
}

#[tokio::test]
async fn a_dry_run_registers_nothing_and_says_what_a_real_run_would_do() {
    let server = MockServer::start_async().await;
    let writes = server
        .mock_async(|when, then| {
            when.method(POST);
            then.status(201).json_body(
                json!({ "hostname": "x.example.com", "createdAt": "2026-12-01T10:00:00Z" }),
            );
        })
        .await;
    let absent = server
        .mock_async(|when, then| {
            when.method(GET).path(host_path("shop.example.com"));
            then.status(404)
                .json_body(error_body("NOT_FOUND", "hostname is not onboarded"));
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
    let all = hostnames(&["shop.example.com", "*.example.net"]);

    let result = add(&test_client(&server), &all, DomainForm::Unicode, true)
        .await
        .expect("ok");

    absent.assert_async().await;
    present.assert_async().await;
    writes.assert_calls_async(0).await;
    assert!(result.metadata.dry_run);
    assert_eq!(
        result.data["hostnames"],
        json!([
            { "hostname": "shop.example.com", "status": "would add" },
            { "hostname": "*.example.net", "status": "already registered" },
        ])
    );
    // Nothing was added, so there is nothing to wait for or to look at.
    assert!(result.data.get("message").is_none(), "{}", result.data);
    assert!(result.metadata.next_actions.is_empty());
}

#[tokio::test]
async fn a_dry_run_fails_on_a_hostname_the_real_run_would_be_refused() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(GET).path(host_path("co.uk"));
            then.status(400).json_body(refused_body(
                "path",
                "hostname must be under a registrable domain, not a public suffix",
            ));
        })
        .await;

    let err = add(
        &test_client(&server),
        &hostnames(&["co.uk"]),
        DomainForm::Unicode,
        true,
    )
    .await
    .expect_err("refused");

    assert_eq!(code_of(&err), "VALIDATION_ERROR");
    assert_eq!(
        err.to_string(),
        "co.uk can't be registered: hostname must be under a registrable domain, not a \
         public suffix"
    );
}

#[tokio::test]
async fn a_dry_run_fails_where_the_real_run_would_for_the_account() {
    let server = MockServer::start_async().await;
    let denied = server
        .mock_async(|when, then| {
            when.method(GET);
            then.status(403)
                .json_body(error_body("FORBIDDEN", "Token type is not allowed"));
        })
        .await;
    let all = hostnames(&["a.example.com", "b.example.com"]);

    let err = add(&test_client(&server), &all, DomainForm::Unicode, true)
        .await
        .expect_err("not allowed");

    // The second hostname would be refused for the same reason.
    denied.assert_calls_async(1).await;
    assert!(fix_of(&err).contains("gddy auth login"), "{}", fix_of(&err));
    assert!(
        err.to_string().contains("b.example.com: not tried"),
        "{err}"
    );
}

#[test]
fn every_view_column_and_schema_field_is_a_field_of_the_result() {
    // What `add` returns when a hostname was added.
    let data = json!({
        "hostnames": [{ "hostname": "shop.example.com", "status": ADDED }],
        "message": TAKES_EFFECT,
        "termsUrl": TERMS_URL,
    });

    for column in result_columns() {
        assert!(data.get(&column.field).is_some(), "{}", column.field);
    }
    for field in AddOutput::fields() {
        assert!(data.get(field.name).is_some(), "{}", field.name);
    }
}

#[test]
fn add_handles_dry_run_itself_and_asks_for_both_permissions() {
    let meta = command().spec.metadata();
    assert!(meta.dry_run_prompt);
    assert!(meta.handles_dry_run);
    assert_eq!(
        meta.scopes,
        [DOMAIN_CONNECT_TEMPLATE_READ, DOMAIN_CONNECT_TEMPLATE_WRITE]
    );
}

#[test]
fn the_help_gives_the_terms_link_and_quotes_the_wildcard() {
    let long = command().spec.long.unwrap_or_default();

    assert!(long.contains(TERMS_URL), "{long}");
    assert!(long.contains("terms and conditions"), "{long}");
    assert!(long.contains("'*.example.com'"), "{long}");
    assert!(
        long.contains("widget-host add shop.example.com '*.example.net'"),
        "{long}"
    );
    assert!(long.contains("--dry-run"), "{long}");
    // It says what the result says about waiting.
    assert!(long.contains("a minute or two"), "{long}");
    assert!(TAKES_EFFECT.contains("a minute or two"));
}

#[test]
fn the_guide_gives_the_same_terms_link_and_covers_the_three_commands() {
    let guide = include_str!("../guides/domain-connect.md");

    assert!(guide.contains(&format!("]({TERMS_URL})")), "{TERMS_URL}");
    for command in ["add", "list", "delete"] {
        assert!(
            guide.contains(&format!("gddy domain-connect widget-host {command}")),
            "the guide has no example of widget-host {command}"
        );
    }
    // Every pointer to the section names a heading the guide has.
    const SECTION: &str = "Register the hostnames that show the widget";
    assert!(guide.contains(&format!("\n## {SECTION}\n")));
    assert_eq!(guide.matches(&format!("\"{SECTION}\" section")).count(), 3);
    // The limit guards against abuse and can change, so no text gives a number.
    let long = command().spec.long.unwrap_or_default();
    for text in [guide, long.as_str()] {
        assert!(text.contains("limit"), "{text}");
        assert!(!text.contains("50 hostnames"), "{text}");
    }
    // A provider ID that a submit did not register is added like any other.
    assert!(guide.contains("If `list` doesn't show the provider ID"));
    assert!(long.contains("widget-host list` doesn't show it, add it here"));
    // What the guide says about waiting is what the commands say.
    assert!(
        guide.contains("The widget can take a minute or two to start working on a new hostname.")
    );
    assert!(guide.contains(TAKES_EFFECT));
}

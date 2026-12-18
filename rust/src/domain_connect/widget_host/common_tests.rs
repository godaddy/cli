use httpmock::prelude::*;
use serde_json::json;

use super::super::super::common::test_client;
use super::super::test_support::{
    HOSTS, code_of, envelope, error_body, fix_of, host_path, refused_body,
};
use super::*;

#[test]
fn a_hostname_is_sent_in_the_form_the_service_stores() {
    for (typed, sent) in [
        ("shop.example.com", "shop.example.com"),
        ("Shop.Example.COM", "shop.example.com"),
        ("  shop.example.com.  ", "shop.example.com"),
        ("*.example.com", "*.example.com"),
        ("*.Example.com.", "*.example.com"),
        ("münchen.de", "xn--mnchen-3ya.de"),
        ("*.münchen.de", "*.xn--mnchen-3ya.de"),
        ("xn--mnchen-3ya.de", "xn--mnchen-3ya.de"),
        ("a.b.c.d.e.f.g.h.example.com", "a.b.c.d.e.f.g.h.example.com"),
        ("*.b.c.d.e.f.g.h.example.com", "*.b.c.d.e.f.g.h.example.com"),
    ] {
        assert_eq!(parse_hostname(typed).as_deref(), Ok(sent), "{typed}");
    }
}

#[test]
fn a_value_that_is_not_a_hostname_is_refused_with_what_to_type() {
    let too_long = format!("{}.example.com", ["a".repeat(60).as_str(); 4].join("."));
    for (typed, says) in [
        ("https://shop.example.com", "without https://"),
        ("shop.example.com:8443", "without https://"),
        ("shop.example.com/cart", "without https://"),
        ("user@shop.example.com", "without https://"),
        ("shop example.com", "without https://"),
        ("[2001:db8::1]", "without https://"),
        ("shop.*.example.com", "* in the wrong place"),
        ("*shop.example.com", "* in the wrong place"),
        ("*.*.example.com", "* in the wrong place"),
        ("192.0.2.1", "is an IP address"),
        ("*.192.0.2.1", "is an IP address"),
        ("localhost", "is not a hostname"),
        ("*.com", "is not a hostname"),
        ("*", "* in the wrong place"),
        ("*.", "* in the wrong place"),
        ("*..com", "is not a hostname"),
        ("", "is not a hostname"),
        ("shop..example.com", "is not a hostname"),
        ("-shop.example.com", "is not a hostname"),
        ("shop_1.example.com", "is not a hostname"),
        ("shop%2Eexample.com", "is not a hostname"),
        ("a.b.c.d.e.f.g.h.i.example.com", "too many parts"),
        ("*.a.b.c.d.e.f.g.h.example.com", "too many parts"),
        (too_long.as_str(), "is not a hostname"),
    ] {
        let err = parse_hostname(typed).expect_err(typed);
        assert!(err.contains(says), "{typed}: {err}");
    }

    // The message says what to type instead, with the wildcard in quotes.
    let err = parse_hostname("https://shop.example.com").expect_err("a URL");
    assert!(err.contains("shop.example.com"), "{err}");
    assert!(err.contains("'*.example.com'"), "{err}");
}

#[test]
fn a_name_under_a_public_suffix_is_left_for_the_service_to_refuse() {
    // Only the service knows which names can be registered.
    assert_eq!(parse_hostname("co.uk").as_deref(), Ok("co.uk"));
    assert_eq!(parse_hostname("*.co.uk").as_deref(), Ok("*.co.uk"));
}

#[test]
fn a_hostname_given_twice_is_used_once_in_the_order_given() {
    let hostnames = ["b.example.com", "a.example.com", "b.example.com"]
        .map(str::to_owned)
        .to_vec();

    assert_eq!(unique(hostnames), ["b.example.com", "a.example.com"]);
}

#[tokio::test]
async fn list_returns_the_hostnames_in_the_order_the_service_sends() {
    let server = MockServer::start_async().await;
    let mock = server
        .mock_async(|when, then| {
            when.method(GET)
                .path(HOSTS)
                .header("authorization", "Bearer test-token")
                .header_exists("x-request-id");
            then.status(200).json_body(json!({ "items": [
                { "hostname": "*.example.com", "createdAt": "2026-12-01T10:00:00Z" },
                { "hostname": "shop.example.com", "createdAt": "2026-12-02T10:00:00Z" },
            ]}));
        })
        .await;

    let hosts = list(&test_client(&server)).await.expect("ok");

    mock.assert_async().await;
    let names: Vec<&str> = hosts.iter().map(|host| host.hostname.as_str()).collect();
    assert_eq!(names, ["*.example.com", "shop.example.com"]);
    assert_eq!(hosts[1].created_at.as_str(), "2026-12-02T10:00:00Z");
}

#[tokio::test]
async fn a_list_that_is_not_one_is_an_error_not_an_empty_list() {
    let server = MockServer::start_async().await;
    for body in [
        json!({ "name": "INTERNAL_ERROR", "message": "boom" }),
        json!({ "items": null }),
        json!({ "items": [{ "createdAt": "2026-12-01T10:00:00Z" }] }),
        json!({ "items": [{ "hostname": "shop.example.com" }] }),
    ] {
        let mock = server
            .mock_async(|when, then| {
                when.method(GET).path(HOSTS);
                then.status(200).json_body(body.clone());
            })
            .await;

        let err = list(&test_client(&server)).await.expect_err("not a list");

        assert_eq!(code_of(&err), "UNEXPECTED_ERROR", "{body}");
        assert!(fix_of(&err).contains("gddy update apply"), "{body}");
        mock.delete_async().await;
    }
}

#[tokio::test]
async fn a_failed_list_keeps_its_status_code_and_says_what_to_do() {
    let server = MockServer::start_async().await;
    for (status, name, code, fix) in [
        (
            401,
            "AUTHENTICATION_FAILED",
            "AUTH_REQUIRED",
            "gddy auth login",
        ),
        (403, "FORBIDDEN", "NETWORK_ERROR", "not allowed to manage"),
        (
            404,
            "NOT_FOUND",
            "NOT_FOUND",
            "could not reach the Domain Connect service",
        ),
        (429, "TOO_MANY_REQUESTS", "NETWORK_ERROR", "Wait a minute"),
        (500, "INTERNAL_ERROR", "NETWORK_ERROR", "server-side"),
    ] {
        let mock = server
            .mock_async(|when, then| {
                when.method(GET).path(HOSTS);
                then.status(status)
                    .json_body(error_body(name, "Something went wrong."));
            })
            .await;

        let err = list(&test_client(&server)).await.expect_err("error status");

        assert_eq!(code_of(&err), code, "status {status}");
        assert!(
            fix_of(&err).contains(fix),
            "status {status}: {}",
            fix_of(&err)
        );
        assert!(
            err.to_string()
                .contains(&format!("{name}: Something went wrong.")),
            "{err}"
        );
        mock.delete_async().await;
    }
}

#[test]
fn a_403_fix_names_no_internal_permission() {
    let problem = problem(
        Failure::Status {
            status: 403,
            body: error_body(
                "FORBIDDEN",
                "OAuth token is missing a required scope: domains.domain-connect-template:read",
            )
            .to_string(),
        },
        Call::List,
    );
    let fix = fix_of(&problem.into_cli_error());

    assert!(fix.contains("gddy auth login"), "{fix}");
    assert!(!fix.contains("domain-connect-template"), "{fix}");
    assert!(!fix.contains("scope"), "{fix}");
}

#[tokio::test]
async fn register_sends_the_hostname_and_reads_a_409_as_already_registered() {
    let server = MockServer::start_async().await;
    let created = server
        .mock_async(|when, then| {
            when.method(POST)
                .path(HOSTS)
                .header("authorization", "Bearer test-token")
                .json_body(json!({ "hostname": "*.example.com" }));
            then.status(201).json_body(
                json!({ "hostname": "*.example.com", "createdAt": "2026-12-01T10:00:00Z" }),
            );
        })
        .await;
    let conflict = server
        .mock_async(|when, then| {
            when.method(POST)
                .path(HOSTS)
                .json_body(json!({ "hostname": "shop.example.com" }));
            then.status(409).json_body(error_body(
                "CONFLICT",
                "hostname is already onboarded by this shopper",
            ));
        })
        .await;
    let client = test_client(&server);

    assert!(register(&client, "*.example.com").await.expect("created"));
    assert!(!register(&client, "shop.example.com").await.expect("kept"));

    created.assert_async().await;
    conflict.assert_async().await;
}

#[tokio::test]
async fn remove_reads_a_204_as_removed_and_the_services_404_as_not_registered() {
    let server = MockServer::start_async().await;
    let removed = server
        .mock_async(|when, then| {
            when.method(DELETE)
                .path(host_path("*.example.com"))
                .header("authorization", "Bearer test-token");
            then.status(204);
        })
        .await;
    let missing = server
        .mock_async(|when, then| {
            when.method(DELETE).path(host_path("shop.example.com"));
            then.status(404)
                .json_body(error_body("NOT_FOUND", "hostname is not onboarded"));
        })
        .await;
    let client = test_client(&server);

    assert!(remove(&client, "*.example.com").await.expect("removed"));
    assert!(!remove(&client, "shop.example.com").await.expect("absent"));

    removed.assert_async().await;
    missing.assert_async().await;
}

#[tokio::test]
async fn find_tells_a_registered_hostname_from_one_that_is_not() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(GET).path(host_path("*.example.com"));
            then.status(200).json_body(
                json!({ "hostname": "*.example.com", "createdAt": "2026-12-01T10:00:00Z" }),
            );
        })
        .await;
    server
        .mock_async(|when, then| {
            when.method(GET).path(host_path("shop.example.com"));
            then.status(404)
                .json_body(error_body("NOT_FOUND", "hostname is not onboarded"));
        })
        .await;
    let client = test_client(&server);

    assert!(find(&client, "*.example.com").await.expect("found"));
    assert!(!find(&client, "shop.example.com").await.expect("absent"));
}

#[tokio::test]
async fn a_404_or_409_that_is_not_the_services_own_is_an_error() {
    // A wrong address or anything between gddy and the service can answer
    // 404 or 409 too. Only the service's own answer says a hostname is not
    // there, or is there already.
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(DELETE);
            then.status(404).body("<html>Not Found</html>");
        })
        .await;
    server
        .mock_async(|when, then| {
            when.method(GET);
            then.status(404).json_body(json!({ "message": "no route" }));
        })
        .await;
    server
        .mock_async(|when, then| {
            when.method(POST);
            then.status(409).body("");
        })
        .await;
    let client = test_client(&server);

    let removing = remove(&client, "shop.example.com")
        .await
        .expect_err("not the service's 404");
    assert!(removing.stops);
    let err = removing.into_cli_error();
    assert_eq!(code_of(&err), "NOT_FOUND");
    assert!(fix_of(&err).contains("gddy env get"), "{}", fix_of(&err));

    let finding = find(&client, "shop.example.com")
        .await
        .expect_err("not the service's 404");
    assert!(finding.stops);

    let adding = register(&client, "shop.example.com")
        .await
        .expect_err("not the service's 409");
    assert!(adding.stops);
    assert_eq!(code_of(&adding.into_cli_error()), "NETWORK_ERROR");
}

#[tokio::test]
async fn a_refused_hostname_says_why_and_does_not_stop_the_others() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(POST).path(HOSTS);
            then.status(400).json_body(refused_body(
                "body",
                "hostname must be under a registrable domain, not a public suffix",
            ));
        })
        .await;

    let problem = register(&test_client(&server), "co.uk")
        .await
        .expect_err("refused");

    assert!(!problem.stops);
    let err = problem.into_cli_error();
    assert_eq!(code_of(&err), "VALIDATION_ERROR");
    assert_eq!(
        err.to_string(),
        "hostname must be under a registrable domain, not a public suffix"
    );
    assert!(
        fix_of(&err).contains("shop.example.com"),
        "{}",
        fix_of(&err)
    );
    assert!(fix_of(&err).contains("co.uk"), "{}", fix_of(&err));
}

#[tokio::test]
async fn reaching_the_limit_stops_the_run_and_says_how_to_make_room() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(POST).path(HOSTS);
            then.status(422).json_body(error_body(
                "UNPROCESSABLE_ENTITY",
                "a shopper may onboard at most 50 hostnames",
            ));
        })
        .await;

    let problem = register(&test_client(&server), "shop.example.com")
        .await
        .expect_err("at the limit");

    assert!(problem.stops);
    let err = problem.into_cli_error();
    assert_eq!(code_of(&err), "CONFLICT");
    // The service's own wording is not the customer's.
    assert!(!err.to_string().contains("shopper"), "{err}");
    assert!(err.to_string().contains("limit"), "{err}");
    assert!(
        fix_of(&err).contains("widget-host delete"),
        "{}",
        fix_of(&err)
    );
    let actions = envelope(&err).next_actions;
    assert_eq!(actions[0].command, "gddy domain-connect widget-host list");
}

#[test]
fn a_422_outside_a_registration_is_not_read_as_the_limit() {
    for call in [Call::List, Call::Find, Call::Remove] {
        let body = error_body("UNPROCESSABLE_ENTITY", "something else").to_string();
        let problem = problem(Failure::Status { status: 422, body }, call);

        assert!(problem.stops, "{call:?}");
        assert_eq!(
            code_of(&problem.into_cli_error()),
            "NETWORK_ERROR",
            "{call:?}"
        );
    }
}

#[test]
fn a_400_or_422_that_is_not_the_services_own_says_nothing_about_the_hostname() {
    // The same status from anything on the way to the service is not a
    // verdict on the hostname or on the limit, so the run stops there.
    for (status, body) in [
        (400, "<html>Bad Request</html>".to_owned()),
        (400, json!({ "message": "bad gateway request" }).to_string()),
        (422, String::new()),
    ] {
        let problem = problem(Failure::Status { status, body }, Call::Register);

        assert!(problem.stops, "status {status}");
        assert_eq!(
            code_of(&problem.into_cli_error()),
            "NETWORK_ERROR",
            "status {status}"
        );
    }
}

#[test]
fn a_400_on_the_list_is_not_about_a_hostname() {
    let body = refused_body("path", "X-Request-Id is not a UUID").to_string();
    let problem = problem(Failure::Status { status: 400, body }, Call::List);

    assert!(problem.stops);
    let err = problem.into_cli_error();
    assert_eq!(code_of(&err), "NETWORK_ERROR");
    assert!(
        !fix_of(&err).contains("shop.example.com"),
        "{}",
        fix_of(&err)
    );
}

fn failed(stops: bool, message: &str) -> Problem {
    Problem {
        error: GddyError::validation(message)
            .with_fix("Do this instead.")
            .with_system(SYSTEM),
        stops,
    }
}

fn hostnames(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn a_run_with_no_failure_reports_each_hostname_in_the_order_given() {
    let mut report = Report::new(DomainForm::Unicode);
    assert!(report.record("xn--mnchen-3ya.de", Ok("added")));
    assert!(report.record("*.example.com", Ok("already registered")));
    assert!(report.any("added"));
    assert!(!report.any("removed"));

    let rows = report
        .conclude(
            &hostnames(&["xn--mnchen-3ya.de", "*.example.com"]),
            "registered",
            false,
        )
        .expect("no failure");

    assert_eq!(
        rows,
        vec![
            json!({ "hostname": "münchen.de", "status": "added" }),
            json!({ "hostname": "*.example.com", "status": "already registered" }),
        ]
    );
}

#[test]
fn a_hostname_is_reported_in_punycode_when_asked() {
    let mut report = Report::new(DomainForm::Punycode);
    report.record("xn--mnchen-3ya.de", Ok("added"));

    let rows = report
        .conclude(&hostnames(&["xn--mnchen-3ya.de"]), "registered", false)
        .expect("no failure");

    assert_eq!(rows[0]["hostname"], "xn--mnchen-3ya.de");
}

#[test]
fn a_failure_about_one_hostname_lets_the_others_go_on() {
    let all = hostnames(&["a.example.com", "co.uk", "b.example.com"]);
    let mut report = Report::new(DomainForm::Unicode);
    assert!(report.record("a.example.com", Ok("added")));
    assert!(!report.any("failed"));
    assert!(report.record("co.uk", Err(failed(false, "not under a domain"))));
    assert!(report.record("b.example.com", Ok("added")));

    let err = report
        .conclude(&all, "registered", false)
        .expect_err("one failed");

    assert_eq!(
        err.to_string(),
        "Not every hostname was registered:\n  \
         a.example.com: added\n  \
         co.uk: failed\n    not under a domain\n  \
         b.example.com: added"
    );
    assert_eq!(code_of(&err), "VALIDATION_ERROR");
    // Nothing is kept for a hostname that failed, so the fix says to try it again.
    assert_eq!(
        fix_of(&err),
        "Do this instead. A hostname marked failed or not tried was not registered. Run the \
         command again for it."
    );
    assert_eq!(
        envelope(&err).error.map(|error| error.system),
        Some(SYSTEM.to_owned())
    );
}

#[test]
fn a_failure_about_the_account_stops_the_run_and_names_what_was_not_tried() {
    let all = hostnames(&["a.example.com", "b.example.com", "c.example.com"]);
    let mut report = Report::new(DomainForm::Unicode);
    assert!(report.record("a.example.com", Ok("added")));
    assert!(!report.record("b.example.com", Err(failed(true, "HTTP error 429"))));

    let err = report
        .conclude(&all, "registered", false)
        .expect_err("stopped");

    assert_eq!(
        err.to_string(),
        "Not every hostname was registered:\n  \
         a.example.com: added\n  \
         b.example.com: failed\n    HTTP error 429\n  \
         c.example.com: not tried"
    );
}

#[test]
fn the_error_is_about_the_problem_that_stopped_the_run() {
    let all = hostnames(&["co.uk", "b.example.com"]);
    let mut report = Report::new(DomainForm::Unicode);
    report.record("co.uk", Err(failed(false, "not under a domain")));
    let limit = Problem {
        error: GddyError::new(codes::CONFLICT, "limit reached")
            .with_fix("Remove one.")
            .with_next_action(list_action()),
        stops: true,
    };
    report.record("b.example.com", Err(limit));

    let err = report
        .conclude(&all, "registered", false)
        .expect_err("failed");

    assert_eq!(code_of(&err), "CONFLICT");
    assert_eq!(
        fix_of(&err),
        "Remove one. A hostname marked failed or not tried was not registered. Run the \
         command again for it."
    );
    assert_eq!(envelope(&err).next_actions.len(), 1);
    assert!(err.to_string().contains("co.uk: failed"), "{err}");
}

#[test]
fn a_single_hostname_that_failed_is_reported_in_one_line() {
    for (dry_run, says) in [
        (false, "co.uk was not registered: not under a domain"),
        (true, "co.uk can't be registered: not under a domain"),
    ] {
        let mut report = Report::new(DomainForm::Unicode);
        report.record("co.uk", Err(failed(false, "not under a domain")));

        let err = report
            .conclude(&hostnames(&["co.uk"]), "registered", dry_run)
            .expect_err("failed");

        assert_eq!(err.to_string(), says);
        // The message says it all, so the fix is the problem's own.
        assert_eq!(fix_of(&err), "Do this instead.");
    }
}

#[test]
fn a_dry_run_that_failed_says_what_can_be_done_not_what_was() {
    let all = hostnames(&["a.example.com", "co.uk"]);
    let mut report = Report::new(DomainForm::Unicode);
    report.record("a.example.com", Ok("would remove"));
    report.record("co.uk", Err(failed(false, "not under a domain")));

    let err = report.conclude(&all, "removed", true).expect_err("failed");

    assert!(
        err.to_string()
            .starts_with("Not every hostname can be removed:"),
        "{err}"
    );
    // A dry run changed nothing, so there is nothing to run again.
    assert_eq!(fix_of(&err), "Do this instead.");
}

#[test]
fn the_result_view_lists_each_hostname_in_full_with_its_status() {
    let long = "*.a-rather-long-subdomain.of-a-long.customer-facing.example.com";
    let data = json!({
        "hostnames": [
            { "hostname": long, "status": "added" },
            { "hostname": "shop.example.com", "status": "already registered" },
        ],
        "message": "The widget can take a minute or two.",
        "termsUrl": TERMS_URL,
    });

    let rendered = cli_engine::preview_human_view(&data, &result_columns());

    for cell in [
        long,
        "added",
        "shop.example.com",
        "already registered",
        "The widget can take a minute or two.",
        TERMS_URL,
    ] {
        assert!(rendered.contains(cell), "missing {cell:?} in:\n{rendered}");
    }

    // A result without a message or a link shows neither heading.
    let bare = json!({ "hostnames": [{ "hostname": "shop.example.com", "status": "removed" }] });
    let rendered = cli_engine::preview_human_view(&bare, &result_columns());
    assert!(!rendered.contains("Message"), "{rendered}");
    assert!(!rendered.contains("Terms"), "{rendered}");
}

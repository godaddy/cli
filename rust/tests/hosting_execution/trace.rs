use httpmock::Method::HEAD;

use super::*;

fn assert_metadata(trace: &str, status: &str, id: &str) {
    assert!(trace.contains(status) && trace.contains(id), "{trace}");
    for marker in [ARGUMENT, CAPTURE] {
        assert!(
            !trace.contains(marker),
            "transport or error leaked {marker:?}"
        );
    }
}

#[test]
fn named_trace_is_metadata_only_with_a_prefixed_api_url_and_large_output() {
    let f = Fixture::with_api_prefix("/proxy/api");
    let runner = f.runners("plugin.update");
    let submit = f.submit(
        "plugin.update",
        &["plugin", "update", ARGUMENT],
        "COMPLETED",
        true,
    );
    let captured = format!("{CAPTURE}\n{}", "x".repeat(160_000));
    let stdout = f.output("STDOUT", &captured);
    let stderr = f.output("STDERR", "");
    let out = f.named(&[
        "hosting",
        "plugin",
        "update",
        "--app-id",
        APP,
        "--plugin",
        ARGUMENT,
        "--output",
        "json",
        "--debug",
        "transport",
        "--verbose",
        "all,effective_args",
    ]);
    let document = result(&out, 0);
    assert_eq!(document["data"]["stdout"], captured);
    assert!(!text(&out.stdout).contains(ARGUMENT));
    let trace = text(&out.stderr);
    for (status, id) in [
        ("200", "runner-req"),
        ("202", "submit-req"),
        ("200", "output-STDOUT"),
        ("200", "output-STDERR"),
    ] {
        assert_metadata(trace, status, id);
    }
    assert!(
        !f.config.path().join("godaddy-cli").exists(),
        "output reached the spill path"
    );
    let journal = fs::read_to_string(f.journal()).expect("recovery file");
    assert!(!journal.contains(ARGUMENT) && !journal.contains(CAPTURE));
    for mock in [runner, submit, stdout, stderr] {
        mock.assert();
    }
}

#[test]
fn named_trace_and_diagnostics_redact_submit_refusal_and_malformed_output() {
    let f = Fixture::new();
    let runner = f.runners("plugin.update");
    let mut rejected = f.server.mock(|when, then| {
        when.method(POST).path(format!("{APPS}/executions"));
        then.status(403)
            .header("x-request-id", "policy-req")
            .header("x-echo", ARGUMENT)
            .json_body(json!({"message": format!("{ARGUMENT} {CAPTURE}"),
                "details": [{"issue": "POLICY_REJECTED", "description": CAPTURE}]}));
    });
    let args = [
        "hosting",
        "plugin",
        "update",
        "--app-id",
        APP,
        "--plugin",
        ARGUMENT,
        "--output",
        "json",
        "--debug",
        "transport",
        "--verbose",
        "args,effective_args,request_id",
    ];
    let out = f.named(&args);
    assert_eq!(out.status.code(), Some(11), "{}", text(&out.stderr));
    assert!(out.stdout.is_empty());
    let trace = text(&out.stderr);
    assert_metadata(trace, "403", "policy-req");
    assert!(trace.contains("POLICY_REJECTED"));
    rejected.assert();
    rejected.delete();

    let submit = f.submit(
        "plugin.update",
        &["plugin", "update", ARGUMENT],
        "FAILED",
        true,
    );
    let stdout = f.server.mock(|when, then| {
        when.method(GET)
            .path(format!("{APPS}/executions/{ID}/output"))
            .query_param("stream", "STDOUT");
        then.status(200)
            .header("x-request-id", "malformed-stdout")
            .body(format!("not json {ARGUMENT} {CAPTURE}"));
    });
    let stderr = f.output("STDERR", "valid stderr");
    let out = f.named(&args);
    let document = result(&out, 10);
    assert_eq!(document["data"]["execution"]["exitCode"], 7);
    assert!(document["data"]["stdout"].is_null());
    assert_eq!(document["data"]["stderr"], "valid stderr");
    assert_metadata(text(&out.stderr), "200", "malformed-stdout");
    let rendered = text(&out.stdout);
    assert_metadata(rendered, "200", "malformed-stdout");
    assert!(rendered.contains("Could not read STDOUT") && rendered.contains("--resume"));
    runner.assert_calls(2);
    for mock in [submit, stdout, stderr] {
        mock.assert();
    }
}

#[test]
fn generic_trace_redacts_bodies_for_operation_ids_and_literal_paths() {
    for (selector, api_prefix, literal_prefix) in [
        ("operation id", "", ""),
        ("full path", "", ""),
        ("catalog path", "", ""),
        ("full path", "/proxy/api", ""),
        ("full path", "", "/proxy/api"),
        ("base path", "/v1/hosting/apps", ""),
    ] {
        let operation_id = selector == "operation id";
        let composed = selector == "base path";
        let f = if composed {
            Fixture::with_base_paths(api_prefix, "/v1/hosting")
        } else {
            Fixture::with_api_prefix(api_prefix)
        };
        let body = json!({"runner":"WP_CLI","action":"plugin.update","command":["plugin","update",ARGUMENT]});
        let body = body.to_string();
        let literal_submit = format!("{literal_prefix}{APPS}/executions");
        let literal_output = format!("{literal_prefix}{APPS}/executions/{ID}/output");
        let (submit_path, output_path) = if composed {
            (literal_submit.clone(), literal_output.clone())
        } else {
            (
                format!("{api_prefix}{literal_submit}"),
                format!("{api_prefix}{literal_output}"),
            )
        };
        let post_selector = match selector {
            "operation id" => "createExecution",
            "catalog path" => literal_submit
                .strip_prefix("/v1/hosting")
                .expect("relative route"),
            "base path" => literal_submit.strip_prefix(api_prefix).expect("base path"),
            _ => &literal_submit,
        };
        let get_selector = match selector {
            "operation id" => "getExecutionOutput",
            "catalog path" => literal_output
                .strip_prefix("/v1/hosting")
                .expect("relative route"),
            "base path" => literal_output.strip_prefix(api_prefix).expect("base path"),
            _ => &literal_output,
        };
        let app_param = format!("appId={APP}");
        let exec_param = format!("executionId={ID}");
        let mut post = vec![
            "api",
            "call",
            post_selector,
            "--method",
            "POST",
            "--body",
            &body,
            "--output",
            "json",
            "--debug",
            "transport",
            "--verbose",
            "all",
        ];
        let mut get = vec![
            "api",
            "call",
            get_selector,
            "--output",
            "json",
            "--debug",
            "transport",
        ];
        let private_param = format!("traceNote={CAPTURE}");
        if operation_id {
            post.extend(["--param", &app_param]);
            get.extend(["--param", &app_param, "--param", &exec_param]);
        } else if composed {
            post.extend(["--param", &private_param]);
        }
        let expected_body = if composed {
            json!({"runner": "WP_CLI", "action": "plugin.update",
                "command": ["plugin", "update", ARGUMENT], "traceNote": CAPTURE})
        } else {
            serde_json::from_str::<Value>(&body).expect("request fixture")
        };

        let mut submit = f.server.mock(|when, then| {
            when.method(POST)
                .path(&submit_path)
                .json_body(expected_body.clone());
            then.status(202)
                .header("x-request-id", "generic-post-req")
                .json_body(execution("plugin.update", "COMPLETED", true));
        });
        let captured = format!("{CAPTURE}\n{}", "x".repeat(160_000));
        let mut output = f.server.mock(|when, then| {
            when.method(GET).path(&output_path);
            then.status(200)
                .header("x-request-id", "generic-output-req")
                .json_body(json!({"executionId": ID, "stream": "STDOUT", "content": captured}));
        });
        let out = f.named(&post);
        assert_eq!(result(&out, 0)["data"]["data"]["executionId"], ID);
        assert!(!text(&out.stdout).contains(ARGUMENT));
        assert!(!text(&out.stdout).contains(CAPTURE));
        assert_metadata(text(&out.stderr), "202", "generic-post-req");
        let out = f.named(&get);
        assert_eq!(result(&out, 0)["data"]["data"]["content"], captured);
        assert_metadata(text(&out.stderr), "200", "generic-output-req");
        submit.assert();
        output.assert();
        submit.delete();
        output.delete();

        let rejected = f.server.mock(|when, then| {
            when.method(POST)
                .path(&submit_path)
                .json_body(expected_body.clone());
            then.status(422)
                .header("x-request-id", "generic-refusal")
                .json_body(json!({"message": ARGUMENT, "details": [
                    {"issue": "IDEMPOTENCY_KEY_MISMATCH", "description": CAPTURE}
                ]}));
        });
        let malformed = f.server.mock(|when, then| {
            when.method(GET).path(&output_path);
            then.status(200)
                .header("x-request-id", "generic-malformed")
                .body(format!("{{malformed {ARGUMENT} {CAPTURE}"));
        });
        let refused = f.named(&post);
        assert_eq!(refused.status.code(), Some(1));
        assert!(refused.stdout.is_empty());
        let trace = text(&refused.stderr);
        assert_metadata(trace, "422", "generic-refusal");
        assert!(trace.contains("IDEMPOTENCY_KEY_MISMATCH"));
        let bad = f.named(&get);
        assert_eq!(bad.status.code(), Some(1));
        assert!(bad.stdout.is_empty());
        assert_metadata(text(&bad.stderr), "200", "generic-malformed");
        rejected.assert();
        malformed.assert();
        assert!(!f.config.path().join("godaddy-cli").exists());
    }
}

#[test]
fn execution_errors_with_or_without_graphql_in_the_path_use_safe_diagnostics() {
    let f = Fixture::new();
    for id in ["normal-run", "graphql-run"] {
        let route = format!("{APPS}/executions/{id}/output");
        let malformed = f.server.mock(|when, then| {
            when.method(GET).path(&route);
            then.status(200)
                .header("x-request-id", "wrong-shape")
                .json_body(json!({"errors": [{"message": format!("{ARGUMENT} {CAPTURE}")}]}));
        });
        let out = f.named(&[
            "api",
            "call",
            &route,
            "--output",
            "json",
            "--debug",
            "transport",
        ]);
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
        let trace = text(&out.stderr);
        assert_metadata(trace, "200", "wrong-shape");
        assert!(trace.contains("Unexpected response"), "{trace}");
        malformed.assert();
    }
}

#[test]
fn generic_execution_head_returns_null_data_with_metadata_only_tracing() {
    let f = Fixture::new();
    let path = format!("{APPS}/executions/{ID}");
    assert_execution_head_tracing(&f, &path, &[&path]);
}

#[test]
fn generic_execution_head_by_operation_id_redacts_traces_with_a_hosting_url_override() {
    let f = Fixture::with_base_paths("", "/proxy");
    f.scopes(&[READ]);
    assert_execution_head_tracing(
        &f,
        &format!("/proxy/apps/{APP}/executions/{ID}"),
        &[
            "getExecution",
            "--param",
            &format!("appId={APP}"),
            "--param",
            &format!("executionId={ID}"),
        ],
    );
}

fn assert_execution_head_tracing(f: &Fixture, path: &str, endpoint_args: &[&str]) {
    let header = format!("x-review-argument:{ARGUMENT}");
    let body = json!({"command": [ARGUMENT]}).to_string();
    let mut head = f.server.mock(|when, then| {
        when.method(HEAD)
            .path(path)
            .header("x-review-argument", ARGUMENT)
            .body_includes(ARGUMENT);
        then.status(200)
            .header("x-request-id", "execution-head")
            .header("x-echo", CAPTURE);
    });
    let mut args = vec!["api", "call"];
    args.extend_from_slice(endpoint_args);
    args.extend([
        "--method",
        "HEAD",
        "--header",
        &header,
        "--body",
        &body,
        "--include",
        "--output",
        "json",
        "--debug",
        "transport",
    ]);
    for extra_args in [&[][..], &["--dry-run"][..]] {
        let out = f.named(&[args.as_slice(), extra_args].concat());
        let response = &result(&out, 0)["data"];
        assert_eq!(response["status"], 200);
        assert_eq!(response.get("data"), Some(&Value::Null));
        assert_eq!(response["headers"]["x-echo"], CAPTURE);
        assert_metadata(text(&out.stderr), "200", "execution-head");
    }
    head.assert_calls(2);
    head.delete();

    let not_found = f.server.mock(|when, then| {
        when.method(HEAD).path(path);
        then.status(404)
            .header("x-request-id", "execution-head-missing")
            .header("x-echo", CAPTURE);
    });
    let out = f.named(&args);
    assert_eq!(out.status.code(), Some(4));
    assert!(out.stdout.is_empty());
    assert_metadata(text(&out.stderr), "404", "execution-head-missing");
    not_found.assert();
}

#[test]
fn generic_post_redirect_to_execution_output_withholds_the_response_body_from_trace() {
    for base_path in ["/v1/hosting", "/proxy"] {
        let f = Fixture::with_base_paths("", base_path);
        let output_path = format!("{base_path}/apps/{APP}/executions/{ID}/output");
        let redirect = f.server.mock(|when, then| {
            when.method(POST).path("/review-redirect");
            then.status(303).header("location", &output_path);
        });
        let output = f.server.mock(|when, then| {
            when.method(GET).path(&output_path);
            then.status(200)
                .header("x-request-id", "redirected-output")
                .json_body(json!({"executionId": ID, "stream": "STDOUT", "content": CAPTURE}));
        });
        let out = f.named(&[
            "api",
            "call",
            "/review-redirect",
            "--method",
            "POST",
            "--output",
            "json",
            "--debug",
            "transport",
        ]);
        assert_eq!(result(&out, 0)["data"]["data"]["content"], CAPTURE);
        assert_metadata(text(&out.stderr), "200", "redirected-output");
        redirect.assert();
        output.assert();

        let same_url_redirect = f.server.mock(|when, then| {
            when.method(POST).path(&output_path);
            then.status(303).header("location", &output_path);
        });
        let request_body = json!({"command": [ARGUMENT]}).to_string();
        let out = f.named(&[
            "api",
            "call",
            &output_path,
            "--method",
            "POST",
            "--body",
            &request_body,
            "--output",
            "json",
            "--debug",
            "transport",
            "--verbose",
            "all",
        ]);
        assert_eq!(result(&out, 0)["data"]["data"]["content"], CAPTURE);
        assert_metadata(text(&out.stderr), "200", "redirected-output");
        assert!(!text(&out.stdout).contains(ARGUMENT));
        same_url_redirect.assert();
        output.assert_calls(2);
    }
}

#[test]
fn generic_post_redirect_to_execution_submit_keeps_request_data_out_of_diagnostics() {
    let body = json!({"command": ["plugin", "update", ARGUMENT]}).to_string();
    let param = format!("traceNote={CAPTURE}");
    let endpoint = "/forward-submit";
    let args = [
        "api",
        "call",
        endpoint,
        "--method",
        "POST",
        "--body",
        &body,
        "--param",
        &param,
        "--output",
        "json",
        "--verbose",
        "all",
        "--debug",
        "transport",
    ];
    for (base_path, redirect_status) in [
        ("/v1/hosting", 307),
        ("/v1/hosting", 308),
        ("/proxy", 307),
        ("/proxy", 308),
        ("", 307),
    ] {
        let f = Fixture::with_base_paths("", base_path);
        let target = format!("{base_path}/apps/{APP}/executions");
        let redirect = f.server.mock(|when, then| {
            when.method(POST).path(endpoint);
            then.status(redirect_status).header("location", &target);
        });
        let mut accept = f.server.mock(|when, then| {
            when.method(POST).path(&target).json_body(json!({
                "command": ["plugin", "update", ARGUMENT], "traceNote": CAPTURE
            }));
            then.status(202)
                .header("x-request-id", "redirect-accepted")
                .header("x-private-echo", CAPTURE)
                .json_body(execution("plugin.update", "PENDING", false));
        });
        let output = f.named(&args);
        assert_eq!(result(&output, 0)["data"]["data"]["executionId"], ID);
        assert_metadata(text(&output.stderr), "202", "redirect-accepted");
        for marker in [ARGUMENT, CAPTURE] {
            assert!(
                !text(&output.stdout).contains(marker),
                "result exposed {marker}"
            );
        }
        accept.assert();
        accept.delete();

        let reject = f.server.mock(|when, then| {
            when.method(POST)
                .path(&target)
                .body_includes(ARGUMENT)
                .body_includes(CAPTURE);
            then.status(422)
                .header("x-request-id", "redirect-refused")
                .json_body(json!({"message": ARGUMENT, "details": [
                    {"issue": "IDEMPOTENCY_KEY_MISMATCH", "description": CAPTURE}
                ]}));
        });
        let output = f.named(&args);
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        let diagnostics = text(&output.stderr);
        assert_metadata(diagnostics, "422", "redirect-refused");
        assert!(diagnostics.contains("IDEMPOTENCY_KEY_MISMATCH"));
        assert!(!f.config.path().join("godaddy-cli").exists());
        reject.assert();
        redirect.assert_calls(2);
    }
}

#[test]
fn a_same_url_redirect_from_submit_uses_the_list_response_contract() {
    for base_path in ["/v1/hosting", "/proxy"] {
        let f = Fixture::with_base_paths("", base_path);
        let path = format!("{base_path}/apps/{APP}/executions");
        let redirect = f.server.mock(|when, then| {
            when.method(POST).path(&path).body_includes(ARGUMENT);
            then.status(303).header("location", &path);
        });
        let list = f.server.mock(|when, then| {
            when.method(GET).path(&path);
            then.status(200)
                .header("x-request-id", "redirected-list")
                .json_body(json!({"items": []}));
        });
        let out = f.named(&[
            "api",
            "call",
            "createExecution",
            "--method",
            "POST",
            "--param",
            &format!("appId={APP}"),
            "--body",
            &json!({"command": [ARGUMENT]}).to_string(),
            "--output",
            "json",
            "--debug",
            "transport",
        ]);
        assert_eq!(result(&out, 0)["data"]["data"]["items"], json!([]));
        assert_metadata(text(&out.stderr), "200", "redirected-list");
        redirect.assert();
        list.assert();
    }
}

#[test]
fn generic_execution_response_validation_checks_nested_and_optional_fields() {
    let f = Fixture::new();
    for (path, response) in [
        (
            format!("{APPS}/execution-runners"),
            json!({"items": [CAPTURE]}),
        ),
        (format!("{APPS}/executions"), json!({"items": [CAPTURE]})),
        (
            format!("{APPS}/executions/{ID}/output"),
            json!({
                "executionId": ID, "stream": "STDOUT", "content": CAPTURE, "truncated": ARGUMENT,
            }),
        ),
    ] {
        let malformed = f.server.mock(|when, then| {
            when.method(GET).path(&path);
            then.status(200)
                .header("x-request-id", "invalid-response-shape")
                .json_body(response);
        });
        let out = f.named(&[
            "api",
            "call",
            &path,
            "--output",
            "json",
            "--debug",
            "transport",
        ]);
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stdout.is_empty());
        assert_metadata(text(&out.stderr), "200", "invalid-response-shape");
        assert!(text(&out.stderr).contains("Unexpected response"));
        malformed.assert();
    }
}

#[test]
fn generic_execution_validation_errors_omit_malformed_argument_values() {
    let f = Fixture::new();
    let unexpected = f.server.mock(|_, then| {
        then.status(500);
    });
    for (flag, hint) in [
        ("--param", "expected name=value"),
        ("--field", "expected key=value"),
        ("--header", "expected KEY:VALUE"),
    ] {
        let out = f.named(&[
            "api",
            "call",
            "createExecution",
            "--method",
            "POST",
            "--param",
            &format!("appId={APP}"),
            flag,
            ARGUMENT,
            "--output",
            "json",
            "--verbose",
            "all",
        ]);
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
        let diagnostic = text(&out.stderr);
        assert!(diagnostic.contains(hint), "{diagnostic}");
        assert!(!diagnostic.contains(ARGUMENT));
    }
    unexpected.assert_calls(0);
}

#[test]
fn ambiguous_execution_selector_withholds_verbose_request_arguments() {
    let f = Fixture::new();
    let unexpected = f.server.mock(|_, then| {
        then.status(500);
    });
    let out = f.named(&[
        "api",
        "call",
        "executions",
        "--method",
        "POST",
        "--body",
        &json!({"command": [ARGUMENT]}).to_string(),
        "--param",
        &format!("appId={CAPTURE}"),
        "--verbose",
        "all",
        "--output",
        "json",
    ]);
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    let diagnostic = text(&out.stderr);
    assert!(diagnostic.contains("Be more specific"), "{diagnostic}");
    assert!(!diagnostic.contains(ARGUMENT) && !diagnostic.contains(CAPTURE));
    unexpected.assert_calls(0);
}

#[test]
fn malformed_runner_list_preserves_request_id_without_exposing_the_body() {
    let f = Fixture::new();
    let malformed = f.server.mock(|when, then| {
        when.method(GET).path(format!("{APPS}/execution-runners"));
        then.status(200)
            .header("x-request-id", "malformed-runners")
            .json_body(json!({"message": format!("{ARGUMENT} {CAPTURE}")}));
    });
    let post = f.submit("plugin.list", &["plugin", "list"], "PENDING", false);
    let out = f.named(&[
        "hosting",
        "plugin",
        "list",
        "--app-id",
        APP,
        "--dry-run",
        "--output",
        "json",
        "--debug",
        "transport",
    ]);
    assert_eq!(out.status.code(), Some(1));
    let trace = text(&out.stderr);
    assert_metadata(trace, "200", "malformed-runners");
    assert!(
        trace.contains("Unexpected response") && !trace.contains("COMMAND_UNAVAILABLE"),
        "{trace}"
    );
    assert!(out.stdout.is_empty());
    malformed.assert();
    post.assert_calls(0);
}

#[test]
fn invalid_execution_method_withholds_body_and_params_from_verbose_errors() {
    let f = Fixture::new();
    let unexpected = f.server.mock(|_, then| {
        then.status(500);
    });
    let body = json!({"runner": "WP_CLI", "command": ["plugin", "update", ARGUMENT]}).to_string();
    let app_param = format!("appId={CAPTURE}");
    for verbose in ["all", "all,args", "all, effective_args"] {
        let out = f.named(&[
            "api",
            "call",
            "createExecution",
            "--method",
            "POST ",
            "--body",
            &body,
            "--param",
            &app_param,
            "--output",
            "json",
            "--verbose",
            verbose,
        ]);
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
        let diagnostic = text(&out.stderr);
        assert!(diagnostic.contains("invalid HTTP method"), "{diagnostic}");
        for marker in [ARGUMENT, CAPTURE] {
            assert!(
                !diagnostic.contains(marker),
                "{verbose:?} exposed {marker} for an invalid method"
            );
        }
    }
    unexpected.assert_calls(0);
}

#[test]
fn literal_execution_paths_are_normalized_before_verbose_metadata_is_selected() {
    let f = Fixture::new();
    let route = format!("{APPS}/executions");
    let mut refused = f.server.mock(|when, then| {
        when.method(POST).path(&route).body_includes(ARGUMENT);
        then.status(422)
            .header("x-request-id", "normalized-request")
            .json_body(json!({"details": [{"issue": "VALIDATION_ERROR"}]}));
    });
    let body = json!({"runner": "WP_CLI", "command": ["plugin", "update", ARGUMENT]}).to_string();
    let param = format!("note={CAPTURE}");
    for endpoint in [
        format!("{route}#note"),
        format!("{APPS}/ignored/../executions"),
        format!("{APPS}/ignored/%2e%2e/executions#note"),
    ] {
        let out = f.named(&[
            "api",
            "call",
            &endpoint,
            "--method",
            "POST",
            "--body",
            &body,
            "--param",
            &param,
            "--output",
            "json",
            "--verbose",
            "all",
            "--debug",
            "transport",
        ]);
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
        assert_metadata(text(&out.stderr), "422", "normalized-request");
    }
    refused.assert_calls(3);
    refused.delete();

    let accepted = f.server.mock(|when, then| {
        when.method(POST).path(&route).body_includes(ARGUMENT);
        then.status(202)
            .header("x-request-id", "normalized-acceptance")
            .json_body(execution("plugin.update", "PENDING", false));
    });
    let out = f.named(&[
        "api",
        "call",
        &format!("{route}#note"),
        "--method",
        "POST",
        "--body",
        &body,
        "--param",
        &param,
        "--output",
        "json",
        "--verbose",
        "all",
        "--debug",
        "transport",
    ]);
    assert_eq!(result(&out, 0)["data"]["data"]["executionId"], ID);
    assert_metadata(text(&out.stderr), "202", "normalized-acceptance");
    for marker in [ARGUMENT, CAPTURE] {
        assert!(
            !text(&out.stdout).contains(marker),
            "result exposed {marker}"
        );
    }
    accepted.assert();
}

#[test]
fn generated_hosting_secret_list_withholds_the_response_body_from_transport_debug() {
    let f = Fixture::new();
    f.scopes(&["hosting.secret:read"]);
    let app = "NODEJS-local-test";
    let secret_list = format!("/v1/hosting/apps/{app}/secrets");
    let list = f.server.mock(|when, then| {
        when.method(GET).path(&secret_list);
        then.status(200)
            .header("x-request-id", "secret-list-request")
            .json_body(json!({"items": [{"name": CAPTURE, "systemManaged": false}]}));
    });
    let out = f.named(&[
        "hosting",
        "secret",
        "list",
        "--app-id",
        app,
        "--output",
        "json",
        "--debug",
        "transport",
    ]);
    assert_eq!(result(&out, 0)["data"][0]["name"], CAPTURE);
    assert_metadata(text(&out.stderr), "200", "secret-list-request");
    list.assert();
}

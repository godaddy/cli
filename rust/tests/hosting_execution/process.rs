use super::*;

#[test]
fn all_seven_commands_resolve_the_same_body_regardless_of_display_and_wait_flags() {
    for (group, leaf, slug) in [
        ("plugin", "list", None),
        ("plugin", "update", Some(ARGUMENT)),
        ("plugin", "activate", Some(ARGUMENT)),
        ("plugin", "deactivate", Some(ARGUMENT)),
        ("theme", "list", None),
        ("core", "version", None),
        ("cache", "flush", None),
    ] {
        let f = Fixture::new();
        let action = format!("{group}.{leaf}");
        let runner = f.runners(&action);
        let words: Vec<_> = [group, leaf].into_iter().chain(slug).collect();
        let submit = f.submit(&action, &words, "COMPLETED", false);
        let mut args = vec!["hosting", group, leaf, "--app-id", APP];
        if let Some(slug) = slug {
            args.extend(["--plugin", slug]);
        }
        let mut preview = args.clone();
        preview.extend(["--dry-run", "--wait-timeout", "1", "--output", "json"]);
        let out = f.named(&preview);
        assert_eq!(result(&out, 0)["data"]["command"], json!(words));
        args.extend(["--no-wait", "--wait-timeout", "9", "--output", "human"]);
        let output = f.named(&args);
        assert!(output.status.success(), "{}", text(&output.stderr));
        assert!(text(&output.stdout).contains(ID));
        assert!(text(&output.stdout).contains(&format!(
            "hosting {group} {leaf} --app-id {APP} --resume {ID}"
        )));
        runner.assert_calls(2);
        submit.assert();
    }
}

#[test]
fn human_preserves_both_pipes_and_toon_preserves_the_failed_verdict() {
    let f = Fixture::new();
    f.scopes(&[READ]);
    let polled = f.server.mock(|when, then| {
        when.method(GET).path(format!("{APPS}/executions/{ID}"));
        then.status(200)
            .json_body(execution("plugin.update", "FAILED", true));
    });
    let stdout = f.output("STDOUT", "\u{1b}[2Joutput\n");
    let stderr = f.output("STDERR", "wp-cli error\n");
    let call = |format| {
        f.named(&[
            "hosting", "plugin", "update", "--app-id", APP, "--resume", ID, "--output", format,
        ])
    };
    let human = call("human");
    assert_eq!(human.status.code(), Some(10), "{}", text(&human.stderr));
    assert_eq!(human.stdout, b"\x1b[2Joutput\n");
    assert!(
        text(&human.stderr).contains("wp-cli error\n") && text(&human.stderr).contains("FAILED")
    );
    let toon = call("toon");
    assert_eq!(toon.status.code(), Some(10), "{}", text(&toon.stderr));
    let payload = text(&toon.stdout);
    assert_eq!(
        payload.lines().filter(|line| *line == "data:").count(),
        1,
        "{payload}"
    );
    assert!(payload.contains("FAILED") && payload.contains("wp-cli error"));
    assert!(!text(&toon.stderr).contains("wp-cli error"));
    for mock in [polled, stdout, stderr] {
        mock.assert_calls(2);
    }
}

#[test]
fn timeout_emits_one_result_on_submit_and_resume_but_polling_error_uses_stderr() {
    let f = Fixture::new();
    let runner = f.runners("plugin.list");
    let submit = f.submit("plugin.list", &["plugin", "list"], "PENDING", false);
    let mut poll = f.server.mock(|when, then| {
        when.method(GET).path(format!("{APPS}/executions/{ID}"));
        then.status(200)
            .json_body(execution("plugin.list", "UNRECOGNIZED", false));
    });
    let args = [
        "hosting",
        "plugin",
        "list",
        "--app-id",
        APP,
        "--wait-timeout",
        "1",
        "--output",
        "json",
        "--fields",
        "executionId,status",
    ];
    for resume in [false, true] {
        let mut args = args.to_vec();
        if resume {
            args.extend(["--resume", ID]);
        }
        let out = f.named(&args);
        let document = result(&out, 13);
        assert_eq!(document["data"]["executionId"], ID);
        assert_eq!(document["data"]["status"], "UNRECOGNIZED");
        assert!(text(&out.stdout).contains("--resume"));
    }
    assert!(poll.calls() >= 2);
    poll.delete();
    let mut broken = f.server.mock(|when, then| {
        when.method(GET).path(format!("{APPS}/executions/{ID}"));
        then.status(500)
            .header("x-request-id", "polling-req")
            .body(CAPTURE);
    });
    let out = f.named(&args);
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    let error = text(&out.stderr);
    for value in ["polling-req", ID, "--resume"] {
        assert!(error.contains(value), "{error}");
    }
    assert!(!error.contains(CAPTURE));
    broken.assert();
    broken.delete();
    let terminal = f.server.mock(|when, then| {
        when.method(GET).path(format!("{APPS}/executions/{ID}"));
        then.status(200)
            .json_body(execution("plugin.list", "COMPLETED", false));
    });
    let output = f.named(&[args.as_slice(), &["--resume", ID]].concat());
    assert_eq!(
        result(&output, 0)["data"],
        json!({"executionId": ID, "status": "COMPLETED"})
    );
    terminal.assert();
    runner.assert_calls(2);
    submit.assert_calls(2);
}

#[test]
fn resume_timeout_before_the_first_detail_is_a_read_error() {
    let f = Fixture::new();
    f.scopes(&[READ]);
    let detail = f.server.mock(|when, then| {
        when.method(GET).path(format!("{APPS}/executions/{ID}"));
        then.status(200)
            .delay(Duration::from_secs(3))
            .json_body(execution("theme.list", "COMPLETED", false));
    });
    let out = f.named(&[
        "hosting",
        "plugin",
        "list",
        "--app-id",
        APP,
        "--resume",
        ID,
        "--wait-timeout",
        "1",
        "--output",
        "json",
    ]);
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    let diagnostic = text(&out.stderr);
    for value in ["Timed out before confirming", "--resume", ID] {
        assert!(diagnostic.contains(value), "{diagnostic}");
    }
    detail.assert();
}

#[test]
fn resume_validates_runner_and_action_before_requesting_output() {
    for (runner, action) in [("OTHER", "plugin.list"), ("WP_CLI", "theme.list")] {
        let f = Fixture::new();
        f.scopes(&[READ]);
        let detail = f.server.mock(|when, then| {
            when.method(GET).path(format!("{APPS}/executions/{ID}"));
            let mut run = execution(action, "COMPLETED", true);
            run["runner"] = json!(runner);
            then.status(200).json_body(run);
        });
        let output = f.output("STDOUT", CAPTURE);
        let out = f.named(&[
            "hosting", "plugin", "list", "--app-id", APP, "--resume", ID, "--output", "json",
        ]);
        assert_eq!(out.status.code(), Some(1));
        assert!(
            text(&out.stderr).contains("VALIDATION_ERROR"),
            "{}",
            text(&out.stderr)
        );
        detail.assert();
        output.assert_calls(0);
    }
}

#[test]
fn failed_streams_keep_the_verdict_and_the_other_stream() {
    for (status, exit, stream_status, issue) in [
        ("COMPLETED", 0, 503, "UPSTREAM_UNAVAILABLE"),
        ("FAILED", 10, 503, "UPSTREAM_UNAVAILABLE"),
        ("COMPLETED", 0, 404, "OUTPUT_NOT_AVAILABLE"),
        ("FAILED", 10, 404, "OUTPUT_EXPIRED"),
    ] {
        let f = Fixture::new();
        f.scopes(&[READ]);
        let detail = f.server.mock(|when, then| {
            when.method(GET).path(format!("{APPS}/executions/{ID}"));
            let mut run = execution("plugin.list", status, true);
            run["truncated"] = json!(true);
            then.status(200).json_body(run);
        });
        let output = f.output("STDOUT", "success stream");
        let missing = f.server.mock(|when, then| {
            when.method(GET)
                .path(format!("{APPS}/executions/{ID}/output"))
                .query_param("stream", "STDERR");
            then.status(stream_status)
                .header("x-request-id", "stream-failed")
                .json_body(json!({"message": CAPTURE, "details": [{"issue": issue}]}));
        });
        let out = f.named(&[
            "hosting", "plugin", "list", "--app-id", APP, "--resume", ID, "--output", "json",
        ]);
        let document = result(&out, exit);
        assert_eq!(document["data"]["execution"]["status"], status);
        assert_eq!(document["data"]["executionId"], ID);
        assert_eq!(document["data"]["status"], status);
        assert_eq!(document["data"]["stdout"], "success stream");
        assert!(document["data"]["stderr"].is_null());
        let rendered = text(&out.stdout);
        for value in [
            "STDERR",
            "stream-failed",
            "Captured output is incomplete",
            issue,
        ] {
            assert!(rendered.contains(value), "{rendered}");
        }
        assert_eq!(document.get("next_actions").is_some(), stream_status == 503);
        for mock in [detail, output, missing] {
            mock.assert();
        }
    }
}

#[test]
fn no_wait_returns_a_run_that_a_read_only_credential_can_resume() {
    let f = Fixture::new();
    fs::write(
        f.config.path().join("gddy/config.toml"),
        "[environment]\nactive = \"mock\"\n",
    )
    .expect("select the mock environment");
    let runner = f.runners("plugin.list");
    let submit = f.submit("plugin.list", &["plugin", "list"], "PENDING", false);
    let detail = f.server.mock(|when, then| {
        when.method(GET).path(format!("{APPS}/executions/{ID}"));
        then.status(200)
            .json_body(execution("plugin.list", "COMPLETED", false));
    });
    let captured = f.output("STDOUT", CAPTURE);
    let out = f.named(&[
        "hosting",
        "plugin",
        "list",
        "--app-id",
        APP,
        "--no-wait",
        "--output",
        "json",
    ]);
    let acceptance = result(&out, 0);
    assert_eq!(acceptance["data"]["executionId"], ID);
    assert_eq!(acceptance["data"]["status"], "PENDING");
    assert!(text(&out.stdout).contains("--resume"));
    detail.assert_calls(0);
    f.scopes(&[READ]);
    let action = &acceptance["next_actions"][0];
    assert_eq!(action["params"]["env"]["value"], "mock");
    assert_eq!(
        action["command"],
        "gddy hosting plugin list --app-id <app-id> --resume <resume> --env=<env>"
    );
    assert_eq!(
        action["description"],
        "Continue this WordPress run and get its output"
    );
    let mut command = action["command"]
        .as_str()
        .expect("resume command")
        .to_owned();
    for (name, param) in action["params"].as_object().expect("action parameters") {
        command = command.replace(
            &format!("<{name}>"),
            param["value"].as_str().expect("parameter value"),
        );
    }
    let out = f
        .process()
        .args(command.split_ascii_whitespace().skip(1))
        .args(["--output", "json"])
        .output()
        .expect("run printed command in the selected environment");
    let resumed = result(&out, 0);
    assert_eq!(resumed["data"]["execution"]["executionId"], ID);
    assert!(resumed["data"]["stdout"].is_null());
    assert!(text(&out.stdout).contains("Captured output is unavailable"));
    captured.assert_calls(0);
    for mock in [runner, submit, detail] {
        mock.assert();
    }
}

#[test]
fn printed_resume_command_uses_the_original_environment_after_a_one_off_selection() {
    let f = Fixture::new();
    fs::write(
        f.config.path().join("gddy/config.toml"),
        "[environment]\nactive = \"prod\"\n",
    )
    .expect("select a different environment in config");
    let runner = f.runners("plugin.list");
    let submit = f.submit("plugin.list", &["plugin", "list"], "PENDING", false);
    let detail = f.server.mock(|when, then| {
        when.method(GET).path(format!("{APPS}/executions/{ID}"));
        then.status(200)
            .json_body(execution("plugin.list", "COMPLETED", false));
    });
    let output = f.named(&[
        "hosting",
        "plugin",
        "list",
        "--app-id",
        APP,
        "--no-wait",
        "--output",
        "json",
    ]);
    let document = result(&output, 0);
    let action = &document["next_actions"][0];
    assert_eq!(action["params"]["env"]["value"], "mock");
    let command = text(&output.stderr)
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("gddy hosting plugin list"))
        .expect("copyable resume command");
    assert!(command.contains("--env=mock"), "{command}");
    detail.assert_calls(0);
    f.scopes(&[READ]);
    let resumed = f
        .process()
        .args(command.split_ascii_whitespace().skip(1))
        .args(["--output", "json"])
        .output()
        .expect("run the printed command with prod still selected");
    assert_eq!(result(&resumed, 0)["data"]["executionId"], ID);
    runner.assert();
    submit.assert();
    detail.assert();
}

#[test]
fn shell_unsafe_environment_names_are_left_as_required_resume_parameters() {
    let f = Fixture::new();
    let env = "pilot;other";
    let config = f.config.path().join("gddy/environments.toml");
    let environments = fs::read_to_string(&config).expect("read environment fixtures");
    let environments = environments
        .replace("[mock]", &format!("[\"{env}\"]"))
        .replace(
            "[mock.feature_overrides]",
            &format!("[\"{env}\".feature_overrides]"),
        );
    fs::write(config, environments).expect("configure the custom environment");
    let credentials = f.config.path().join("gddy/credentials");
    fs::rename(
        credentials.join("godaddy-mock.json"),
        credentials.join(format!("godaddy-{env}.json")),
    )
    .expect("move the OAuth credential to the custom environment");
    let runner = f.runners("plugin.list");
    let submit = f.submit("plugin.list", &["plugin", "list"], "PENDING", false);
    let output = f
        .process()
        .args([
            "--env",
            env,
            "hosting",
            "plugin",
            "list",
            "--app-id",
            APP,
            "--no-wait",
            "--output",
            "json",
        ])
        .output()
        .expect("use the custom environment");
    let document = result(&output, 0);
    let action = &document["next_actions"][0];
    assert!(action["params"]["env"]["value"].is_null());
    assert_eq!(action["params"]["env"]["required"], true);
    assert!(!text(&output.stderr).contains(env));
    runner.assert();
    submit.assert();
}

#[test]
fn a_site_outside_the_pilot_gets_account_setup_guidance() {
    let f = Fixture::new();
    f.scopes(&[READ]);
    let disabled = f.server.mock(|when, then| {
        when.method(GET).path(format!("{APPS}/execution-runners"));
        then.status(403)
            .header("x-request-id", "account-disabled-req")
            .json_body(json!({
                "message": CAPTURE, "details": [{"issue": "EXECUTIONS_NOT_ENABLED"}],
            }));
    });
    let post = f.submit("plugin.list", &["plugin", "list"], "PENDING", false);
    let output = f.named(&[
        "hosting", "plugin", "list", "--app-id", APP, "--output", "json",
    ]);
    assert_eq!(output.status.code(), Some(1));
    let diagnostic = text(&output.stderr);
    for expected in [
        "COMMAND_UNAVAILABLE",
        "pilot coordinator",
        "gddy guide hosting-wordpress",
        "account-disabled-req",
        "403",
        "EXECUTIONS_NOT_ENABLED",
    ] {
        assert!(diagnostic.contains(expected), "{diagnostic}");
    }
    assert!(!diagnostic.contains(CAPTURE));
    disabled.assert();
    post.assert_calls(0);
}

#[test]
fn account_disabled_during_polling_keeps_the_accepted_id_and_resume_action() {
    let f = Fixture::new();
    let runner = f.runners("plugin.list");
    let submit = f.submit("plugin.list", &["plugin", "list"], "PENDING", false);
    let poll = f.server.mock(|when, then| {
        when.method(GET).path(format!("{APPS}/executions/{ID}"));
        then.status(403)
            .header("x-request-id", "poll-disabled-req")
            .json_body(json!({
                "message": CAPTURE, "details": [{"issue": "EXECUTIONS_NOT_ENABLED"}],
            }));
    });
    let output = f.named(&[
        "hosting", "plugin", "list", "--app-id", APP, "--output", "json",
    ]);
    assert_eq!(output.status.code(), Some(1));
    let diagnostic = text(&output.stderr);
    let start = diagnostic
        .find("\n{")
        .expect("JSON error after acceptance notice")
        + 1;
    let error: Value = serde_json::from_str(&diagnostic[start..]).expect("valid JSON error");
    assert_eq!(error["error"]["code"], "COMMAND_UNAVAILABLE");
    assert_eq!(error["next_actions"][0]["params"]["resume"]["value"], ID);
    assert_eq!(error["next_actions"][0]["params"]["env"]["value"], "mock");
    for expected in [
        "pilot coordinator",
        "poll-disabled-req",
        "EXECUTIONS_NOT_ENABLED",
        ID,
    ] {
        assert!(diagnostic.contains(expected), "{diagnostic}");
    }
    assert!(!diagnostic.contains(CAPTURE));
    for mock in [runner, submit, poll] {
        mock.assert();
    }
}

#[test]
fn terminal_policy_and_platform_failures_have_distinct_exits() {
    for (issue, exit) in [
        ("POLICY_REJECTED", 11),
        ("TIMEOUT", 12),
        ("UNRECOGNIZED", 12),
    ] {
        let f = Fixture::new();
        f.scopes(&[READ]);
        let detail = f.server.mock(|when, then| {
            when.method(GET).path(format!("{APPS}/executions/{ID}"));
            let mut run = execution("plugin.list", "FAILED", false);
            run["error"]["details"][0]["issue"] = json!(issue);
            then.status(200).json_body(run);
        });
        let out = f.named(&[
            "hosting", "plugin", "list", "--app-id", APP, "--resume", ID, "--output", "json",
        ]);
        assert_eq!(result(&out, exit)["data"]["execution"]["status"], "FAILED");
        detail.assert();
    }
}

#[test]
fn a_rendering_error_does_not_look_like_success_and_human_projection_uses_the_run() {
    let f = Fixture::new();
    f.scopes(&[READ]);
    let detail = f.server.mock(|when, then| {
        when.method(GET).path(format!("{APPS}/executions/{ID}"));
        then.status(200)
            .json_body(execution("plugin.list", "COMPLETED", true));
    });
    let stdout = f.output("STDOUT", CAPTURE);
    let stderr = f.output("STDERR", "hidden-by-projection");
    let named = ["hosting", "plugin", "list", "--app-id", APP, "--resume", ID];
    let invalid = f.named(
        &[
            named.as_slice(),
            &["--output", "json", "--fields", "unknown"],
        ]
        .concat(),
    );
    assert!(!invalid.status.success());
    assert!(invalid.stdout.is_empty());
    assert!(
        text(&invalid.stderr).contains("unknown"),
        "{}",
        text(&invalid.stderr)
    );

    let projected =
        f.named(&[named.as_slice(), &["--output", "human", "--expr", "stdout"]].concat());
    assert!(projected.status.success(), "{}", text(&projected.stderr));
    assert!(
        text(&projected.stdout).contains(CAPTURE),
        "{}",
        text(&projected.stdout)
    );
    assert!(!text(&projected.stderr).contains("hidden-by-projection"));
    for mock in [detail, stdout, stderr] {
        mock.assert_calls(2);
    }
}

#[cfg(unix)]
#[test]
fn named_execution_projections_protect_terminal_output_in_every_format() {
    use std::{fs::File, io::Read};

    let f = Fixture::new();
    f.scopes(&[READ]);
    let title = "run details\u{1b}\u{9b}\u{202e}";
    let bare_title = "bare\u{202e}text";
    let detail = f.server.mock(|when, then| {
        when.method(GET).path(format!("{APPS}/executions/{ID}"));
        let mut run = execution("plugin.list", "COMPLETED", true);
        run["links"] = json!([{"title": title}, {"title": bare_title}]);
        then.status(200).json_body(run);
    });
    let stdout = f.output("STDOUT", "\u{1b}X");
    let stderr = f.output("STDERR", "");
    let args = |format, expr| {
        [
            "hosting", "plugin", "list", "--app-id", APP, "--resume", ID, "--expr", expr,
            "--output", format,
        ]
    };
    let read_terminal = |args: &[&str]| {
        let pty = nix::pty::openpty(None, None).expect("open terminal for subprocess");
        let reader = std::thread::spawn(move || {
            let mut bytes = Vec::new();
            // Linux may return EIO instead of EOF after the last slave closes.
            if let Err(error) = File::from(pty.master).read_to_end(&mut bytes) {
                assert_eq!(error.raw_os_error(), Some(nix::errno::Errno::EIO as i32));
            }
            bytes
        });
        let mut out = f
            .cli(args)
            .stdout(Stdio::from(pty.slave))
            .output()
            .expect("run gddy with a terminal");
        out.stdout = reader.join().expect("read terminal");
        assert!(out.status.success(), "{}", text(&out.stderr));
        out
    };
    let projected_title = "execution.links[0].title";
    let toon_data = |output: &Output| {
        text(&output.stdout)
            .lines()
            .find_map(|line| line.strip_prefix("data: "))
            .expect("TOON data line")
            .to_owned()
    };
    for format in ["human", "json", "toon"] {
        let out = read_terminal(&args(format, projected_title));
        let terminal = text(&out.stdout);
        assert!(
            terminal.contains("run details"),
            "missing projected link title"
        );
        assert!(
            !terminal.contains(['\u{1b}', '\u{9b}', '\u{202e}']),
            "control character in {format} output"
        );
        if format == "json" {
            assert_eq!(result(&out, 0)["data"], title);
        } else if format == "toon" {
            assert_eq!(
                serde_json::from_str::<String>(&toon_data(&out)).expect("quoted TOON string"),
                title
            );
        }
    }
    assert_eq!(
        result(&f.named(&args("json", projected_title)), 0)["data"],
        title
    );

    let bare_args = args("toon", "execution.links[1].title");
    let piped_bare = f.named(&bare_args);
    assert!(piped_bare.status.success());
    assert_eq!(toon_data(&piped_bare), bare_title);
    let quoted = toon_data(&read_terminal(&bare_args));
    assert!(!quoted.contains('\u{202e}'));
    assert_eq!(
        serde_json::from_str::<String>(&quoted).expect("quoted TOON string"),
        bare_title
    );

    let length_args = args("toon", "length(stdout)");
    let piped_length = f.named(&length_args);
    assert!(piped_length.status.success());
    assert_eq!(toon_data(&piped_length), "2");
    assert_eq!(
        toon_data(&read_terminal(&length_args)),
        toon_data(&piped_length)
    );
    for mock in [detail, stdout, stderr] {
        mock.assert_calls(8);
    }
}

#[test]
fn a_missing_resume_id_cannot_consume_a_flag() {
    let f = Fixture::new();
    let unexpected = f.server.mock(|_, then| {
        then.status(500);
    });
    for flag in ["--no-wait", "--dry-run"] {
        let out = f.named(&[
            "hosting", "plugin", "update", "--app-id", APP, "--resume", flag, "--output", "json",
        ]);
        assert!(!out.status.success());
        let diagnostics = [text(&out.stdout), text(&out.stderr)].concat();
        assert!(
            diagnostics.contains("--resume") && diagnostics.contains("RUN_ID"),
            "{diagnostics}"
        );
    }
    unexpected.assert_calls(0);
    assert!(!f.journal().exists());
}

#[test]
fn resume_supports_a_hyphen_prefixed_id_using_equals() {
    let f = Fixture::new();
    f.scopes(&[READ]);
    let id = "-fixture-run";
    let detail = f.server.mock(|when, then| {
        when.method(GET).path(format!("{APPS}/executions/{id}"));
        let mut run = execution("plugin.list", "COMPLETED", false);
        run["executionId"] = json!(id);
        then.status(200).json_body(run);
    });
    let out = f.named(&[
        "hosting",
        "plugin",
        "list",
        "--app-id",
        APP,
        "--resume=-fixture-run",
        "--output",
        "json",
    ]);
    assert_eq!(result(&out, 0)["data"]["execution"]["executionId"], id);
    assert!(text(&out.stderr).contains("--resume=-fixture-run"));
    detail.assert();
}

use std::{process::Child, time::Instant};

use chrono::{DateTime, TimeDelta, Utc};

use super::*;

const LIST: &[&str] = &[
    "hosting", "plugin", "list", "--app-id", APP, "--output", "json",
];

struct Running(Option<Child>);

impl Running {
    fn spawn(mut command: Command) -> Self {
        Self(Some(command.spawn().expect("start gddy")))
    }

    fn child(&mut self) -> &mut Child {
        self.0.as_mut().expect("running subprocess")
    }

    fn output(mut self) -> Output {
        self.0
            .take()
            .expect("running subprocess")
            .wait_with_output()
            .expect("reap gddy")
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn until(mut condition: impl FnMut() -> bool) {
    let timeout = Instant::now() + Duration::from_secs(8);
    while !condition() {
        assert!(
            Instant::now() < timeout,
            "timed out waiting for mock subprocess"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn record(f: &Fixture) -> Value {
    let saved = fs::read_to_string(f.journal()).expect("read saved recovery data");
    let journal: Value = serde_json::from_str(&saved).expect("valid recovery journal");
    journal["records"]
        .as_object()
        .expect("record map")
        .values()
        .next()
        .cloned()
        .unwrap_or(Value::Null)
}

fn expire_pending(f: &Fixture) -> DateTime<Utc> {
    let mut journal: Value = serde_json::from_slice(&fs::read(f.journal()).expect("journal"))
        .expect("valid journal JSON");
    let pending = journal["records"]
        .as_object_mut()
        .expect("records map")
        .values_mut()
        .next()
        .expect("pending submission");
    let attempted = Utc::now() - TimeDelta::hours(24);
    pending["first_attempt"] = json!(attempted);
    fs::write(f.journal(), journal.to_string()).expect("expire the retry window");
    attempted
}

#[test]
fn restart_recovers_after_acceptance_response_is_lost() {
    let f = Fixture::new();
    let runners = f.runners("plugin.list");
    let journal = f.journal();
    let mut accepted = f.server.mock(|when, then| {
        when.method(POST)
            .path(format!("{APPS}/executions"))
            .header_exists("idempotency-key")
            .json_body(
                json!({"runner":"WP_CLI","action":"plugin.list","command":["plugin","list"]}),
            )
            .is_true(move |_| journal.is_file());
        then.status(202)
            .delay(Duration::from_secs(5))
            .json_body(execution("plugin.list", "COMPLETED", false));
    });
    let mut first = Running::spawn(f.cli(LIST));
    until(|| accepted.calls() == 1);
    let saved = record(&f);
    let key = saved["key"].as_str().expect("key persisted before POST");
    assert!(uuid::Uuid::parse_str(key).is_ok());
    assert!(saved["accepted_id"].is_null());
    first
        .child()
        .kill()
        .expect("terminate before receiving 202");
    assert!(!first.output().status.success());
    accepted.assert();
    accepted.delete();
    // The mock replays the already-started workflow only with the saved key.
    let replay = f.server.mock(|when, then| {
        when.method(POST)
            .path(format!("{APPS}/executions"))
            .header("idempotency-key", key)
            .json_body(
                json!({"runner":"WP_CLI","action":"plugin.list","command":["plugin","list"]}),
            );
        then.status(202)
            .json_body(execution("plugin.list", "COMPLETED", true));
    });
    let stdout = f.output("STDOUT", CAPTURE);
    let stderr = f.output("STDERR", "");
    let out = f.named(LIST);
    let result = result(&out, 0);
    assert_eq!(result["data"]["execution"]["executionId"], ID);
    assert_eq!(result["data"]["stdout"], CAPTURE);
    assert_eq!(record(&f)["accepted_id"], ID);
    for mock in [runners, replay, stdout, stderr] {
        mock.assert();
    }
}

#[cfg(unix)]
#[test]
fn ctrl_c_interrupts_a_blocked_acceptance_diagnostic_and_preserves_the_run() {
    use std::{
        io::{ErrorKind, Write},
        os::{fd::OwnedFd, unix::net::UnixStream},
    };

    let f = Fixture::new();
    let runners = f.runners("plugin.list");
    let submit = f.submit("plugin.list", &["plugin", "list"], "PENDING", false);
    let (reader, mut writer) = UnixStream::pair().expect("stderr socket");
    writer.set_nonblocking(true).expect("nonblocking writer");
    // Fill stderr and leave it undrained. The first acceptance diagnostic
    // blocks in write(), after the acceptance ID has been saved.
    while writer.write(&[b'x'; 8192]).is_ok() {}
    let error = std::iter::from_fn(|| Some(writer.write(b"x")))
        .find_map(Result::err)
        .expect("stderr socket is full");
    assert_eq!(error.kind(), ErrorKind::WouldBlock);
    writer
        .set_nonblocking(false)
        .expect("blocking stderr writer");
    let fd: OwnedFd = writer.into();
    let mut cmd = f.cli(LIST);
    cmd.stderr(Stdio::from(fd));
    let mut first = Running::spawn(cmd);
    until(|| f.journal().is_file() && record(&f)["accepted_id"] == ID);
    assert!(record(&f)["reported_at"].is_null());
    let signal = Command::new("/bin/kill")
        .args(["-s", "INT", &first.child().id().to_string()])
        .status()
        .expect("signal gddy");
    assert!(signal.success());
    until(|| {
        first
            .child()
            .try_wait()
            .expect("check process status")
            .is_some()
    });
    assert_eq!(first.output().status.code(), Some(130));
    assert!(record(&f)["reported_at"].is_null());
    drop(reader);

    f.scopes(&[READ]);
    let detail = f.server.mock(|when, then| {
        when.method(GET).path(format!("{APPS}/executions/{ID}"));
        then.status(200)
            .json_body(execution("plugin.list", "COMPLETED", true));
    });
    let stdout = f.output("STDOUT", CAPTURE);
    let stderr = f.output("STDERR", "");
    let out = f.named(LIST);
    assert_eq!(result(&out, 0)["data"]["stdout"], CAPTURE);
    for mock in [runners, submit, detail, stdout, stderr] {
        mock.assert();
    }
}

#[cfg(unix)]
#[test]
fn ctrl_c_interrupts_blocked_final_output() {
    use std::{
        io::{BufRead, BufReader, Read},
        os::{fd::OwnedFd, unix::net::UnixStream},
    };

    for (format, stream) in [("human", "STDOUT"), ("human", "STDERR"), ("json", "STDOUT")] {
        let f = Fixture::new();
        f.scopes(&[READ]);
        let detail = f.server.mock(|when, then| {
            when.method(GET).path(format!("{APPS}/executions/{ID}"));
            then.status(200)
                .json_body(execution("plugin.list", "COMPLETED", true));
        });
        let content = format!("{CAPTURE}\n{}", "x".repeat(1024 * 1024));
        let stdout = f.output("STDOUT", if stream == "STDOUT" { &content } else { "" });
        let stderr = f.output("STDERR", if stream == "STDERR" { &content } else { "" });
        let (mut reader, writer) = UnixStream::pair().expect("output socket");
        reader
            .set_read_timeout(Some(Duration::from_secs(8)))
            .expect("output read deadline");
        let fd: OwnedFd = writer.into();
        let mut cmd = f.cli(&[
            "hosting", "plugin", "list", "--app-id", APP, "--resume", ID, "--output", format,
        ]);
        if stream == "STDOUT" {
            cmd.stdout(Stdio::from(fd));
        } else {
            cmd.stderr(Stdio::from(fd));
        }
        let mut process = Running::spawn(cmd);
        // Read the start of the final output, then leave the large remainder
        // undrained so the writer cannot finish.
        if format == "json" {
            let mut first = [0];
            reader
                .read_exact(&mut first)
                .expect("read start of structured output");
            assert_eq!(first, *b"{");
        } else {
            assert!(
                BufReader::new(&reader)
                    .lines()
                    .take(10)
                    .any(|line| { line.expect("read start of captured output") == CAPTURE })
            );
        }
        assert!(
            process
                .child()
                .try_wait()
                .expect("check process status")
                .is_none()
        );
        let signal = Command::new("/bin/kill")
            .args(["-s", "INT", &process.child().id().to_string()])
            .status()
            .expect("signal gddy");
        assert!(signal.success());
        until(|| {
            process
                .child()
                .try_wait()
                .expect("check process status")
                .is_some()
        });
        assert_eq!(
            process.output().status.code(),
            Some(130),
            "{format} {stream}"
        );
        drop(reader);
        for mock in [detail, stdout, stderr] {
            mock.assert();
        }
    }
}

#[test]
fn concurrent_refusal_returns_the_id_already_saved_by_a_replay() {
    let f = Fixture::new();
    let runners = f.runners("plugin.list");
    let mut refusal = f.server.mock(|when, then| {
        when.method(POST).path(format!("{APPS}/executions"));
        then.status(409)
            .delay(Duration::from_secs(4))
            .json_body(json!({"details": [{"issue": "EXECUTION_CONCURRENCY_LIMIT"}]}));
    });
    let args = [LIST, &["--no-wait"]].concat();
    let first = Running::spawn(f.cli(&args));
    until(|| refusal.calls() == 1);
    refusal.delete();
    let saved = record(&f);
    let key = saved["key"].as_str().expect("first invocation saved a key");
    let replay = f.server.mock(|when, then| {
        when.method(POST)
            .path(format!("{APPS}/executions"))
            .header("idempotency-key", key);
        then.status(202)
            .json_body(execution("plugin.list", "PENDING", false));
    });
    assert_eq!(result(&f.named(&args), 0)["data"]["executionId"], ID);
    assert_eq!(result(&first.output(), 0)["data"]["executionId"], ID);
    runners.assert();
    replay.assert();
}

#[cfg(unix)]
#[test]
fn ctrl_c_during_polling_leaves_the_accepted_id_and_resume_command() {
    let f = Fixture::new();
    let runners = f.runners("plugin.list");
    let submit = f.submit("plugin.list", &["plugin", "list"], "PENDING", false);
    let poll = f.server.mock(|when, then| {
        when.method(GET).path(format!("{APPS}/executions/{ID}"));
        then.status(200)
            .delay(Duration::from_secs(5))
            .json_body(execution("plugin.list", "PENDING", false));
    });
    let mut process = Running::spawn(f.cli(LIST));
    until(|| poll.calls() == 1);
    assert_eq!(record(&f)["accepted_id"], ID);
    let kill = Command::new("/bin/kill")
        .args(["-s", "INT", &process.child().id().to_string()])
        .status()
        .expect("signal gddy");
    assert!(kill.success());
    let out = process.output();
    assert_eq!(out.status.code(), Some(130), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains(&format!("--app-id {APP} --resume {ID}")));
    assert!(out.stdout.is_empty());
    for mock in [runners, submit, poll] {
        mock.assert();
    }
}

#[test]
fn ambiguous_failure_lease_and_policy_refusal_reuse_and_preserve_the_key() {
    let f = Fixture::new();
    let runner = f.runners("plugin.list");
    let mut fail = f.server.mock(|when, then| {
        when.method(POST).path(format!("{APPS}/executions"));
        then.status(500).header("retry-after", "1").body(CAPTURE);
    });
    let process = Running::spawn(f.cli(LIST));
    until(|| fail.calls() == 1);
    let saved = record(&f);
    let key = saved["key"].as_str().expect("pending key");
    let mut lease = f.server.mock(|when, then| {
        when.method(POST)
            .path(format!("{APPS}/executions"))
            .header("idempotency-key", key);
        then.status(409)
            .header("retry-after", "1")
            .json_body(json!({"details": [{"issue": "IDEMPOTENCY_IN_PROGRESS"}]}));
    });
    fail.delete();
    until(|| lease.calls() == 1);
    let policy = f.server.mock(|when, then| {
        when.method(POST)
            .path(format!("{APPS}/executions"))
            .header("idempotency-key", key);
        then.status(403)
            .header("x-request-id", "pending-policy")
            .json_body(json!({"details": [{"issue": "POLICY_REJECTED"}]}));
    });
    lease.delete();
    let out = process.output();
    assert_eq!(out.status.code(), Some(11), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("An earlier attempt might have run"));
    assert_eq!(record(&f)["key"], key);
    assert!(record(&f)["accepted_id"].is_null());
    runner.assert();
    policy.assert();
}

#[test]
fn concurrency_refusal_is_not_retried_and_expired_pending_or_corrupt_data_blocks_post() {
    let f = Fixture::new();
    let runner = f.runners("plugin.list");
    let mut refused = f.server.mock(|when, then| {
        when.method(POST).path(format!("{APPS}/executions"));
        then.status(409)
            .header("x-request-id", "concurrency")
            .json_body(json!({"details": [{"issue": "EXECUTION_CONCURRENCY_LIMIT"}]}));
    });
    let out = f.named(LIST);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("EXECUTION_CONCURRENCY_LIMIT"));
    refused.assert();
    assert!(record(&f).is_null());
    refused.delete();

    let mismatch = f.server.mock(|when, then| {
        when.method(POST).path(format!("{APPS}/executions"));
        then.status(422)
            .json_body(json!({"details": [{"issue": "IDEMPOTENCY_KEY_MISMATCH"}]}));
    });
    let out = f.named(LIST);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("IDEMPOTENCY_KEY_MISMATCH"));
    expire_pending(&f);
    let out = f.named(LIST);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("retry window has closed"));
    mismatch.assert();
    fs::write(f.journal(), "{").expect("corrupt storage");
    let out = f.named(LIST);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("recovery data is invalid"));
    mismatch.assert();
    runner.assert_calls(2);
}

#[test]
fn resolving_expired_recovery_requires_the_original_inputs_and_a_matching_terminal_run() {
    let f = Fixture::new();
    let runner = f.runners("plugin.update");
    let mut uncertain = f.server.mock(|when, then| {
        when.method(POST).path(format!("{APPS}/executions"));
        then.status(422)
            .json_body(json!({"details": [{"issue": "IDEMPOTENCY_KEY_MISMATCH"}]}));
    });
    let original = [
        "hosting", "plugin", "update", "--app-id", APP, "--plugin", ARGUMENT, "--output", "json",
    ];
    let resolve = |slug| {
        [
            "hosting",
            "plugin",
            "update",
            "--app-id",
            APP,
            "--plugin",
            slug,
            "--resolve-recovery",
            ID,
            "--output",
            "json",
        ]
    };
    assert_eq!(f.named(&original).status.code(), Some(1));
    let detail_path = format!("{APPS}/executions/{ID}");
    let mut detail = f.server.mock(|when, then| {
        when.method(GET).path(&detail_path);
        then.status(200)
            .json_body(execution("plugin.update", "COMPLETED", false));
    });
    assert_eq!(f.named(&resolve(ARGUMENT)).status.code(), Some(1));
    detail.assert_calls(0);
    detail.delete();

    let original_key = record(&f)["key"].clone();
    let attempted = expire_pending(&f);

    f.scopes(&[READ]);
    for (action, status, created_at, error) in [
        ("plugin.deactivate", "COMPLETED", None, "does not match"),
        ("plugin.update", "IN_PROGRESS", None, "still in progress"),
        (
            "plugin.update",
            "COMPLETED",
            None,
            "no usable creation time",
        ),
        (
            "plugin.update",
            "COMPLETED",
            Some("not-a-timestamp".to_owned()),
            "no usable creation time",
        ),
        (
            "plugin.update",
            "COMPLETED",
            Some((attempted - TimeDelta::hours(1)).to_rfc3339()),
            "predates the saved submission",
        ),
    ] {
        let mut detail = f.server.mock(|when, then| {
            when.method(GET).path(&detail_path);
            let mut run = execution(action, status, false);
            if let Some(created_at) = &created_at {
                run["createdAt"] = json!(created_at);
            }
            then.status(200).json_body(run);
        });
        let output = f.named(&resolve(ARGUMENT));
        assert_eq!(output.status.code(), Some(1));
        assert!(
            text(&output.stderr).contains(error),
            "{}",
            text(&output.stderr)
        );
        detail.assert();
        detail.delete();
        assert!(record(&f)["accepted_id"].is_null());
    }

    let detail = f.server.mock(|when, then| {
        when.method(GET)
            .path(&detail_path)
            .header("authorization", format!("Bearer {TOKEN}"));
        let mut run = execution("plugin.update", "COMPLETED", true);
        run["createdAt"] = json!(attempted - TimeDelta::seconds(30));
        then.status(200).json_body(run);
    });
    let stdout = f.output("STDOUT", CAPTURE);
    let stderr = f.output("STDERR", "");
    assert_eq!(f.named(&resolve("other-slug")).status.code(), Some(1));
    detail.assert_calls(0);
    let resumed = f.named(&[
        "hosting", "plugin", "update", "--app-id", APP, "--resume", ID, "--output", "json",
    ]);
    assert_eq!(result(&resumed, 0)["data"]["executionId"], ID);
    assert!(record(&f)["accepted_id"].is_null());
    let blocked = f.named(&original);
    assert_eq!(blocked.status.code(), Some(1));
    assert!(text(&blocked.stderr).contains("--resolve-recovery"));
    assert_eq!(
        result(&f.named(&resolve(ARGUMENT)), 0)["data"],
        json!({"executionId": ID, "status": "COMPLETED", "recoveryResolved": true})
    );
    assert_eq!(record(&f)["accepted_id"], ID);
    detail.assert_calls(2);
    stdout.assert();
    stderr.assert();
    uncertain.assert();
    uncertain.delete();

    f.scopes(&[READ, EXECUTE]);
    let fresh_id = "new-run";
    let fresh = f.server.mock(|when, then| {
        when.method(POST)
            .path(format!("{APPS}/executions"))
            .header_exists("idempotency-key")
            .json_body(json!({"runner": "WP_CLI", "action": "plugin.update", "command": ["plugin", "update", ARGUMENT]}));
        let mut run = execution("plugin.update", "PENDING", false);
        run["executionId"] = json!(fresh_id);
        then.status(202).json_body(run);
    });
    let output = f.named(&[original.as_slice(), &["--no-wait"]].concat());
    assert_eq!(result(&output, 0)["data"]["executionId"], fresh_id);
    assert_ne!(record(&f)["key"], original_key);
    fresh.assert();
    runner.assert_calls(2);
}

#[test]
fn confirming_no_run_resolves_an_expired_request_without_calling_the_execution_api() {
    let f = Fixture::new();
    let runner = f.runners("plugin.list");
    let mut unavailable = f.server.mock(|when, then| {
        when.method(POST).path(format!("{APPS}/executions"));
        then.status(503).header("retry-after", "300");
    });
    let lost = f.named(LIST);
    assert_eq!(lost.status.code(), Some(1));
    assert!(text(&lost.stderr).contains("An earlier attempt might have run"));
    let old_key = record(&f)["key"].clone();
    f.scopes(&[READ]);
    let mut confirmation = LIST.to_vec();
    confirmation.push("--confirm-no-run");
    assert_eq!(f.named(&confirmation).status.code(), Some(1));
    expire_pending(&f);
    assert_eq!(f.named(LIST).status.code(), Some(1));

    let mut unexpected = f.server.mock(|_, then| {
        then.status(500);
    });
    let wrong = f.named(&[
        "hosting",
        "theme",
        "list",
        "--app-id",
        APP,
        "--confirm-no-run",
        "--output",
        "json",
    ]);
    assert_eq!(wrong.status.code(), Some(1));
    assert!(record(&f)["reported_at"].is_null());
    let cleared = f.named(&confirmation);
    assert_eq!(
        result(&cleared, 0)["data"],
        json!({"recoveryResolved": true})
    );
    let recorded = record(&f);
    assert_eq!(recorded["key"], old_key);
    assert!(recorded["accepted_id"].is_null());
    assert_eq!(recorded["confirmed_no_run"], true);
    assert!(recorded["reported_at"].is_string());
    unexpected.assert_calls(0);
    unexpected.delete();
    runner.assert();
    unavailable.assert();
    unavailable.delete();

    f.scopes(&[READ, EXECUTE]);
    let fresh = f.submit("plugin.list", &["plugin", "list"], "PENDING", false);
    let mut submit_args = LIST.to_vec();
    submit_args.push("--no-wait");
    assert_eq!(result(&f.named(&submit_args), 0)["data"]["executionId"], ID);
    assert_ne!(record(&f)["key"], old_key);
    fresh.assert();
    runner.assert_calls(2);
}

#[test]
fn waiting_honors_202_retry_after_and_bodyless_rate_limit_reset() {
    let f = Fixture::new();
    let submit_time = Instant::now();
    let runner = f.runners("plugin.list");
    let submit = f.server.mock(|when, then| {
        when.method(POST).path(format!("{APPS}/executions"));
        then.status(202)
            .header("retry-after", "1")
            .json_body(execution("plugin.list", "PENDING", false));
    });
    let mut limited = f.server.mock(|when, then| {
        when.method(GET).path(format!("{APPS}/executions/{ID}"));
        then.status(429).header("ratelimit-reset", "1");
    });
    let process = Running::spawn(f.cli(LIST));
    until(|| limited.calls() == 1);
    assert!(submit_time.elapsed() >= Duration::from_millis(950));
    let reset = Instant::now();
    let poll = f.server.mock(|when, then| {
        when.method(GET).path(format!("{APPS}/executions/{ID}"));
        then.status(200)
            .json_body(execution("plugin.list", "COMPLETED", false));
    });
    limited.delete();
    let out = process.output();
    assert!(reset.elapsed() >= Duration::from_millis(900));
    assert_eq!(result(&out, 0)["data"]["execution"]["status"], "COMPLETED");
    for mock in [runner, submit, poll] {
        mock.assert();
    }
}

#[test]
fn a_new_submit_prunes_old_reported_runs_and_empty_reservations() {
    let f = Fixture::new();
    let runner = f.runners("plugin.list");
    let submit = f.submit("plugin.list", &["plugin", "list"], "PENDING", false);
    let mut args = LIST.to_vec();
    args.push("--no-wait");
    assert_eq!(result(&f.named(&args), 0)["data"]["executionId"], ID);

    let read = || {
        serde_json::from_slice::<Value>(&fs::read(f.journal()).expect("read journal"))
            .expect("valid journal")
    };
    let mut journal = read();
    let original = record(&f);
    let old = Utc::now() - TimeDelta::days(2);
    let current = journal["records"]
        .as_object_mut()
        .expect("active records")
        .values_mut()
        .next()
        .expect("reported run");
    current["first_attempt"] = json!(old);
    current["reported_at"] = json!(old);
    let next_record = |attempts, accepted, reported| {
        let mut entry = original.clone();
        entry["key"] = json!(uuid::Uuid::new_v4());
        entry["first_attempt"] = json!(old);
        entry["attempts"] = json!(attempts);
        entry["accepted_id"] = json!(accepted);
        entry["reported_at"] = json!(reported);
        entry
    };
    for (name, attempts, accepted, reported) in [
        ("old-report", 1, Some(ID), Some(old)),
        ("old-empty-reservation", 0, None, None),
        ("pending-acceptance", 1, None, None),
        ("unreported-acceptance", 1, Some(ID), None),
        ("recent-report", 1, Some(ID), Some(Utc::now())),
    ] {
        journal["records"][name] = next_record(attempts, accepted, reported);
    }
    let archived = next_record(1, Some(ID), Some(old));
    let archived_key = archived["key"].as_str().expect("archive key").to_owned();
    journal["reported"] = json!({archived_key: {"request": "replaced", "record": archived}});
    fs::write(f.journal(), journal.to_string()).expect("seed recovery journal");

    assert_eq!(result(&f.named(&args), 0)["data"]["executionId"], ID);
    let mut journal = read();
    let records = journal["records"].as_object().expect("retained records");
    assert_eq!(records.len(), 4);
    for name in [
        "pending-acceptance",
        "unreported-acceptance",
        "recent-report",
    ] {
        assert!(records.contains_key(name), "missing {name}");
    }
    assert!(journal["reported"].as_object().expect("archive").is_empty());
    assert_eq!(journal["pruned_reported_through"], json!(old));

    // An invocation that predates a pruned report must fail even if the
    // record is gone. Simulate that ordering without waiting for the clock.
    journal["pruned_reported_through"] = json!(Utc::now() + TimeDelta::hours(1));
    fs::write(f.journal(), journal.to_string()).expect("simulate a newer retired run");
    let retry = f.named(&args);
    assert_eq!(retry.status.code(), Some(1));
    assert!(text(&retry.stderr).contains("An earlier WordPress run may already have finished."));
    runner.assert_calls(3);
    submit.assert_calls(2);
}

#[test]
fn an_inflight_retry_returns_the_original_id_after_the_journal_rotates() {
    let f = Fixture::new();
    let runners = f.runners("plugin.list");
    let route = format!("{APPS}/executions");
    let mut ambiguous = f.server.mock(|when, then| {
        when.method(POST).path(&route);
        then.status(500).header("retry-after", "4");
    });
    let first = Running::spawn(f.cli(LIST));
    until(|| ambiguous.calls() == 1);
    let saved = record(&f);
    let old_key = saved["key"].as_str().expect("original key");
    ambiguous.delete();

    let replay = f.server.mock(|when, then| {
        when.method(POST)
            .path(&route)
            .header("idempotency-key", old_key);
        then.status(202)
            .json_body(execution("plugin.list", "COMPLETED", false));
    });
    let mut detached = LIST.to_vec();
    detached.push("--no-wait");
    assert_eq!(result(&f.named(&detached), 0)["data"]["executionId"], ID);
    replay.assert();

    let mut refused = f.server.mock(|when, then| {
        when.method(POST)
            .path(&route)
            .header_not("idempotency-key", old_key);
        then.status(409)
            .json_body(json!({"details": [{"issue": "EXECUTION_CONCURRENCY_LIMIT"}]}));
    });
    let third = f.named(LIST);
    assert_eq!(third.status.code(), Some(1));
    refused.assert();
    assert!(
        record(&f).is_null(),
        "the newest invocation was definitively refused"
    );
    refused.delete();

    let duplicate = f.server.mock(|when, then| {
        when.method(POST)
            .path(&route)
            .header_not("idempotency-key", old_key);
        let mut run = execution("plugin.list", "COMPLETED", false);
        run["executionId"] = json!("unexpected-run");
        then.status(202).json_body(run);
    });
    let detail = f.server.mock(|when, then| {
        when.method(GET).path(format!("{route}/{ID}"));
        then.status(200)
            .json_body(execution("plugin.list", "COMPLETED", false));
    });
    assert_eq!(
        result(&first.output(), 0)["data"]["execution"]["executionId"],
        ID
    );
    duplicate.assert_calls(0);
    replay.assert();
    detail.assert();
    runners.assert_calls(2);
}

#[cfg(unix)]
#[test]
fn ctrl_c_interrupts_recovery_lock_contention_before_a_submit() {
    let f = Fixture::new();
    let runners = f.server.mock(|when, then| {
        when.method(GET).path(format!("{APPS}/execution-runners"));
        then.status(200).delay(Duration::from_millis(400)).json_body(json!({
            "items": [{"runner":"WP_CLI","acceptsCommand":true,"actions":[{"key":"plugin.list"}]}]
        }));
    });
    let submit = f.submit("plugin.list", &["plugin", "list"], "PENDING", false);
    let mut process = Running::spawn(f.cli(LIST));
    until(|| runners.calls() == 1);

    // Discovery happens after the initial read of the journal. Hold the
    // lock across its response so the writer must wait before the POST.
    let lock_path = f.journal().with_file_name("lock");
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(lock_path)
        .expect("recovery lock");
    lock.lock().expect("hold recovery lock");
    std::thread::sleep(Duration::from_millis(550));
    let signal = Command::new("/bin/kill")
        .args(["-s", "INT", &process.child().id().to_string()])
        .status()
        .expect("signal gddy");
    assert!(signal.success());
    until(|| process.child().try_wait().expect("check exit").is_some());
    let out = process.output();
    assert_eq!(out.status.code(), Some(130), "{}", text(&out.stderr));
    drop(lock);
    submit.assert_calls(0);
    assert!(!f.journal().exists());
}

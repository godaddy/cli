use super::*;

fn env() -> GddyEnvConfig {
    GddyEnvConfig {
        name: "mock".to_owned(),
        api_url: "https://example.test".to_owned(),
        ..Default::default()
    }
}

fn request(env: &GddyEnvConfig) -> Request<'_> {
    Request {
        env,
        app: "MHWP-a1b2c3d4e5",
        body: b"secret-plugin-slug",
        account: Account::Pat("private-token"),
    }
}

fn store(now: DateTime<Utc>) -> (tempfile::TempDir, Store) {
    let temp = tempfile::tempdir().expect("temp dir");
    let store = Store {
        dir: temp.path().join("recovery"),
        started_at: now,
    };
    (temp, store)
}

#[tokio::test]
async fn cutoff_blocks_at_and_after_the_delivery_margin_and_survives_restart() {
    let now = Utc::now();
    let (_temp, store) = store(now);
    let env = env();
    let request = request(&env);
    let first = store
        .claim(&request, now, None)
        .await
        .expect("save first key");
    let deadline = now + WINDOW - DELIVERY_MARGIN;
    let restarted = Store {
        dir: store.dir.clone(),
        started_at: deadline,
    };
    let record = restarted
        .claim(
            &request,
            deadline - TimeDelta::milliseconds(1),
            Some(first.key),
        )
        .await
        .expect("still safe");
    assert_eq!(record.key, first.key);
    for time in [
        deadline,
        deadline + TimeDelta::minutes(1),
        now + TimeDelta::hours(48),
    ] {
        assert!(restarted.lookup(&request, time).await.is_err());
        assert!(restarted.claim(&request, time, None).await.is_err());
    }
    assert_eq!(
        load(&store.dir.join("recovery.json"))
            .expect("saved data")
            .records
            .values()
            .next()
            .expect("retained marker")
            .key,
        first.key
    );
}

#[tokio::test]
async fn explicitly_resolving_one_expired_record_preserves_it_for_overlapping_invocations() {
    let started = Utc::now();
    let (_temp, older) = store(started);
    let env = env();
    let request = request(&env);
    let other_request = Request {
        body: b"other-plugin",
        account: request.account.clone(),
        ..request
    };
    let old = older
        .claim(&request, started, None)
        .await
        .expect("first key");
    let other = older
        .claim(&other_request, started, None)
        .await
        .expect("other key");
    let cutoff = started + WINDOW - DELIVERY_MARGIN;
    let resolver = Store {
        dir: older.dir.clone(),
        started_at: cutoff,
    };
    let other_account = Request {
        account: Account::Pat("different-token"),
        ..request
    };
    assert!(resolver.expired_key(&other_account, cutoff).await.is_err());
    assert!(
        resolver
            .expired_key(&request, cutoff - TimeDelta::seconds(1))
            .await
            .is_err()
    );
    let key = resolver
        .expired_key(&request, cutoff)
        .await
        .expect("expired key");
    assert_eq!(key, old.key);
    let run = |key, created_at| Resolution::Run {
        key,
        id: "verified-run",
        created_at,
    };
    assert!(
        resolver
            .resolve_expired(&request, run(other.key, started), || cutoff)
            .await
            .is_err()
    );
    let too_old = started - CREATION_CLOCK_SKEW - TimeDelta::milliseconds(1);
    assert!(
        resolver
            .resolve_expired(&request, run(key, too_old), || cutoff)
            .await
            .is_err()
    );
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .open(older.dir.join("lock"))
        .expect("open the journal lock");
    lock.try_lock().expect("hold the journal lock");
    let sampled = std::cell::Cell::new(false);
    let mut resolving = std::pin::pin!(resolver.resolve_expired(
        &request,
        run(key, started - CREATION_CLOCK_SKEW),
        || {
            sampled.set(true);
            cutoff
        }
    ));
    std::future::poll_fn(|cx| {
        assert!(resolving.as_mut().poll(cx).is_pending());
        std::task::Poll::Ready(())
    })
    .await;
    assert!(
        !sampled.get(),
        "resolution clock sampled while waiting for the journal lock"
    );
    lock.unlock()
        .expect("allow the resolution transaction to run");
    resolving.await.expect("resolve one record");
    assert!(sampled.get());

    let later_time = cutoff + TimeDelta::seconds(1);
    let later = Store {
        dir: older.dir.clone(),
        started_at: later_time,
    };
    assert_eq!(
        later
            .expired_key(&other_request, later_time)
            .await
            .expect("independent expired record"),
        other.key
    );
    assert!(later.lookup(&other_request, later_time).await.is_err());
    assert!(
        later
            .lookup(&request, later_time)
            .await
            .expect("read resolved record")
            .is_none()
    );
    assert_ne!(
        later
            .claim(&request, later_time, None)
            .await
            .expect("start a new run")
            .key,
        old.key
    );
    for expected in [None, Some(old.key)] {
        let record = older
            .claim(&request, later_time, expected)
            .await
            .expect("use the old run from the archive");
        assert_eq!(record.key, old.key);
        assert_eq!(record.accepted_id.as_deref(), Some("verified-run"));
    }
}

#[tokio::test]
async fn confirming_no_run_blocks_older_invocations_and_preserves_a_late_acceptance() {
    let started = Utc::now() - TimeDelta::hours(25);
    let (_temp, older) = store(started);
    let env = env();
    let request = request(&env);
    let old = older
        .claim(&request, started, None)
        .await
        .expect("first key");
    let cutoff = started + WINDOW - DELIVERY_MARGIN;
    let confirming = Store {
        dir: older.dir.clone(),
        started_at: cutoff,
    };
    let other_account = Request {
        account: Account::Pat("different-account"),
        ..request
    };
    assert!(
        confirming
            .resolve_expired(&other_account, Resolution::NoRun, || cutoff)
            .await
            .is_err()
    );
    assert!(
        confirming
            .resolve_expired(&request, Resolution::NoRun, || cutoff
                - TimeDelta::seconds(1))
            .await
            .is_err()
    );
    confirming
        .resolve_expired(&request, Resolution::NoRun, || cutoff)
        .await
        .expect("confirmed no run was created");

    assert!(confirming.lookup(&request, cutoff).await.is_err());
    let earlier_clock = started + TimeDelta::seconds(1);
    assert!(
        older
            .claim(&request, earlier_clock, Some(old.key))
            .await
            .is_err()
    );
    assert!(
        older
            .submit_failure(&request, old.key, true, false)
            .await
            .is_err()
    );
    assert!(older.lookup(&request, cutoff).await.is_err());

    let later_time = cutoff + TimeDelta::seconds(1);
    let later = Store {
        dir: older.dir.clone(),
        started_at: later_time,
    };
    let fresh = later
        .claim(&request, later_time, None)
        .await
        .expect("separate new submission");
    assert_ne!(fresh.key, old.key);
    let next_cutoff = later_time + WINDOW - DELIVERY_MARGIN;
    assert!(
        confirming
            .resolve_expired(&request, Resolution::NoRun, || next_cutoff)
            .await
            .is_err()
    );
    assert_eq!(
        later
            .expired_key(&request, next_cutoff)
            .await
            .expect("a newer expired submission still needs verification"),
        fresh.key
    );
    for expected in [None, Some(old.key)] {
        assert!(older.claim(&request, later_time, expected).await.is_err());
    }
    older
        .accepted(&request, old.key, "delayed-id")
        .await
        .expect("preserve a late 202 for the archived key");
    let accepted = older
        .claim(&request, later_time, Some(old.key))
        .await
        .expect("recover late acceptance");
    assert_eq!(accepted.accepted_id.as_deref(), Some("delayed-id"));
    let mut journal = load(&older.dir.join("recovery.json")).expect("read saved late acceptance");
    journal.prune(next_cutoff + TimeDelta::hours(24));
    assert!(
        journal.reported.contains_key(&old.key),
        "unreported run survives pruning"
    );

    let restart_time = Utc::now();
    let restarted = Store {
        dir: older.dir.clone(),
        started_at: restart_time,
    };
    let unreported = restarted
        .lookup(&request, restart_time)
        .await
        .expect("restart can read the journal")
        .expect("late acceptance needs reporting");
    assert_eq!(unreported.key, old.key);
    assert_eq!(unreported.accepted_id.as_deref(), Some("delayed-id"));
    let recovered = restarted
        .claim(&request, restart_time, None)
        .await
        .expect("unkeyed retry recovers old acceptance");
    assert_eq!(recovered.key, old.key);
    restarted
        .reported(&request, old.key)
        .await
        .expect("report the archived run ID");
    let after_notice = Utc::now() + TimeDelta::seconds(1);
    let following = Store {
        dir: older.dir.clone(),
        started_at: after_notice,
    };
    assert_eq!(
        following
            .lookup(&request, after_notice)
            .await
            .expect("read new record")
            .expect("current record")
            .key,
        fresh.key
    );
}

#[tokio::test]
async fn fingerprints_bind_app_environment_body_and_the_authenticated_account() {
    let now = Utc::now();
    let (_temp, store) = store(now);
    let env = env();
    let request = request(&env);
    let first = store.claim(&request, now, None).await.expect("first claim");

    let changed = Request {
        account: Account::Pat("new-token"),
        ..request
    };
    assert!(store.claim(&changed, now, None).await.is_err());
    let env_b = GddyEnvConfig {
        name: "other".to_owned(),
        ..env.clone()
    };
    for variant in [
        Request {
            env: &env_b,
            account: request.account.clone(),
            ..request
        },
        Request {
            app: "MHWP-b2c3d4e5f6",
            account: request.account.clone(),
            ..request
        },
        Request {
            body: b"other-plugin",
            account: request.account.clone(),
            ..request
        },
    ] {
        assert_ne!(
            store
                .claim(&variant, now, None)
                .await
                .expect("independent claim")
                .key,
            first.key
        );
    }
    let stored = fs::read_to_string(store.dir.join("recovery.json")).expect("read recovery");
    for marker in [
        "secret-plugin-slug",
        "private-token",
        "a1b2c3d4e5",
        "other-plugin",
    ] {
        assert!(!stored.contains(marker));
    }
}

#[tokio::test]
async fn concurrent_claims_share_a_key_and_refusal_cannot_clear_an_uncertain_attempt() {
    let now = Utc::now();
    let (_temp, store) = store(now);
    let env = env();
    let request = request(&env);
    let barrier = std::sync::Barrier::new(2);
    let (first, second) = std::thread::scope(|scope| {
        let claim = || {
            barrier.wait();
            tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .expect("runtime")
                .block_on(store.claim(&request, now, None))
                .expect("claim")
        };
        let a = scope.spawn(claim);
        let b = scope.spawn(claim);
        (
            a.join().expect("first claim"),
            b.join().expect("second claim"),
        )
    });
    assert_eq!(first.key, second.key);
    let failure = store
        .submit_failure(&request, first.key, true, false)
        .await
        .expect("refusal");
    assert!(matches!(failure, SubmitFailure::Unconfirmed));
    assert!(store.lookup(&request, now).await.expect("read").is_some());
    store
        .accepted(&request, first.key, "run-id")
        .await
        .expect("persist acceptance");
    let restart = Store {
        dir: store.dir.clone(),
        started_at: now + TimeDelta::seconds(1),
    };
    assert_eq!(
        restart
            .claim(&request, now, None)
            .await
            .expect("known record")
            .accepted_id
            .as_deref(),
        Some("run-id")
    );
    store.reported(&request, first.key).await.expect("report");
    assert_eq!(
        store
            .claim(&request, now, None)
            .await
            .expect("concurrent invocation")
            .key,
        first.key
    );
    assert_ne!(
        restart
            .claim(&request, restart.started_at, None)
            .await
            .expect("new invocation")
            .key,
        first.key
    );
    let late_failure = store
        .submit_failure(&request, first.key, false, false)
        .await
        .expect("find the reported run for this key");
    assert!(matches!(late_failure, SubmitFailure::Accepted(id) if id == "run-id"));
}

#[tokio::test]
async fn an_unpinned_invocation_recovers_an_archived_acceptance_after_a_later_refusal() {
    let now = Utc::now();
    let (_temp, paused) = store(now - TimeDelta::seconds(1));
    let env = env();
    let request = request(&env);
    assert!(
        paused
            .lookup(&request, now)
            .await
            .expect("lookup")
            .is_none()
    );

    let other = Store {
        dir: paused.dir.clone(),
        started_at: now,
    };
    let first = other
        .claim(&request, now, None)
        .await
        .expect("another invocation claims");
    other
        .accepted(&request, first.key, "original-run")
        .await
        .expect("persist acceptance");
    other
        .reported(&request, first.key)
        .await
        .expect("report acceptance");
    let after_report = Utc::now() + TimeDelta::seconds(1);
    let newer = Store {
        dir: paused.dir.clone(),
        started_at: after_report,
    };
    let replacement = newer
        .claim(&request, after_report, None)
        .await
        .expect("start a newer run");
    assert_ne!(replacement.key, first.key);
    let outcome = newer
        .submit_failure(&request, replacement.key, true, false)
        .await
        .expect("refuse newer run");
    assert!(matches!(outcome, SubmitFailure::Refused));
    let journal = load(&paused.dir.join("recovery.json")).expect("read journal");
    assert!(journal.records.is_empty());
    assert!(journal.reported.contains_key(&first.key));

    let changed = Request {
        account: Account::Pat("different-token"),
        ..request
    };
    assert!(paused.lookup(&changed, after_report).await.is_err());
    for recovered in [
        paused
            .lookup(&request, after_report)
            .await
            .expect("look up the archive")
            .expect("archived run"),
        paused
            .claim(&request, after_report, None)
            .await
            .expect("recover before assigning a key"),
    ] {
        assert_eq!(recovered.key, first.key);
        assert_eq!(recovered.accepted_id.as_deref(), Some("original-run"));
    }
    assert!(
        newer
            .lookup(&request, after_report)
            .await
            .expect("later lookup")
            .is_none()
    );
    assert!(
        load(&paused.dir.join("recovery.json"))
            .expect("read journal")
            .records
            .is_empty()
    );
}

#[tokio::test]
async fn a_pinned_key_cannot_allocate_a_new_record_after_a_refusal() {
    let now = Utc::now();
    let (_temp, store) = store(now);
    let env = env();
    let request = request(&env);
    let claim = store.claim(&request, now, None).await.expect("first key");
    store
        .submit_failure(&request, claim.key, true, false)
        .await
        .expect("definite refusal");
    assert!(store.claim(&request, now, Some(claim.key)).await.is_err());
    assert!(store.lookup(&request, now).await.expect("lookup").is_none());
}

#[tokio::test]
async fn expired_reservations_with_only_definite_refusals_can_be_reclaimed() {
    let now = Utc::now();
    let (_temp, store) = store(now);
    let env = env();
    let request = request(&env);
    let key = store
        .claim(&request, now, None)
        .await
        .expect("first claim")
        .key;
    store
        .claim(&request, now, Some(key))
        .await
        .expect("concurrent claim");
    let first = store
        .submit_failure(&request, key, true, false)
        .await
        .expect("first refusal");
    assert!(matches!(first, SubmitFailure::Unconfirmed));
    let last = store
        .submit_failure(&request, key, true, true)
        .await
        .expect("last refusal");
    assert!(matches!(last, SubmitFailure::Refused));
    let later = now + WINDOW;
    let changed = Request {
        account: Account::Pat("second-pat"),
        ..request
    };
    assert!(
        store
            .lookup(&changed, later)
            .await
            .expect("past reservation cutoff")
            .is_none()
    );
    assert_ne!(
        store
            .claim(&changed, later, None)
            .await
            .expect("fresh reservation")
            .key,
        key
    );
}

#[tokio::test]
async fn migrates_legacy_fingerprints_and_recovers_after_an_equivalent_url_change() {
    let now = Utc::now();
    let (_temp, store) = store(now);
    let mut env = env();
    env.api_url = "HTTPS://EXAMPLE.TEST:443/proxy".to_owned();
    let request = request(&env);
    let key = store
        .claim(&request, now, None)
        .await
        .expect("first claim")
        .key;
    let path = store.dir.join("recovery.json");
    let mut journal = load(&path).expect("read journal");
    let (_, mut record) = journal.records.drain().next().expect("saved record");
    record.canonical_endpoint = false;
    journal
        .records
        .insert(request.fingerprint(&journal.secret, &env.api_url), record);
    save(&path, &journal).expect("write legacy record");

    assert_eq!(
        store
            .lookup(&request, now)
            .await
            .expect("normalize old journal")
            .expect("found key")
            .key,
        key
    );
    let canonical = GddyEnvConfig {
        api_url: "https://example.test/proxy".to_owned(),
        ..env.clone()
    };
    let resumed = Request {
        env: &canonical,
        ..request
    };
    assert_eq!(
        store
            .claim(&resumed, now, None)
            .await
            .expect("replay same endpoint")
            .key,
        key
    );
}

#[cfg(unix)]
#[tokio::test]
async fn recovery_saves_work_below_a_search_only_ancestor() {
    use std::os::unix::fs::PermissionsExt as _;

    let temp = tempfile::tempdir().expect("temp dir");
    let ancestor = temp.path().join("search-only");
    let config = ancestor.join("config");
    fs::create_dir_all(&config).expect("create configuration directory");
    fs::set_permissions(&config, fs::Permissions::from_mode(0o700))
        .expect("private configuration directory");
    let now = Utc::now();
    let env = env();
    let request = request(&env);
    let existing = Store {
        dir: config.join("existing"),
        started_at: now,
    };
    let key = existing
        .claim(&request, now, None)
        .await
        .expect("initialize journal")
        .key;
    let new = Store {
        dir: config.join("new/gddy/hosting-execution"),
        started_at: now,
    };

    let original = fs::metadata(&ancestor)
        .expect("ancestor metadata")
        .permissions();
    fs::set_permissions(&ancestor, fs::Permissions::from_mode(0o111))
        .expect("retain search access");
    let update = existing.claim(&request, now, Some(key)).await;
    let initialize = new.claim(&request, now, None).await;
    fs::set_permissions(&ancestor, original).expect("restore permissions for cleanup");

    assert_eq!(update.expect("update the existing journal").key, key);
    let initialized = initialize.expect("initialize below the existing ancestor");
    let journal = load(&new.dir.join("recovery.json")).expect("read new journal");
    assert_eq!(
        journal.records.values().next().expect("saved run").key,
        initialized.key
    );
}

#[tokio::test]
async fn unreadable_or_invalid_storage_fails_closed() {
    let now = Utc::now();
    let (_temp, store) = store(now);
    let env = env();
    let request = request(&env);
    fs::write(&store.dir, "blocking entry").expect("block directory creation");
    assert!(store.claim(&request, now, None).await.is_err());
    fs::remove_file(&store.dir).expect("remove blocker");
    store
        .claim(&request, now, None)
        .await
        .expect("create journal");
    fs::write(store.dir.join("recovery.json"), "{").expect("corrupt journal");
    assert!(store.claim(&request, now, None).await.is_err());
}

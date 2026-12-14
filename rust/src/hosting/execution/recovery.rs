//! Local save-before-send state for an invocation whose acceptance may be lost.

#[cfg(windows)]
mod windows;

use std::{
    collections::HashMap,
    fs::{self, OpenOptions, TryLockError},
    io::{self, Write},
    path::{Path, PathBuf},
    time::Duration,
};

use chrono::{DateTime, TimeDelta, Utc};
use cli_engine::Credential;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use tokio::time::{Instant, sleep};
use uuid::Uuid;

use crate::{environments::GddyEnvConfig, error::GddyError, pat};

const WINDOW: TimeDelta = TimeDelta::hours(24);
const DELIVERY_MARGIN: TimeDelta = TimeDelta::minutes(1);
const VERSION: u8 = 1;
const LOCK_TIMEOUT: Duration = Duration::from_secs(2);
const LOCK_RETRY_DELAY: Duration = Duration::from_millis(25);

#[derive(Serialize, Deserialize)]
struct Journal {
    version: u8,
    secret: [u8; 32],
    records: HashMap<String, Record>,
    #[serde(default)]
    reported: HashMap<Uuid, ReportedRecord>,
    #[serde(default)]
    pruned_reported_through: Option<DateTime<Utc>>,
}

impl Journal {
    fn prune(&mut self, now: DateTime<Utc>) {
        let pruned = &mut self.pruned_reported_through;
        let mut keep_recent = |at| {
            let keep = now - at < WINDOW;
            if !keep {
                *pruned = (*pruned).max(Some(at));
            }
            keep
        };
        // Unreported acceptances and expired, unresolved requests still
        // prevent an accidental new POST.
        self.records.retain(|_, record| match record.reported_at {
            Some(at) => keep_recent(at),
            None => {
                record.attempts > 0
                    || record.accepted_id.is_some()
                    || now - record.first_attempt < WINDOW - DELIVERY_MARGIN
            }
        });
        self.reported
            .retain(|_, entry| entry.record.reported_at.is_some_and(&mut keep_recent));
    }

    fn by_key(&self, request: &str, key: Uuid) -> Option<&Record> {
        self.records
            .get(request)
            .filter(|record| record.key == key)
            .or_else(|| {
                self.reported
                    .get(&key)
                    .filter(|entry| entry.request == request)
                    .map(|entry| &entry.record)
            })
    }

    fn normalize(
        &mut self,
        fingerprint: &str,
        request: &Request<'_>,
        account: &str,
    ) -> Result<bool, GddyError> {
        let legacy = request.fingerprint(&self.secret, &request.env.api_url);
        let legacy_account = request.account.fingerprint(&self.secret, false);
        let mut changed = false;
        if legacy != fingerprint && self.records.contains_key(&legacy) {
            if self.records.contains_key(fingerprint) {
                return Err(storage(
                    "Multiple saved runs match this request. Verify their outcomes before trying again.",
                ));
            }
            if let Some(record) = self.records.remove(&legacy) {
                self.records.insert(fingerprint.to_owned(), record);
                changed = true;
            }
        }
        if let Some(record) = self.records.get_mut(fingerprint) {
            changed |= record.normalize_account(&legacy_account, account);
        }
        for entry in self
            .reported
            .values_mut()
            .filter(|entry| entry.request == legacy || entry.request == fingerprint)
        {
            if entry.request != fingerprint {
                entry.request = fingerprint.to_owned();
                changed = true;
            }
            changed |= entry.record.normalize_account(&legacy_account, account);
        }
        Ok(changed)
    }
}

impl Default for Journal {
    fn default() -> Self {
        let mut secret = [0; 32];
        secret[..16].copy_from_slice(Uuid::new_v4().as_bytes());
        secret[16..].copy_from_slice(Uuid::new_v4().as_bytes());
        Self {
            version: VERSION,
            secret,
            records: HashMap::new(),
            reported: HashMap::new(),
            pruned_reported_through: None,
        }
    }
}

// Keep the prior acceptance available to invocations that already used
// its key when a later invocation replaces the active record.
#[derive(Serialize, Deserialize)]
struct ReportedRecord {
    request: String,
    record: Record,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Record {
    pub(super) key: Uuid,
    account: String,
    first_attempt: DateTime<Utc>,
    // Attempts whose refusal or acceptance has yet to be established.
    attempts: u64,
    pub(super) accepted_id: Option<String>,
    reported_at: Option<DateTime<Utc>>,
    #[serde(default)]
    canonical_endpoint: bool,
}

impl Record {
    pub(super) fn can_send(&self, now: DateTime<Utc>) -> bool {
        let age = now - self.first_attempt;
        age >= TimeDelta::zero() && age < WINDOW - DELIVERY_MARGIN
    }

    fn expired_reservation(&self, now: DateTime<Utc>) -> bool {
        self.attempts == 0 && self.accepted_id.is_none() && !self.can_send(now)
    }

    fn normalize_account(&mut self, legacy: &str, account: &str) -> bool {
        if self.canonical_endpoint || self.account != legacy {
            return false;
        }
        self.account = account.to_owned();
        self.canonical_endpoint = true;
        true
    }
}

pub(super) enum SubmitFailure {
    Accepted(String),
    Unconfirmed,
    Refused,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) enum Account<'a> {
    Oauth {
        issuer: &'a str,
        client: &'a str,
        account_type: &'a str,
        subject: &'a str,
    },
    Pat(&'a str),
}

impl<'a> Account<'a> {
    pub(super) fn resolve(
        credential: &'a Credential,
        env: &'a GddyEnvConfig,
    ) -> Result<Self, GddyError> {
        if credential.provider == pat::PROVIDER && !credential.token.is_empty() {
            return Ok(Self::Pat(&credential.token));
        }
        if credential.sub.is_empty() {
            return Err(account_changed());
        }
        Ok(Self::Oauth {
            issuer: &env.token_url,
            client: &env.client_id,
            account_type: &credential.account_type,
            subject: &credential.sub,
        })
    }

    fn fingerprint(&self, secret: &[u8], normalize: bool) -> String {
        match self {
            Self::Oauth {
                issuer,
                client,
                account_type,
                subject,
            } => {
                let canonical = if normalize {
                    canonical_url(issuer)
                } else {
                    None
                };
                let issuer = canonical.as_deref().unwrap_or(issuer);
                fingerprint(
                    secret,
                    &[
                        b"oauth",
                        issuer.as_bytes(),
                        client.as_bytes(),
                        account_type.as_bytes(),
                        subject.as_bytes(),
                    ],
                )
            }
            Self::Pat(token) => fingerprint(secret, &[b"pat", token.as_bytes()]),
        }
    }
}

pub(super) fn account_changed() -> GddyError {
    GddyError::auth("Could not verify the account for this WordPress command.")
        .with_fix("Use the original credential, or use --resume if you have the run ID.")
}

pub(super) fn expired() -> GddyError {
    GddyError::validation("The earlier run could not be confirmed and its retry window has closed.")
        .with_fix("Check the original run before starting another. If you have its ID, use --resume. Otherwise contact support to verify the earlier run.")
}

pub(super) struct Request<'a> {
    pub(super) env: &'a GddyEnvConfig,
    pub(super) app: &'a str,
    pub(super) body: &'a [u8],
    pub(super) account: Account<'a>,
}

impl Request<'_> {
    fn fingerprint(&self, secret: &[u8], api_url: &str) -> String {
        fingerprint(
            secret,
            &[
                b"request",
                self.env.name.as_bytes(),
                api_url.as_bytes(),
                self.app.as_bytes(),
                self.body,
            ],
        )
    }
}

fn canonical_url(raw: &str) -> Option<String> {
    // The generated client appends its route to the base. An empty root
    // path and `/` identify the same base in a cleaned environment config.
    let url = url::Url::parse(raw).ok()?;
    Some(url.as_str().trim_end_matches('/').to_owned())
}

fn fingerprint(secret: &[u8], fields: &[&[u8]]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).expect("HMAC accepts keys of any length");
    for field in fields {
        mac.update(
            &u64::try_from(field.len())
                .expect("fingerprint field length fits u64")
                .to_le_bytes(),
        );
        mac.update(field);
    }
    format!("{:x}", mac.finalize().into_bytes())
}

pub(super) struct Store {
    dir: PathBuf,
    started_at: DateTime<Utc>,
}

impl Store {
    pub(super) fn open(started_at: DateTime<Utc>) -> Result<Self, GddyError> {
        let config = cli_engine::fs::config_base_dir()
            .ok_or_else(|| storage("No user configuration directory is available."))?;
        let app_dir = config.join("gddy");
        #[cfg(windows)]
        for dir in [&config, &app_dir] {
            // A shared parent could delete or replace its private children.
            private_dir(dir).map_err(storage)?;
        }
        Ok(Self {
            dir: app_dir.join("hosting-execution"),
            started_at,
        })
    }

    async fn transaction<T>(
        &self,
        request: &Request<'_>,
        apply: impl FnOnce(&mut Journal, String, String) -> Result<(T, bool), GddyError>,
    ) -> Result<T, GddyError> {
        private_dir(&self.dir).map_err(storage)?;
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        let lock_path = self.dir.join("lock");
        let lock = options.open(&lock_path).map_err(storage)?;
        #[cfg(windows)]
        windows::check_private(&lock_path, &lock_path.symlink_metadata().map_err(storage)?)
            .map_err(storage)?;
        let deadline = Instant::now() + LOCK_TIMEOUT;
        loop {
            match lock.try_lock() {
                Ok(()) => break,
                Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                    sleep(LOCK_RETRY_DELAY).await;
                }
                Err(TryLockError::WouldBlock) => {
                    return Err(
                        GddyError::config("The WordPress run recovery store is busy.")
                            .with_fix("Wait for the other CLI process to finish, then try again."),
                    );
                }
                Err(TryLockError::Error(error)) => return Err(storage(error)),
            }
        }
        let path = self.dir.join("recovery.json");
        let mut journal = load(&path)?;
        let api_url = canonical_url(&request.env.api_url)
            .ok_or_else(|| GddyError::config("Could not identify the WordPress API endpoint."))?;
        let fingerprint = request.fingerprint(&journal.secret, &api_url);
        let account = request.account.fingerprint(&journal.secret, true);
        // Persist a known legacy record even if this invocation later finds
        // that its replay window has expired.
        if journal.normalize(&fingerprint, request, &account)? {
            save(&path, &journal).map_err(storage)?;
        }
        let (result, changed) = apply(&mut journal, fingerprint, account)?;
        if changed {
            save(&path, &journal).map_err(storage)?;
        }
        Ok(result)
    }

    fn active<'a>(
        &self,
        record: Option<&'a Record>,
        account: &str,
        now: DateTime<Utc>,
    ) -> Result<Option<&'a Record>, GddyError> {
        match record {
            Some(record)
                if !record.expired_reservation(now)
                    && record.reported_at.is_none_or(|at| at > self.started_at) =>
            {
                if record.account != account {
                    return Err(account_changed());
                }
                Ok(Some(record))
            }
            _ => Ok(None),
        }
    }

    pub(super) async fn lookup(
        &self,
        request: &Request<'_>,
        now: DateTime<Utc>,
    ) -> Result<Option<Record>, GddyError> {
        self.transaction(request, |journal, fingerprint, account| {
            let record = self.active(journal.records.get(&fingerprint), &account, now)?;
            if record.is_some_and(|r| r.accepted_id.is_none() && !r.can_send(now)) {
                return Err(expired());
            }
            Ok((record.cloned(), false))
        })
        .await
    }

    /// Record the next attempt before sending it. Once an invocation has a
    /// key, a replacement or missing record must never allocate another one.
    pub(super) async fn claim(
        &self,
        request: &Request<'_>,
        now: DateTime<Utc>,
        expected_key: Option<Uuid>,
    ) -> Result<Record, GddyError> {
        self.transaction(request, |journal, fingerprint, account| {
            let current = journal.records.get(&fingerprint);
            let existing = if let Some(key) = expected_key {
                let Some(record) = journal.by_key(&fingerprint, key) else {
                    return Err(GddyError::validation(
                        "Could not recover this WordPress run from the saved request.",
                    ).with_fix(
                        "Check the earlier result for its run ID and use --resume. Verify the earlier run before starting another.",
                    ));
                };
                if record.account != account {
                    return Err(account_changed());
                }
                Some(record)
            } else {
                self.active(current, &account, now)?
            };
            if existing.is_none() && journal.records.values().any(|record| {
                !record.canonical_endpoint && record.reported_at.is_none()
                    && (record.attempts > 0 || record.accepted_id.is_some())
            }) {
                return Err(GddyError::config("An earlier WordPress run needs its original configuration to recover.")
                    .with_fix("Restore the original environment settings and retry the earlier command with the same credential. If you have the run ID, verify it with --resume."));
            }
            // An invocation that predates a pruned report could otherwise start a duplicate.
            if existing.is_none() && journal.pruned_reported_through.is_some_and(|at| at > self.started_at) {
                return Err(GddyError::validation("An earlier WordPress run may already have finished.")
                    .with_fix("Check the original run before retrying. Use --resume if you have its ID."));
            }
            let mut record = existing.cloned().unwrap_or_else(|| Record {
                key: Uuid::new_v4(),
                account,
                first_attempt: now,
                attempts: 0,
                accepted_id: None,
                reported_at: None,
                canonical_endpoint: true,
            });
            if record.accepted_id.is_some() {
                return Ok((record, false));
            }
            if !record.can_send(now) {
                return Err(expired());
            }
            record.attempts = record.attempts.saturating_add(1);
            journal.prune(now);
            if let Some(previous) = journal.records.insert(fingerprint.clone(), record.clone())
                && previous.reported_at.is_some()
            {
                journal.reported.insert(previous.key, ReportedRecord {
                    request: fingerprint,
                    record: previous,
                });
            }
            Ok((record, true))
        }).await
    }

    pub(super) async fn accepted(
        &self,
        request: &Request<'_>,
        key: Uuid,
        id: &str,
    ) -> Result<(), GddyError> {
        self.transaction(request, |journal, fingerprint, _| {
            let Some(record) = journal
                .records
                .get_mut(&fingerprint)
                .filter(|r| r.key == key)
            else {
                // A later invocation replaced this key after acceptance.
                return match journal
                    .reported
                    .get(&key)
                    .filter(|prior| prior.request == fingerprint)
                {
                    Some(prior) if prior.record.accepted_id.as_deref() == Some(id) => {
                        Ok(((), false))
                    }
                    Some(_) => Err(storage(
                        "The service returned a different run ID for the same request.",
                    )),
                    None => Err(storage("The key for the accepted run is missing.")),
                };
            };
            if let Some(previous) = &record.accepted_id {
                if previous != id {
                    return Err(storage(
                        "The service returned a different run ID for the same request.",
                    ));
                }
                return Ok(((), false));
            }
            record.accepted_id = Some(id.to_owned());
            Ok(((), true))
        })
        .await
    }

    pub(super) async fn reported(&self, request: &Request<'_>, key: Uuid) -> Result<(), GddyError> {
        self.transaction(request, |journal, fingerprint, _| {
            let record = journal
                .records
                .get_mut(&fingerprint)
                .filter(|r| r.key == key);
            if let Some(record) =
                record.filter(|r| r.accepted_id.is_some() && r.reported_at.is_none())
            {
                record.reported_at = Some(Utc::now());
                return Ok(((), true));
            }
            Ok(((), false))
        })
        .await
    }

    pub(super) async fn submit_failure(
        &self,
        request: &Request<'_>,
        key: Uuid,
        refused: bool,
        retrying: bool,
    ) -> Result<SubmitFailure, GddyError> {
        self.transaction(request, |journal, fingerprint, account| {
            if let Some(record) = journal.by_key(&fingerprint, key) {
                if record.account != account {
                    return Err(account_changed());
                }
                if let Some(id) = &record.accepted_id {
                    return Ok((SubmitFailure::Accepted(id.clone()), false));
                }
            }
            if !refused {
                return Ok((SubmitFailure::Unconfirmed, false));
            }
            let Some(record) = journal
                .records
                .get_mut(&fingerprint)
                .filter(|r| r.key == key && r.attempts > 0)
            else {
                return Ok((SubmitFailure::Unconfirmed, false));
            };
            record.attempts -= 1;
            if record.attempts > 0 {
                return Ok((SubmitFailure::Unconfirmed, true));
            }
            if !retrying {
                journal.records.remove(&fingerprint);
            }
            Ok((SubmitFailure::Refused, true))
        })
        .await
    }
}

fn storage(error: impl std::fmt::Display) -> GddyError {
    GddyError::config(format!(
        "Could not safely store WordPress run recovery data. {error}"
    ))
    .with_fix("Check access to your CLI configuration directory and try again.")
}

fn private_dir(dir: &Path) -> io::Result<()> {
    #[cfg(windows)]
    windows::create_private_dir(dir)?;
    #[cfg(not(windows))]
    {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt as _;
            builder.mode(0o700);
        }
        builder.create(dir)?;
    }
    let metadata = dir.symlink_metadata()?;
    if !metadata.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Recovery directory is not private.",
        ));
    }
    check_private(dir, &metadata)
}

fn check_private(path: &Path, metadata: &fs::Metadata) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = path;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Recovery data is not private.",
            ));
        }
        Ok(())
    }
    #[cfg(windows)]
    {
        windows::check_private(path, metadata)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (path, metadata);
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Private recovery storage is unavailable.",
        ))
    }
}

fn load(path: &Path) -> Result<Journal, GddyError> {
    match path.symlink_metadata() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Journal::default()),
        Err(error) => return Err(storage(error)),
        Ok(metadata) if !metadata.is_file() => {
            return Err(storage("Recovery data is not a private file."));
        }
        Ok(metadata) => check_private(path, &metadata).map_err(storage)?,
    }
    let bytes = fs::read(path).map_err(storage)?;
    let journal: Journal =
        serde_json::from_slice(&bytes).map_err(|_| storage("The recovery data is invalid."))?;
    let invalid = |record: &Record| {
        record.key.is_nil()
            || record
                .accepted_id
                .as_deref()
                .is_some_and(|id| !super::valid_id(id))
            || (record.reported_at.is_some() && record.accepted_id.is_none())
    };
    if journal.version != VERSION
        || journal.records.values().any(invalid)
        || journal.reported.iter().any(|(key, prior)| {
            *key != prior.record.key || prior.record.reported_at.is_none() || invalid(&prior.record)
        })
    {
        return Err(storage("The recovery data is invalid."));
    }
    Ok(journal)
}

fn save(path: &Path, journal: &Journal) -> io::Result<()> {
    let dir = path.parent().expect("recovery file is inside a directory");
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut tmp, journal)?;
    tmp.flush()?;
    tmp.as_file().sync_all()?;
    #[cfg(unix)]
    {
        tmp.persist(path)?;
        // Any missing component of a configured base can have been created
        // for this first write. Sync all directory entries leading to it.
        for parent in dir.ancestors() {
            fs::File::open(parent)?.sync_all()?;
        }
    }
    #[cfg(windows)]
    {
        let temporary = tmp.into_temp_path();
        windows::replace_durably(&temporary, path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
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
}

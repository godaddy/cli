//! Local save-before-send state for an invocation whose acceptance may be lost.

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
    attempts: u64,
    pub(super) accepted_id: Option<String>,
    reported_at: Option<DateTime<Utc>>,
}

impl Record {
    pub(super) fn can_send(&self, now: DateTime<Utc>) -> bool {
        let age = now - self.first_attempt;
        age >= TimeDelta::zero() && age < WINDOW - DELIVERY_MARGIN
    }

    pub(super) fn prior_attempt_is_uncertain(&self) -> bool {
        self.attempts > 1
    }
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

    fn fingerprint(&self, secret: &[u8]) -> String {
        match self {
            Self::Oauth {
                issuer,
                client,
                account_type,
                subject,
            } => fingerprint(
                secret,
                &[
                    b"oauth",
                    issuer.as_bytes(),
                    client.as_bytes(),
                    account_type.as_bytes(),
                    subject.as_bytes(),
                ],
            ),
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
    fn fingerprint(&self, secret: &[u8]) -> String {
        fingerprint(
            secret,
            &[
                b"request",
                self.env.name.as_bytes(),
                self.env.api_url.as_bytes(),
                self.app.as_bytes(),
                self.body,
            ],
        )
    }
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
        Ok(Self {
            dir: config.join("gddy").join("hosting-execution"),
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
        let lock = options.open(self.dir.join("lock")).map_err(storage)?;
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
        let fingerprint = request.fingerprint(&journal.secret);
        let account = request.account.fingerprint(&journal.secret);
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
    ) -> Result<Option<&'a Record>, GddyError> {
        match record {
            Some(record) if record.reported_at.is_none_or(|at| at > self.started_at) => {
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
            let record = self.active(journal.records.get(&fingerprint), &account)?;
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
                let prior = journal.reported.get(&key).filter(|entry| entry.request == fingerprint);
                let record = current.filter(|record| record.key == key)
                    .or_else(|| prior.map(|entry| &entry.record));
                let Some(record) = record else {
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
                self.active(current, &account)?
            };
            let mut record = existing.cloned().unwrap_or_else(|| Record {
                key: Uuid::new_v4(),
                account,
                first_attempt: now,
                attempts: 0,
                accepted_id: None,
                reported_at: None,
            });
            if record.accepted_id.is_some() {
                return Ok((record, false));
            }
            if !record.can_send(now) {
                return Err(expired());
            }
            record.attempts = record.attempts.saturating_add(1);
            journal.reported.retain(|_, entry| {
                entry.record.reported_at.is_some_and(|at| now - at < WINDOW)
            });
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

    pub(super) async fn refused(
        &self,
        request: &Request<'_>,
        claim: &Record,
        retrying: bool,
    ) -> Result<(), GddyError> {
        self.transaction(request, |journal, fingerprint, _| {
            let record = journal
                .records
                .get_mut(&fingerprint)
                .filter(|r| r.key == claim.key && r.attempts == 1 && r.accepted_id.is_none());
            let Some(record) = record else {
                return Ok(((), false));
            };
            if retrying {
                record.attempts = 0;
            } else {
                journal.records.remove(&fingerprint);
            }
            Ok(((), true))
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
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder.create(dir)?;
    let metadata = dir.symlink_metadata()?;
    if !metadata.is_dir() || broad_permissions(&metadata) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Recovery directory is not private.",
        ));
    }
    Ok(())
}

fn broad_permissions(metadata: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        metadata.permissions().mode() & 0o077 != 0
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        false
    }
}

fn load(path: &Path) -> Result<Journal, GddyError> {
    match path.symlink_metadata() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Journal::default()),
        Err(error) => return Err(storage(error)),
        Ok(metadata) if !metadata.is_file() || broad_permissions(&metadata) => {
            return Err(storage("Recovery data is not a private file."));
        }
        Ok(_) => {}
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
    tmp.persist(path)?;
    #[cfg(unix)]
    {
        // Sync the file's directory and the two links leading to it. Either
        // gddy directory may have been created for this first write.
        for parent in dir.ancestors().take(3) {
            fs::File::open(parent)?.sync_all()?;
        }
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
        store
            .refused(&request, &first, false)
            .await
            .expect("refusal");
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
    }

    #[tokio::test]
    async fn a_pinned_key_cannot_allocate_a_new_record_after_a_refusal() {
        let now = Utc::now();
        let (_temp, store) = store(now);
        let env = env();
        let request = request(&env);
        let claim = store.claim(&request, now, None).await.expect("first key");
        store
            .refused(&request, &claim, false)
            .await
            .expect("definite refusal");
        assert!(store.claim(&request, now, Some(claim.key)).await.is_err());
        assert!(store.lookup(&request, now).await.expect("lookup").is_none());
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

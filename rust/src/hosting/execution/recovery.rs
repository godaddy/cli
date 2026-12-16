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
const CREATION_CLOCK_SKEW: TimeDelta = TimeDelta::minutes(1);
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
            .retain(|_, entry| entry.record.reported_at.is_none_or(&mut keep_recent));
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

    fn expired_record(
        &mut self,
        fingerprint: &str,
        account: &str,
        now: DateTime<Utc>,
    ) -> Result<&mut Record, GddyError> {
        let record = self.records.get_mut(fingerprint);
        if record.as_ref().is_some_and(|r| r.account != account) {
            return Err(account_changed());
        }
        record
            .filter(|r| {
                r.accepted_id.is_none()
                    && r.reported_at.is_none()
                    && r.attempts > 0
                    && now - r.first_attempt >= WINDOW - DELIVERY_MARGIN
            })
            .ok_or_else(|| {
                GddyError::validation("No matching expired WordPress submission was found.")
                    .with_fix("Use the original command, site, inputs, environment and sign-in. If the retry window is still open, run the original command again.")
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

// Preserve acceptances and explicit resolutions for overlapping invocations
// after a later command replaces the active record.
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
    #[serde(default)]
    confirmed_no_run: bool,
    // A run ID was reported or the operator confirmed no run was created.
    reported_at: Option<DateTime<Utc>>,
    #[serde(default)]
    canonical_endpoint: bool,
}

impl Record {
    pub(super) fn can_send(&self, now: DateTime<Utc>) -> bool {
        let age = now - self.first_attempt;
        !self.confirmed_no_run && age >= TimeDelta::zero() && age < WINDOW - DELIVERY_MARGIN
    }

    fn require_send_window(&self, now: DateTime<Utc>) -> Result<(), GddyError> {
        if self.confirmed_no_run {
            return Err(resolved_without_run());
        }
        if !self.can_send(now) {
            return Err(expired());
        }
        Ok(())
    }

    fn expired_reservation(&self, now: DateTime<Utc>) -> bool {
        self.attempts == 0 && self.accepted_id.is_none() && !self.can_send(now)
    }

    fn accept(&mut self, id: &str) {
        // A late 202 takes precedence over a no-run confirmation. A restart
        // must recover the ID if the CLI exits before printing it.
        self.accepted_id = Some(id.to_owned());
        self.confirmed_no_run = false;
        self.reported_at = None;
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

pub(super) enum Resolution<'a> {
    Run {
        key: Uuid,
        id: &'a str,
        created_at: DateTime<Utc>,
    },
    NoRun,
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
        .with_fix("Check the original run with --resume. Once it finishes, use --resolve-recovery with its ID and the original command inputs. If you cannot find the run, contact GoDaddy support. Use --confirm-no-run with the original command inputs only after support confirms no run was created.")
}

fn resolved_without_run() -> GddyError {
    GddyError::validation("The earlier WordPress submission was resolved without a run.")
        .with_fix("To start a new run, issue the original command again.")
}

fn submission_changed() -> GddyError {
    GddyError::validation("The saved WordPress submission changed.")
        .with_fix("Check the earlier run before trying again.")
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
        journal: &'a Journal,
        fingerprint: &str,
        account: &str,
        now: DateTime<Utc>,
    ) -> Result<Option<&'a Record>, GddyError> {
        // A command that started before a report may not have claimed a key
        // yet. Honor that report even if a newer command rotated it out.
        // An unreported late acceptance takes priority so a restart can print its ID.
        let archived = journal
            .reported
            .values()
            .filter(|entry| entry.request == fingerprint)
            .map(|entry| &entry.record)
            .filter(|record| record.reported_at.is_none_or(|at| at >= self.started_at))
            .min_by_key(|record| (record.reported_at, record.first_attempt, record.key));
        let record = archived.or_else(|| {
            journal.records.get(fingerprint).filter(|record| {
                !record.expired_reservation(now)
                    && record.reported_at.is_none_or(|at| at >= self.started_at)
            })
        });
        if record.is_some_and(|record| record.account != account) {
            return Err(account_changed());
        }
        Ok(record)
    }

    pub(super) async fn lookup(
        &self,
        request: &Request<'_>,
        now: DateTime<Utc>,
    ) -> Result<Option<Record>, GddyError> {
        self.transaction(request, |journal, fingerprint, account| {
            let record = self.active(journal, &fingerprint, &account, now)?;
            if let Some(record) = record.filter(|r| r.accepted_id.is_none()) {
                record.require_send_window(now)?;
            }
            Ok((record.cloned(), false))
        })
        .await
    }

    pub(super) async fn expired_key(
        &self,
        request: &Request<'_>,
        now: DateTime<Utc>,
    ) -> Result<Uuid, GddyError> {
        self.transaction(request, |journal, fingerprint, account| {
            let record = journal.expired_record(&fingerprint, &account, now)?;
            Ok((record.key, false))
        })
        .await
    }

    pub(super) async fn resolve_expired(
        &self,
        request: &Request<'_>,
        resolution: Resolution<'_>,
        now: impl FnOnce() -> DateTime<Utc>,
    ) -> Result<(), GddyError> {
        self.transaction(request, |journal, fingerprint, account| {
            let now = now();
            let record = journal.expired_record(&fingerprint, &account, now)?;
            if record.first_attempt > self.started_at {
                return Err(submission_changed());
            }
            if let Resolution::Run { key, id, created_at } = resolution {
                if record.key != key {
                    return Err(submission_changed());
                }
                if record.first_attempt - created_at > CREATION_CLOCK_SKEW {
                    return Err(GddyError::validation("This WordPress run predates the saved submission.")
                        .with_fix("Find the original run ID or ask GoDaddy support to verify the earlier submission."));
                }
                record.accepted_id = Some(id.to_owned());
            } else {
                record.confirmed_no_run = true;
            }
            // Keep a record for older invocations while letting a later command use a new key.
            record.reported_at = Some(now);
            Ok(((), true))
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
                self.active(journal, &fingerprint, &account, now)?
            };
            if existing.is_none() && journal.records.values().any(|record| {
                !record.canonical_endpoint && record.reported_at.is_none()
                    && (record.attempts > 0 || record.accepted_id.is_some())
            }) {
                return Err(GddyError::config("An earlier WordPress run needs its original configuration to recover.")
                    .with_fix("Restore the original environment settings and retry the earlier command with the same credential. If you have the run ID, verify it with --resume."));
            }
            // An unpinned invocation could otherwise submit again after its
            // report was pruned, even if a newer request already has a key.
            if expected_key.is_none()
                && existing.is_none_or(|record| record.accepted_id.is_none())
                && journal.pruned_reported_through.is_some_and(|at| at >= self.started_at)
            {
                return Err(GddyError::validation("An earlier WordPress run may already have finished.")
                    .with_fix("Check the original run before retrying. Use --resume if you have its ID."));
            }
            let mut record = existing.cloned().unwrap_or_else(|| Record {
                key: Uuid::new_v4(),
                account,
                first_attempt: now,
                attempts: 0,
                accepted_id: None,
                confirmed_no_run: false,
                reported_at: None,
                canonical_endpoint: true,
            });
            if record.accepted_id.is_some() {
                return Ok((record, false));
            }
            record.require_send_window(now)?;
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
                    .get_mut(&key)
                    .filter(|prior| prior.request == fingerprint)
                {
                    Some(prior) if prior.record.accepted_id.as_deref() == Some(id) => {
                        Ok(((), false))
                    }
                    Some(prior) if prior.record.confirmed_no_run => {
                        prior.record.accept(id);
                        Ok(((), true))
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
            record.accept(id);
            Ok(((), true))
        })
        .await
    }

    pub(super) async fn reported(&self, request: &Request<'_>, key: Uuid) -> Result<(), GddyError> {
        self.transaction(request, |journal, fingerprint, _| {
            let record = journal
                .records
                .get_mut(&fingerprint)
                .filter(|r| r.key == key)
                .or_else(|| {
                    journal
                        .reported
                        .get_mut(&key)
                        .filter(|entry| entry.request == fingerprint)
                        .map(|entry| &mut entry.record)
                });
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
                if record.confirmed_no_run {
                    return Err(resolved_without_run());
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
    #[cfg(unix)]
    create_durable_dir(dir)?;
    #[cfg(not(any(unix, windows)))]
    fs::create_dir_all(dir)?;
    let metadata = dir.symlink_metadata()?;
    if !metadata.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Recovery directory is not private.",
        ));
    }
    check_private(dir, &metadata)
}

#[cfg(unix)]
fn create_durable_dir(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt as _;

    if dir.try_exists()? {
        return Ok(());
    }
    let parent = dir
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    create_durable_dir(parent)?;
    // Open the parent before creating an entry that needs to be synced.
    let parent = fs::File::open(parent)?;
    if let Err(error) = fs::DirBuilder::new().mode(0o700).create(dir)
        && error.kind() != io::ErrorKind::AlreadyExists
    {
        return Err(error);
    }
    parent.sync_all()
}

#[cfg(unix)]
fn sync_initial_parents(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;

    // On the first write, an overlapping initializer may have created
    // private directories without yet syncing their entries. It must have
    // opened each parent before creating its child.
    for child in dir.ancestors() {
        if fs::metadata(child)?.permissions().mode() & 0o077 != 0 {
            break;
        }
        let Some(parent) = child.parent().filter(|p| !p.as_os_str().is_empty()) else {
            break;
        };
        match fs::File::open(parent) {
            Ok(parent) => parent.sync_all()?,
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => break,
            Err(error) => return Err(error),
        }
    }
    Ok(())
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
            || if record.confirmed_no_run {
                record.accepted_id.is_some()
                    || record.attempts == 0
                    || record
                        .reported_at
                        .is_none_or(|at| at - record.first_attempt < WINDOW - DELIVERY_MARGIN)
            } else {
                record.reported_at.is_some() && record.accepted_id.is_none()
            }
    };
    if journal.version != VERSION
        || journal.records.values().any(invalid)
        || journal.reported.iter().any(|(key, prior)| {
            *key != prior.record.key
                || invalid(&prior.record)
                || (prior.record.reported_at.is_none() && prior.record.accepted_id.is_none())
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
        if !path.try_exists()? {
            sync_initial_parents(dir)?;
        }
        tmp.persist(path)?;
        fs::File::open(dir)?.sync_all()?;
    }
    #[cfg(windows)]
    {
        let temporary = tmp.into_temp_path();
        windows::replace_durably(&temporary, path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;

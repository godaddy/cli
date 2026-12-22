//! Local cache of registration quotes, bridging `domain quote` → `domain purchase`.
//!
//! v3's `POST /registrations` needs more than the opaque `quoteToken`: it must
//! re-state the quote's `domain`, `period`, and `consent.agreementTypes` (which the
//! server cross-checks against the quote the token was minted for). The token is
//! opaque ("do not parse") and there is **no GET-quote endpoint**, so those values
//! can't be recovered from the token or re-fetched from the server. `domain quote`
//! therefore stashes the quote here and `domain purchase --quote-token` reads it
//! back — reuniting the token with the data the register body must echo, and
//! letting `purchase` charge the exact price that was reviewed.
//!
//! Entries are single-use: [`get`] reads a quote without consuming it (so the
//! `--agree` gate can show its terms before the user confirms), and [`remove`]
//! deletes it only after the registration succeeds. They also expire with the
//! token (~10 min), and expired entries are pruned whenever the cache is read
//! ([`get`]) or written ([`save`]) — so an abandoned quote's data (including a
//! serialized profile that may contain contact PII) doesn't linger past its
//! expiry once any later quote/purchase runs, and the file stays small. It
//! lives beside `contacts.toml`/`environments.toml`
//! (`dirs::config_dir()/gddy/quotes.json`); a quote token is a short-lived,
//! single-use capability, not a long-lived secret.
//!
//! (The domains team is being asked to add a `GET /registration-quotes/{token}`
//! route; if that lands, `purchase` could resolve the quote server-side and this
//! local cache could be retired.)

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::error::GddyError;

/// One cached quote: everything `domain purchase` needs to build the register
/// request that the `quoteToken` was minted for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CachedQuote {
    pub domain: String,
    pub period: u64,
    /// The `agreementType` values from the quote's `requiredAgreements` — echoed
    /// into `consent.agreementTypes`, which the server verifies against the quote.
    pub agreement_types: Vec<String>,
    /// Human-readable agreement titles (+ optional URLs), for the `--agree` review
    /// prompt at purchase time. Parallel to `agreement_types`.
    #[serde(default)]
    pub agreement_titles: Vec<String>,
    /// The locked price, pre-formatted for the receipt (e.g. "11.99").
    #[serde(default)]
    pub price: Option<String>,
    #[serde(default)]
    pub currency: Option<String>,
    /// RFC 3339 expiry of the quote token (from the quote's `expiresAt`); `None`
    /// if the API returned no expiry (then the entry never expires locally).
    #[serde(default)]
    pub expires_at: Option<String>,
    /// The exact `Profile` the quote was taken with, serialized.
    /// `register` must re-send it verbatim or the server rejects the mismatch
    /// (the token binds a hash of the domain/price/profile). `None` when the quote
    /// carried no profile.
    #[serde(default)]
    pub profile: Option<serde_json::Value>,
    /// Idempotency key for the `register` call, minted once at quote time and
    /// reused on every purchase attempt for this token. Reusing it means a retry
    /// after a lost/timed-out response is recognized server-side as the same
    /// request rather than risking a second charge. `None` only for entries
    /// written by an older CLI, where `purchase` falls back to generating one.
    #[serde(default)]
    pub idempotency_key: Option<String>,
    /// The quote's `fees` array (e.g. a premium domain's one-time acquisition
    /// charge), serialized verbatim. `purchase` must echo these back into
    /// `consent.acknowledgedFees` exactly (same types/amounts/currencies) or the
    /// server rejects the execute with `422 quote_mismatch`. `None` when the
    /// quote carried no fees (the common, non-premium case) or for quotes cached
    /// by an older CLI that predates premium-domain support.
    #[serde(default)]
    pub fees: Option<serde_json::Value>,
}

/// What the shared cache plumbing needs to know about an entry, so renewal
/// quotes can reuse it (see `renewal::cache`) without sharing a file or shape
/// with registration quotes.
pub(super) trait Cacheable: Serialize + DeserializeOwned + Clone {
    /// RFC 3339 expiry of the entry's quote token, if the API returned one.
    fn expires_at(&self) -> Option<&str>;
}

impl Cacheable for CachedQuote {
    fn expires_at(&self) -> Option<&str> {
        self.expires_at.as_deref()
    }
}

/// The result of looking a token up in the cache.
pub enum Lookup<Q = CachedQuote> {
    /// The quote was found. Not consumed here — [`get`] is read-only; the entry
    /// is removed (via [`remove`]) only once the registration succeeds.
    Found(Box<Q>),
    /// The token was present but its quote had expired.
    Expired,
    /// No quote for this token on this machine.
    Missing,
    /// No config directory could be resolved, so the cache can't be located at
    /// all (distinct from a genuinely absent quote — e.g. a stripped container).
    NoConfigDir,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(bound(serialize = "Q: Serialize", deserialize = "Q: Deserialize<'de>"))]
struct QuoteFile<Q> {
    #[serde(default)]
    quotes: BTreeMap<String, Q>,
}

impl<Q> Default for QuoteFile<Q> {
    fn default() -> Self {
        Self {
            quotes: BTreeMap::new(),
        }
    }
}

/// Path to the local quotes cache, if a config dir can be resolved. Mirrors
/// [`crate::contacts::contacts_path`] (same `gddy/` config directory).
pub fn quotes_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("gddy").join("quotes.json"))
}

/// Whether a cached quote has expired at `now`. An *absent* `expires_at` is
/// treated as not-expired (the API always returns one in practice; a quote with
/// no expiry never expires locally). An *unparseable* one is treated as expired:
/// a malformed timestamp only arises from corruption, a manual edit, or an older
/// format, so the entry is already suspect — expiring it avoids keeping its
/// serialized profile (potential PII) on disk indefinitely.
fn is_expired(quote: &impl Cacheable, now: chrono::DateTime<chrono::Utc>) -> bool {
    match quote.expires_at() {
        Some(ts) => chrono::DateTime::parse_from_rfc3339(ts)
            .map(|exp| exp.with_timezone(&chrono::Utc) <= now)
            .unwrap_or(true),
        None => false,
    }
}

/// Load the cache file. A missing or unparseable file yields an empty cache — it
/// is only a best-effort bridge, so a corrupt file must never brick `quote`/`purchase`.
fn load<Q: Cacheable>(path: &Path) -> QuoteFile<Q> {
    match std::fs::read_to_string(path) {
        Ok(contents) => serde_json::from_str(&contents).unwrap_or_default(),
        Err(_) => QuoteFile::default(),
    }
}

fn write<Q: Cacheable>(path: &Path, file: &QuoteFile<Q>) -> cli_engine::Result<()> {
    let json = serde_json::to_string_pretty(file).map_err(|e| {
        cli_engine::CliCoreError::message(format!("failed to serialize quotes: {e}"))
    })?;
    cli_engine::fs::write_string_atomic(path, &json)
}

/// Persist a quote under its token, first pruning any expired entries so the file
/// stays small. Fails with an actionable error when the file can't be written:
/// `purchase --quote-token` can only reconstruct the quote from this cache, so a
/// quote that wasn't saved can't be bought from this machine.
pub(crate) fn save(token: &str, quote: CachedQuote) -> Result<(), GddyError> {
    let Some(path) = quotes_path() else {
        return Err(no_config_dir_error(&quote.domain));
    };
    save_to(&path, chrono::Utc::now(), token, quote)
}

fn save_to(
    path: &Path,
    now: chrono::DateTime<chrono::Utc>,
    token: &str,
    quote: CachedQuote,
) -> Result<(), GddyError> {
    let domain = quote.domain.clone();
    save_at(path, now, token, quote).map_err(|e| save_failed_error(path, &domain, &e))
}

/// Where the user can point the cache instead, if their platform allows it.
/// Only Linux honors an environment variable: macOS and Windows resolve the
/// config folder from the account's home or known-folder settings, which a
/// process-level variable doesn't change.
pub(super) fn relocation_hint() -> Option<&'static str> {
    if cfg!(any(windows, target_os = "macos")) {
        None
    } else {
        Some("To save it somewhere else, set XDG_CONFIG_HOME to a writable folder")
    }
}

/// How to make a missing config directory resolvable, phrased to follow
/// "please" in a sentence. Platform-specific because each OS derives it
/// differently.
pub(super) fn no_config_dir_fix() -> &'static str {
    if cfg!(windows) {
        "make sure your Windows user profile folders are available"
    } else if cfg!(target_os = "macos") {
        "make sure HOME points to your home folder"
    } else {
        "make sure HOME (or XDG_CONFIG_HOME) points to a writable folder"
    }
}

fn save_failed_error(path: &Path, domain: &str, cause: &cli_engine::CliCoreError) -> GddyError {
    let dir = path.parent().unwrap_or(path).display();
    let relocate = relocation_hint()
        .map(|hint| format!(" {hint}; use the same setting when you run `gddy domain purchase`."))
        .unwrap_or_default();
    GddyError::config(format!(
        "could not save the quote for {domain} to {}: {cause}. `gddy domain purchase` \
         needs the saved quote to register the domain, so this quote can't be used.",
        path.display()
    ))
    .with_fix(format!(
        "Resolve the problem above (for example, make {dir} writable or free up disk space), \
         then run `gddy domain quote {domain}` again. Quotes are free.{relocate}"
    ))
}

fn no_config_dir_error(domain: &str) -> GddyError {
    GddyError::config(format!(
        "could not find a folder to save the quote for {domain} in. `gddy domain purchase` \
         needs the saved quote to register the domain, so this quote can't be used."
    ))
    .with_fix(format!(
        "Please {}, then run `gddy domain quote {domain}` again. Quotes are free.",
        no_config_dir_fix()
    ))
}

pub(super) fn save_at<Q: Cacheable>(
    path: &Path,
    now: chrono::DateTime<chrono::Utc>,
    token: &str,
    quote: Q,
) -> cli_engine::Result<()> {
    let mut file = load(path);
    file.quotes.retain(|_, q| !is_expired(q, now));
    file.quotes.insert(token.to_owned(), quote);
    write(path, &file)
}

/// Look up the quote for `token` **without** consuming it. Distinguishes an
/// expired quote from one that was never cached here so `purchase` can give a
/// precise error. Read-only on purpose: `purchase` reads the quote to show the
/// agreements (the `--agree` gate) and only [`remove`]s it once the registration
/// actually succeeds, so an aborted/gated attempt leaves the quote reusable.
pub fn get(token: &str) -> Lookup {
    lookup(quotes_path().as_deref(), token)
}

/// [`get`] for any cache file; `None` means no config directory resolved.
pub(super) fn lookup<Q: Cacheable>(path: Option<&Path>, token: &str) -> Lookup<Q> {
    let Some(path) = path else {
        return Lookup::NoConfigDir;
    };
    let now = chrono::Utc::now();
    // Read first: pruning drops the requested token when it has expired, which
    // would turn "that quote expired" into "no such quote".
    let found = get_at(path, now, token);
    // Best-effort: drop any expired entries (whose serialized profile may hold
    // contact PII) so an abandoned quote doesn't linger on disk past its expiry.
    prune_expired::<Q>(path, now);
    found
}

/// Remove every expired entry from the cache file, rewriting it only if any were
/// dropped. Best-effort — a write failure just leaves stale entries (which are
/// still treated as expired on read and pruned on the next successful write).
fn prune_expired<Q: Cacheable>(path: &Path, now: chrono::DateTime<chrono::Utc>) {
    let mut file = load::<Q>(path);
    let before = file.quotes.len();
    file.quotes.retain(|_, q| !is_expired(q, now));
    if file.quotes.len() != before
        && let Err(e) = write(path, &file)
    {
        tracing::warn!(error = %e, "could not prune expired quotes from the cache");
    }
}

pub(super) fn get_at<Q: Cacheable>(
    path: &Path,
    now: chrono::DateTime<chrono::Utc>,
    token: &str,
) -> Lookup<Q> {
    let file: QuoteFile<Q> = load(path);
    match file.quotes.get(token) {
        None => Lookup::Missing,
        Some(q) if is_expired(q, now) => Lookup::Expired,
        Some(q) => Lookup::Found(Box::new(q.clone())),
    }
}

/// Consume a quote once its registration has succeeded (single-use). Best-effort:
/// a write failure only risks a stale entry (which expires shortly anyway), so it
/// warns rather than failing the completed purchase. A no-op if the token is absent.
pub fn remove(token: &str) {
    discard::<CachedQuote>(quotes_path().as_deref(), token);
}

/// [`remove`] for any cache file.
pub(super) fn discard<Q: Cacheable>(path: Option<&Path>, token: &str) {
    let Some(path) = path else {
        return;
    };
    let mut file = load::<Q>(path);
    if file.quotes.remove(token).is_some()
        && let Err(e) = write(path, &file)
    {
        tracing::warn!(error = %e, "could not update the quote cache after a purchase");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(y: i32, mo: u32, d: u32, h: u32) -> chrono::DateTime<chrono::Utc> {
        chrono::Utc
            .with_ymd_and_hms(y, mo, d, h, 0, 0)
            .single()
            .expect("valid instant")
    }

    fn quote(domain: &str, expires: Option<&str>) -> CachedQuote {
        CachedQuote {
            domain: domain.to_owned(),
            period: 1,
            agreement_types: vec!["DNRA".to_owned()],
            agreement_titles: vec!["Registration Agreement".to_owned()],
            price: Some("11.99".to_owned()),
            currency: Some("USD".to_owned()),
            expires_at: expires.map(str::to_owned),
            profile: None,
            idempotency_key: Some("idem-test".to_owned()),
            fees: None,
        }
    }

    fn remove_at(path: &Path, token: &str) {
        let mut file = load::<CachedQuote>(path);
        if file.quotes.remove(token).is_some() {
            write(path, &file).expect("write");
        }
    }

    #[test]
    fn get_is_read_only_then_remove_consumes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("quotes.json");
        let now = at(2026, 7, 1, 12);

        save_at(
            &path,
            now,
            "tok-1",
            quote("example.com", Some("2026-07-01T12:09:00Z")),
        )
        .expect("save");

        // get returns the quote and, crucially, does NOT consume it (the --agree
        // gate reads it before the user confirms), so two reads both succeed.
        let mut found = 0;
        for _ in 0..2 {
            if let Lookup::Found(q) = get_at::<CachedQuote>(&path, now, "tok-1") {
                assert_eq!(q.domain, "example.com");
                assert_eq!(q.agreement_types, vec!["DNRA".to_owned()]);
                found += 1;
            }
        }
        assert_eq!(
            found, 2,
            "get must return Found without consuming the quote"
        );

        // remove consumes it (single-use, on successful purchase).
        remove_at(&path, "tok-1");
        assert!(matches!(
            get_at::<CachedQuote>(&path, now, "tok-1"),
            Lookup::Missing
        ));
    }

    #[test]
    fn lookup_reports_an_expired_token_as_expired_then_prunes_it() {
        // `lookup` prunes expired entries, which removes the very token being
        // asked about: it must read the entry first, or "that quote expired"
        // would come back as "no such quote".
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("quotes.json");
        save_at(
            &path,
            at(2020, 1, 1, 12),
            "old",
            quote("old.com", Some("2020-01-01T12:09:00Z")),
        )
        .expect("save");

        assert!(matches!(
            lookup::<CachedQuote>(Some(&path), "old"),
            Lookup::Expired
        ));
        // The stale entry is gone afterwards, so the next ask can't see it.
        assert!(!load::<CachedQuote>(&path).quotes.contains_key("old"));
        assert!(matches!(
            lookup::<CachedQuote>(Some(&path), "old"),
            Lookup::Missing
        ));
        assert!(matches!(
            lookup::<CachedQuote>(None, "old"),
            Lookup::NoConfigDir
        ));
    }

    #[test]
    fn expired_token_reports_expired_not_found() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("quotes.json");
        // Saved at noon, expires 12:09; read at 13:00 → expired.
        save_at(
            &path,
            at(2026, 7, 1, 12),
            "tok-1",
            quote("example.com", Some("2026-07-01T12:09:00Z")),
        )
        .expect("save");
        assert!(matches!(
            get_at::<CachedQuote>(&path, at(2026, 7, 1, 13), "tok-1"),
            Lookup::Expired
        ));
    }

    #[test]
    fn unparseable_expiry_is_treated_as_expired() {
        // A malformed timestamp (corruption/manual edit/old format) must not keep
        // an entry — and its potential PII — alive forever.
        let q = quote("x.com", Some("not-a-timestamp"));
        assert!(is_expired(&q, at(2026, 7, 1, 12)));
        // Absent expiry still means never-expires-locally.
        let no_expiry = quote("y.com", None);
        assert!(!is_expired(&no_expiry, at(2026, 7, 1, 12)));
    }

    #[test]
    fn unknown_token_is_missing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("quotes.json");
        assert!(matches!(
            get_at::<CachedQuote>(&path, at(2026, 7, 1, 12), "nope"),
            Lookup::Missing
        ));
    }

    #[test]
    fn save_prunes_expired_entries() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("quotes.json");
        let early = at(2026, 7, 1, 12);
        save_at(
            &path,
            early,
            "old",
            quote("old.com", Some("2026-07-01T12:05:00Z")),
        )
        .expect("save");
        // A later save (past the first's expiry) should drop the stale entry.
        let later = at(2026, 7, 1, 13);
        save_at(
            &path,
            later,
            "new",
            quote("new.com", Some("2026-07-01T13:09:00Z")),
        )
        .expect("save");

        assert!(matches!(
            get_at::<CachedQuote>(&path, later, "old"),
            Lookup::Missing
        ));
        assert!(matches!(
            get_at::<CachedQuote>(&path, later, "new"),
            Lookup::Found(_)
        ));
    }

    #[test]
    fn unwritable_cache_location_fails_with_actionable_error() {
        use cli_engine::DetailedError as _;

        // A regular file where the `gddy/` directory should be makes the save
        // fail for any user (including root), unlike a permissions-based setup.
        let dir = tempfile::tempdir().expect("tempdir");
        let blocker = dir.path().join("gddy");
        std::fs::write(&blocker, "not a directory").expect("write blocker");
        let path = blocker.join("quotes.json");

        let err = save_to(
            &path,
            at(2026, 7, 1, 12),
            "tok-1",
            quote("example.com", Some("2026-07-01T12:09:00Z")),
        )
        .expect_err("save must fail when the directory can't be created");

        assert_eq!(err.error_code(), "CONFIG_ERROR");
        let message = err.to_string();
        assert!(message.contains("example.com"), "{message}");
        assert!(
            message.contains(&path.display().to_string()),
            "message must name the file: {message}"
        );
        let fix = err.error_fix().expect("fix");
        assert!(
            fix.contains(&blocker.display().to_string()),
            "fix must name the folder: {fix}"
        );
        assert!(fix.contains("gddy domain quote example.com"), "{fix}");
        assert_eq!(
            fix.contains("gddy domain purchase"),
            relocation_hint().is_some(),
            "relocation advice (and the reminder to reuse it at purchase) is platform-specific: {fix}"
        );
        assert!(matches!(
            get_at::<CachedQuote>(&path, at(2026, 7, 1, 12), "tok-1"),
            Lookup::Missing
        ));
    }

    #[test]
    fn missing_config_dir_error_says_how_to_fix_it() {
        use cli_engine::DetailedError as _;

        let err = no_config_dir_error("example.com");
        assert_eq!(err.error_code(), "CONFIG_ERROR");
        let fix = err.error_fix().expect("fix");
        assert!(fix.contains(no_config_dir_fix()), "{fix}");
        assert!(fix.contains("gddy domain quote example.com"), "{fix}");
    }

    #[test]
    fn prune_expired_removes_stale_entries_from_disk() {
        // Bounds PII-at-rest: an expired quote is physically removed on read,
        // not just masked as expired, so an abandoned quote can't linger.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("quotes.json");
        let saved = at(2026, 7, 1, 12);
        save_at(
            &path,
            saved,
            "old",
            quote("old.com", Some("2026-07-01T12:30:00Z")),
        )
        .expect("save");
        save_at(
            &path,
            saved,
            "live",
            quote("live.com", Some("2026-07-01T14:00:00Z")),
        )
        .expect("save");

        // At 13:00 "old" (expires 12:30) is stale; "live" (expires 14:00) isn't.
        prune_expired::<CachedQuote>(&path, at(2026, 7, 1, 13));

        let remaining = load::<CachedQuote>(&path).quotes;
        assert!(
            !remaining.contains_key("old"),
            "expired entry must be pruned from disk"
        );
        assert!(remaining.contains_key("live"), "live entry must remain");
    }
}

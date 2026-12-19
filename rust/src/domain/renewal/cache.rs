//! Local cache of renewal quotes, bridging `domain renewal quote` → `domain
//! renewal purchase`.
//!
//! Executing a renewal needs more than the opaque `quoteToken`: the request must
//! restate the quote's `domain` and `period`, and the token can't be read back
//! from the server. The quote is saved here when it's issued, and `purchase`
//! reads it to show what's being renewed and to charge exactly the reviewed
//! quote. Saving the idempotency key with it means a retry after a lost
//! response is recognized as the same renewal, not a second charge.
//!
//! Entries live in their own file beside the registration quotes
//! (`dirs::config_dir()/gddy/renewal-quotes.json`), expire with the token
//! (~10 minutes) and are single-use. The reading, writing and expiry rules are
//! shared with the registration cache.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::domain::quote_cache::{
    self, Cacheable, Lookup, no_config_dir_fix, relocation_hint, save_at,
};
use crate::error::GddyError;

/// One cached renewal quote: what `purchase` needs to build the request the
/// `quoteToken` was issued for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct CachedRenewalQuote {
    pub domain: String,
    pub period: u64,
    /// The locked price, formatted for display (for example "11.99").
    #[serde(default)]
    pub price: Option<String>,
    #[serde(default)]
    pub currency: Option<String>,
    /// The domain's expiry when the quote was issued.
    #[serde(default)]
    pub current_expires_at: Option<String>,
    /// The expiry the renewal would produce. Informational: the real new expiry
    /// is only known once the renewal completes.
    #[serde(default)]
    pub new_expires_at: Option<String>,
    /// When the quote token expires.
    #[serde(default)]
    pub expires_at: Option<String>,
    /// Sent with the renewal request on every attempt for this token.
    pub idempotency_key: String,
}

impl Cacheable for CachedRenewalQuote {
    fn expires_at(&self) -> Option<&str> {
        self.expires_at.as_deref()
    }
}

fn path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("gddy").join("renewal-quotes.json"))
}

/// Save a quote under its token. Fails with a fix when it can't be written,
/// since `purchase` can only renew from a saved quote.
pub(super) fn save(token: &str, quote: CachedRenewalQuote) -> Result<(), GddyError> {
    let Some(path) = path() else {
        return Err(no_config_dir_error(&quote.domain));
    };
    save_to(&path, chrono::Utc::now(), token, quote)
}

fn save_to(
    path: &Path,
    now: chrono::DateTime<chrono::Utc>,
    token: &str,
    quote: CachedRenewalQuote,
) -> Result<(), GddyError> {
    let domain = quote.domain.clone();
    save_at(path, now, token, quote).map_err(|cause| {
        let dir = path.parent().unwrap_or(path).display();
        let relocate = relocation_hint()
            .map(|hint| {
                format!(
                    " {hint}; use the same setting when you run `gddy domain \
                    renewal purchase`."
                )
            })
            .unwrap_or_default();
        GddyError::config(format!(
            "could not save the renewal quote for {domain} to {}: {cause}. \
            `gddy domain renewal purchase` needs the saved quote to renew the \
            domain, so this quote can't be used.",
            path.display()
        ))
        .with_fix(format!(
            "Resolve the problem above (for example, make {dir} writable or free \
            up disk space), then run `gddy domain renewal quote {domain}` again. \
            Quotes are free.{relocate}"
        ))
    })
}

fn no_config_dir_error(domain: &str) -> GddyError {
    GddyError::config(format!(
        "could not find a folder to save the renewal quote for {domain} in. \
        `gddy domain renewal purchase` needs the saved quote to renew the \
        domain, so this quote can't be used."
    ))
    .with_fix(format!(
        "Please {}, then run `gddy domain renewal quote {domain}` again. Quotes \
        are free.",
        no_config_dir_fix()
    ))
}

/// Look up a quote without using it up, so a run that stops at the
/// `--confirm` gate leaves the quote reusable.
pub(super) fn get(token: &str) -> Lookup<CachedRenewalQuote> {
    quote_cache::lookup(path().as_deref(), token)
}

/// Drop a quote once its renewal was accepted (single-use).
pub(super) fn remove(token: &str) {
    quote_cache::discard::<CachedRenewalQuote>(path().as_deref(), token);
}

/// The error for a quote the cache doesn't have a usable entry for.
pub(super) fn lookup_error(lookup: &Lookup<CachedRenewalQuote>) -> Option<GddyError> {
    match lookup {
        Lookup::Found(_) => None,
        Lookup::Expired => Some(
            GddyError::new(
                crate::error::codes::CONFLICT,
                "that renewal quote has expired (quotes last about 10 minutes).",
            )
            .with_fix("Get a new quote with: gddy domain renewal quote <domain>"),
        ),
        Lookup::Missing => Some(
            GddyError::validation(
                "\
                no saved renewal quote for that token. It might be expired or \
                already used to renew the domain.",
            )
            .with_fix(
                "Check whether the domain already renewed with \
                `gddy domain list`. If it hasn't, get a new quote with \
                `gddy domain renewal quote <domain>`",
            ),
        ),
        Lookup::NoConfigDir => Some(
            GddyError::config(
                "\
                could not find the folder where `domain renewal quote` saves \
                quotes. `domain renewal purchase` needs that saved quote to \
                renew the domain.",
            )
            .with_fix(format!(
                "Please {}, then run `gddy domain renewal quote <domain>` again.",
                no_config_dir_fix()
            )),
        ),
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use cli_engine::DetailedError as _;

    use super::*;

    fn at(h: u32) -> chrono::DateTime<chrono::Utc> {
        chrono::Utc
            .with_ymd_and_hms(2026, 7, 1, h, 0, 0)
            .single()
            .expect("valid instant")
    }

    fn quote(domain: &str, expires: &str) -> CachedRenewalQuote {
        CachedRenewalQuote {
            domain: domain.to_owned(),
            period: 2,
            price: Some("22.99".to_owned()),
            currency: Some("USD".to_owned()),
            current_expires_at: Some("2027-03-15T00:00:00Z".to_owned()),
            new_expires_at: Some("2029-03-15T00:00:00Z".to_owned()),
            expires_at: Some(expires.to_owned()),
            idempotency_key: "idem-test".to_owned(),
        }
    }

    #[test]
    fn a_saved_quote_round_trips_with_its_idempotency_key_until_it_expires() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("renewal-quotes.json");
        save_to(
            &file,
            at(12),
            "tok",
            quote("example.com", "2026-07-01T12:10:00Z"),
        )
        .expect("save");

        let found = match quote_cache::get_at::<CachedRenewalQuote>(&file, at(12), "tok") {
            Lookup::Found(quote) => Some(*quote),
            _ => None,
        }
        .expect("the saved quote");
        assert_eq!(found.idempotency_key, "idem-test");
        assert_eq!(found.period, 2);

        assert!(matches!(
            quote_cache::get_at::<CachedRenewalQuote>(&file, at(13), "tok"),
            Lookup::Expired
        ));
        assert!(matches!(
            quote_cache::get_at::<CachedRenewalQuote>(&file, at(12), "other"),
            Lookup::Missing
        ));
    }

    #[test]
    fn saving_fails_with_a_fix_that_names_the_renewal_quote_command() {
        let dir = tempfile::tempdir().expect("tempdir");
        // A regular file where the `gddy/` directory should be makes the save
        // fail for any user, including root.
        let blocker = dir.path().join("gddy");
        std::fs::write(&blocker, "not a directory").expect("write blocker");

        let error = save_to(
            &blocker.join("renewal-quotes.json"),
            at(12),
            "tok",
            quote("example.com", "2026-07-01T12:10:00Z"),
        )
        .expect_err("save must fail");
        assert_eq!(error.error_code(), "CONFIG_ERROR");
        let fix = error.error_fix().expect("fix");
        assert!(
            fix.contains("gddy domain renewal quote example.com"),
            "{fix}"
        );
    }

    #[test]
    fn each_unusable_lookup_says_what_to_do() {
        assert!(lookup_error(&Lookup::Found(Box::new(quote("a.com", "x")))).is_none());
        for (lookup, code) in [
            (Lookup::Expired, "CONFLICT"),
            (Lookup::Missing, "VALIDATION_ERROR"),
            (Lookup::NoConfigDir, "CONFIG_ERROR"),
        ] {
            let error = lookup_error(&lookup).expect("an error");
            assert_eq!(error.error_code(), code);
            let fix = error.error_fix().expect("fix");
            assert!(fix.contains("domain renewal quote"), "{fix}");
            // A stray line break in a string literal would print mid-sentence.
            for text in [fix.to_string(), error.to_string()] {
                assert!(!text.contains('\n'), "line break in: {text:?}");
            }
        }
    }
}

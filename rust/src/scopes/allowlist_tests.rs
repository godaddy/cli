//! Checks every scope the CLI can request against the real authorization
//! server, so a scope that isn't allow-listed on the CLI's OAuth client fails
//! CI instead of breaking `gddy auth login` for everyone on the next release.
//!
//! The authorize endpoint validates `scope` before it asks anyone to sign in,
//! and it needs no credentials. A scope the client may not request is answered
//! with a redirect straight to the `redirect_uri` carrying
//! `error=invalid_scope`; an allowed scope is redirected to the SSO login page
//! instead. Nothing is granted and no browser is involved: each probe is one
//! unauthenticated GET whose redirect is not followed.
//!
//! These tests need network access, so they are `#[ignore]`d and don't run in a
//! plain `cargo test`. CI runs them explicitly:
//!
//! ```text
//! cargo test --all-targets scopes::allowlist_tests -- --ignored
//! ```

use std::time::Duration;

use reqwest::{header::LOCATION, redirect::Policy};
use url::Url;

use super::{DIRECTIVES, SCOPE_REGISTRY};
use crate::environments;

/// The built-in environments that ship a compiled-in OAuth client. Each client
/// keeps its own allow-list, so a scope has to be registered on both.
const ENVS: &[&str] = &["ote", "prod"];

/// Loopback `redirect_uri` for the probes. Authorization servers accept any
/// loopback port (RFC 8252), and the redirect is never followed, so nothing
/// listens here.
const REDIRECT_URI: &str = "http://127.0.0.1:1/callback";

/// A syntactically valid S256 PKCE challenge. The server never sees a verifier.
const CODE_CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

/// A scope no client can have registered, used to prove the endpoint still
/// rejects unknown scopes. Without this a server that stopped validating
/// `scope` would make every other check pass vacuously.
const UNREGISTERED_SCOPE: &str = "gddy-allowlist-check.nonexistent:read";

/// What the authorization server did with a single-scope authorize request.
#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    /// Redirected on to sign-in, meaning the scope passed validation.
    Allowed,
    /// Redirected back to the client with an OAuth error. `error` is the
    /// standard code (`invalid_scope`, `invalid_client`, ...), kept apart from
    /// the description so a caller can tell a scope rejection from any other
    /// failure.
    Rejected { error: String, description: String },
}

async fn probe(
    http: &reqwest::Client,
    authorize_url: &str,
    client_id: &str,
    scope: &str,
) -> Result<Verdict, String> {
    let response = http
        .get(authorize_url)
        .query(&[
            ("client_id", client_id),
            ("response_type", "code"),
            ("redirect_uri", REDIRECT_URI),
            ("scope", scope),
            ("state", "allowlist-check"),
            ("code_challenge", CODE_CHALLENGE),
            ("code_challenge_method", "S256"),
        ])
        .send()
        .await
        .map_err(|err| format!("request failed: {err}"))?;

    if !response.status().is_redirection() {
        return Err(format!("expected a redirect, got {}", response.status()));
    }
    let location = response
        .headers()
        .get(LOCATION)
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| "redirect has no usable Location header".to_owned())?;
    let target = Url::parse(location).map_err(|err| format!("bad Location {location:?}: {err}"))?;

    let back_to_client = Url::parse(REDIRECT_URI).is_ok_and(|redirect| {
        target.host_str() == redirect.host_str() && target.path() == redirect.path()
    });
    if !back_to_client {
        // Anything that isn't the callback is the server carrying on with the
        // flow (the sign-in page); an error is only ever delivered to the callback.
        return Ok(Verdict::Allowed);
    }
    let query: std::collections::HashMap<_, _> = target.query_pairs().collect();
    match query.get("error") {
        Some(error) => Ok(Verdict::Rejected {
            error: error.to_string(),
            description: query
                .get("error_description")
                .map(|d| d.to_string())
                .unwrap_or_default(),
        }),
        None => Err(format!("callback redirect without an error: {location}")),
    }
}

/// Every scope in the registry — the login defaults, the step-up scopes and the
/// directives — must be accepted by each built-in OAuth client.
#[tokio::test]
#[ignore = "calls the real authorization servers; run with `-- --ignored`"]
async fn every_registered_scope_is_allowlisted_on_the_oauth_clients() {
    let http = reqwest::Client::builder()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(30))
        .build()
        .expect("build HTTP client");

    let mut failures = Vec::new();
    for env in ENVS {
        let config = environments::resolve_builtin(env).expect("built-in environment resolves");

        // Control: if the server accepts a scope that can't exist, it isn't
        // validating, and the "allowed" results below would mean nothing. It
        // must be `invalid_scope` specifically: another error (`invalid_client`,
        // `server_error`, ...) says nothing about scope validation.
        let control = probe(
            &http,
            &config.auth_url,
            &config.client_id,
            UNREGISTERED_SCOPE,
        )
        .await;
        assert!(
            matches!(&control, Ok(Verdict::Rejected { error, .. }) if error == "invalid_scope"),
            "[{env}] expected {UNREGISTERED_SCOPE:?} to be rejected with `invalid_scope`, so this \
             check can't tell allowed from disallowed scopes; got {control:?}"
        );

        for info in SCOPE_REGISTRY {
            let kind = if DIRECTIVES.contains(&info.scope) {
                "directive"
            } else if info.default {
                "default"
            } else {
                "step-up"
            };
            match probe(&http, &config.auth_url, &config.client_id, info.scope).await {
                Ok(Verdict::Allowed) => {}
                Ok(Verdict::Rejected { error, description }) => {
                    failures.push(format!(
                        "[{env}] {kind} scope {:?}: {error} ({description})",
                        info.scope
                    ));
                }
                Err(err) => failures.push(format!(
                    "[{env}] {kind} scope {:?}: could not be checked: {err}",
                    info.scope
                )),
            }
        }
    }

    assert!(
        failures.is_empty(),
        "the authorization server rejected scopes the CLI requests. Register each one on the \
         OAuth client for that environment before merging (step 3 in the `scopes::declarations` \
         docs):\n  {}",
        failures.join("\n  ")
    );
}

/// The login request is a single authorize call carrying every default scope at
/// once, and one rejected scope fails the whole thing — exactly what the CLI
/// sends, so check that combined request as well as each scope alone.
#[tokio::test]
#[ignore = "calls the real authorization servers; run with `-- --ignored`"]
async fn the_combined_login_request_is_accepted_on_the_oauth_clients() {
    let http = reqwest::Client::builder()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(30))
        .build()
        .expect("build HTTP client");

    let combined = super::DEFAULT_OAUTH_SCOPES.join(" ");
    for env in ENVS {
        let config = environments::resolve_builtin(env).expect("built-in environment resolves");
        let verdict = probe(&http, &config.auth_url, &config.client_id, &combined).await;
        assert_eq!(
            verdict,
            Ok(Verdict::Allowed),
            "[{env}] login request with scopes {combined:?}"
        );
    }
}

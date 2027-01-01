use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use async_trait::async_trait;
use cli_engine::{
    Credential, CredentialRequest, Result,
    auth::{
        AuthProvider,
        pkce::{JwksVerifier, OidcDiscovery, PkceAuthProvider},
    },
};
use url::Url;

use crate::environments::{self, GddyEnvConfig};
use crate::pat::{self, PatEntry};
use crate::scopes;

/// Single auth provider, built per call from gddy's own resolved
/// [`GddyEnvConfig`] (already fully derived — `auth_url`/`token_url` filled
/// in from `api_url` wherever the environment left them blank — by its own
/// `#[env_config(...)]` attributes, not by anything gddy-specific bolted on
/// after resolution), then wired via `.with_environments` so cli-engine's
/// own resolution stays consistent with gddy's.
///
/// Passing static empty base args to a single, long-lived `PkceAuthProvider`
/// (as this used to) would mean any environment relying on that derivation
/// (e.g. the real `dev`/`test` file entries, which only set `client_id`)
/// tries to hit an empty auth/token URL — a real, reproduced bug, not a
/// hypothetical one. So each call resolves `env` first and passes the
/// fully-derived values in as the provider's base args.
///
/// The provider is still always constructed with the fixed name `"godaddy"`
/// (not `env`), so cli-engine's credential storage key
/// (`app_id`/`provider_name`/`env`) stays `(app_id, "godaddy", env)`
/// regardless of how many times this rebuilds the provider — the one-time
/// credential-key change (and required re-login) from collapsing gddy's
/// former per-env-named providers happens exactly once, not per call.
#[derive(Debug, Default)]
pub struct GoDaddyAuthProvider;

impl GoDaddyAuthProvider {
    pub fn new() -> Self {
        Self
    }

    /// Resolves `env`, logs the OAuth parameters that will be used (see
    /// [`log_resolved_oauth`]), and builds a `PkceAuthProvider` from the
    /// fully-derived values.
    ///
    /// Resolves up front (rather than relying solely on `.with_environments`'s
    /// internal, silently-degrading resolution) so an unknown env surfaces a
    /// clear error here instead of a confusing OAuth failure later.
    fn provider_for(&self, env: &str) -> Result<PkceAuthProvider> {
        let resolved = environments::resolve(env)?;
        build_provider(&resolved)
    }
}

/// The sign-in service's issuer for an API `host`.
///
/// GoDaddy's sign-in service names itself `https://oauth.<api host>` (for
/// example `https://oauth.api.godaddy.com`) but serves its endpoints, signing
/// keys included, from `https://<api host>`.
fn issuer_for(host: &str) -> String {
    format!("https://oauth.{host}")
}

/// The signing-key verifier for the sign-in service on API `host`.
///
/// One verifier per host, so the signing keys it fetches are kept for the life
/// of the process even though the provider is rebuilt on every call. Discovery
/// is allowed to point at `host` itself, where the keys are served.
fn sign_in_verifier(host: &str) -> Result<Arc<JwksVerifier>> {
    static VERIFIERS: OnceLock<Mutex<HashMap<String, Arc<JwksVerifier>>>> = OnceLock::new();
    let mut verifiers = VERIFIERS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(verifier) = verifiers.get(host) {
        return Ok(Arc::clone(verifier));
    }
    let discovery = OidcDiscovery::new(issuer_for(host))?.with_allowed_hosts(&[host])?;
    let verifier = Arc::new(JwksVerifier::from_discovery(Arc::new(discovery))?);
    verifiers.insert(host.to_owned(), Arc::clone(&verifier));
    Ok(verifier)
}

/// Holds a sign-in to GoDaddy's service to what that service guarantees:
///
/// - the response must name GoDaddy's issuer, so a response from some other
///   server is never redeemed;
/// - the id_token must echo the request's `nonce`;
/// - who is signed in comes only from an id_token whose signature, issuer,
///   audience and expiry have been checked, never from the unchecked token text
///   kept in storage.
///
/// An address elsewhere, such as a local sign-in server a developer points
/// `GDDY_AUTH_URL` at, has no issuer or behavior the CLI can know, so it is
/// left as it was: unchecked, and its identity is for display only.
fn with_sign_in_checks(provider: PkceAuthProvider, auth_url: &str) -> Result<PkceAuthProvider> {
    let Some(host) = godaddy_api_host(auth_url) else {
        tracing::debug!("sign-in address is not a GoDaddy API host; sign-in is not verified");
        return Ok(provider);
    };
    Ok(provider
        .with_expected_issuer(issuer_for(&host))
        .with_required_nonce()
        .with_id_token_verifier(sign_in_verifier(&host)?))
}

/// The host of `auth_url` when it is a GoDaddy API address: `https`, no port,
/// `api.godaddy.com` or `api.<environment>-godaddy.com`.
fn godaddy_api_host(auth_url: &str) -> Option<String> {
    let url = Url::parse(auth_url).ok()?;
    if url.scheme() != "https" || url.port().is_some() {
        return None;
    }
    let host = url.host_str()?;
    let godaddy = host.ends_with(".godaddy.com") || host.ends_with("-godaddy.com");
    (host.starts_with("api.") && godaddy).then(|| host.to_owned())
}

/// Builds a `PkceAuthProvider` named `"godaddy"` (not `env` — see
/// [`GoDaddyAuthProvider`]'s doc) from an already-resolved (and
/// gddy-specific-derived) environment.
fn build_provider(env: &GddyEnvConfig) -> Result<PkceAuthProvider> {
    log_resolved_oauth(env);
    let provider = PkceAuthProvider::new(
        "godaddy",
        env.auth_url.clone(),
        env.token_url.clone(),
        env.client_id.clone(),
        scopes::DEFAULT_OAUTH_SCOPES,
    )
    // Identity and refresh plumbing, not data access: a login narrowed with
    // `--only-scopes` must still be able to identify the user and renew itself.
    .with_always_requested_scopes(scopes::DIRECTIVES)
    .with_app_id(environments::APP_ID)
    .with_ephemeral_redirect_port()
    .with_environments(Arc::clone(environments::instance()));
    with_sign_in_checks(provider, &env.auth_url)
}

/// Build a `Credential` from a PAT entry.
///
/// The PAT is opaque to the CLI; the gateway exchanges it for an OAuth access
/// token. `identity` is set to a display name since the token itself carries no
/// readable subject claim.
fn pat_credential(env: &str, entry: &PatEntry) -> Credential {
    Credential {
        token: entry.token.clone(),
        provider: pat::PROVIDER.to_owned(),
        env: env.to_owned(),
        identity: if entry.name.is_empty() {
            "PAT".to_owned()
        } else {
            format!("PAT ({})", entry.name)
        },
        ..Credential::default()
    }
}

/// Emit (at debug level) the OAuth parameters that will be used for login and
/// the code→token exchange. cli-engine builds the actual token request, so this
/// is the CLI's single point of visibility into the client id / endpoints that
/// drive an `invalid_client`/`invalid_grant` failure.
///
/// It mirrors `GddyEnvConfig`'s own app-scoped `GDDY_AUTH_URL`/`GDDY_TOKEN_URL`
/// overrides so the logged values are what's actually sent — and flags when a
/// value comes from an env var rather than config, which is the usual cause of
/// a "wrong client id". No secrets are logged (the OAuth client id is a public
/// identifier; tokens never pass through here).
///
/// Enable with `RUST_LOG=gddy=debug` (e.g. `RUST_LOG=gddy=debug gddy domain
/// available example.com --env dev`).
fn log_resolved_oauth(env: &GddyEnvConfig) {
    if !tracing::enabled!(tracing::Level::DEBUG) {
        return;
    }
    // App-scoped, not environment-scoped — matches `GddyEnvConfig`'s own
    // `env_config(env = "AUTH_URL"/"TOKEN_URL")` attributes. `client_id` has
    // no such attribute (no env-var override exists for it), so it's always
    // just `env.client_id` below. A blank value is treated as absent, same
    // as `EnvConfig`'s own resolution.
    let prefix = environments::env_prefix(environments::APP_ID);
    let override_var = |suffix: &str| {
        std::env::var(format!("{prefix}_{suffix}"))
            .ok()
            .filter(|v| !v.trim().is_empty())
    };
    let auth_url_ovr = override_var("AUTH_URL");
    let token_url_ovr = override_var("TOKEN_URL");
    tracing::debug!(
        env = %env.name,
        client_id = %env.client_id,
        auth_url = %auth_url_ovr.as_deref().unwrap_or(&env.auth_url),
        auth_url_from_env_var = auth_url_ovr.is_some(),
        token_url = %token_url_ovr.as_deref().unwrap_or(&env.token_url),
        token_url_from_env_var = token_url_ovr.is_some(),
        redirect_uri = "http://127.0.0.1:<ephemeral>/callback",
        "resolved OAuth client for login/token exchange"
    );
}

#[async_trait]
impl AuthProvider for GoDaddyAuthProvider {
    fn name(&self) -> &str {
        "godaddy"
    }

    async fn get_credential(&self, env: &str, command: &str, tier: &str) -> Result<Credential> {
        if let Some(entry) = pat::resolve_pat(env).await {
            return Ok(pat_credential(env, &entry));
        }
        let provider = self.provider_for(env)?;
        provider.get_credential(env, command, tier).await
    }

    async fn get_credential_for(&self, req: &CredentialRequest<'_>) -> Result<Credential> {
        // PATs have fixed scopes; the gateway enforces them. Use a PAT when one is
        // configured, otherwise fall back to PKCE OAuth scope step-up.
        if let Some(entry) = pat::resolve_pat(req.env).await {
            return Ok(pat_credential(req.env, &entry));
        }
        // `Dispatcher::login_with_scope_mode` (the handler behind `auth login
        // --scope` and `--only-scopes`) synthesizes its `CredentialRequest`
        // with an empty command path — no ordinary command routes through
        // `get_credential_for` with `command` unset. That makes it the one
        // place to turn explicitly *requested* scopes, which may be selectors
        // such as `read` or `shopping.*`, into concrete scopes and to check
        // them against the CLI's authoritative registry before asking the
        // authorization server, so a misspelled or unregistered `--scope` fails
        // fast with a readable message instead of surfacing as the auth
        // server's opaque `invalid_scope`. Regular commands'
        // `with_scopes`-declared scopes, and `api call --scope`'s ad-hoc
        // catalog-derived scopes, are deliberately not re-validated here — see
        // the module docs on [`scopes`] for why those fall outside the
        // registry.
        let provider = self.provider_for(req.env)?;
        if !req.command.is_empty() {
            return provider.get_credential_for(req).await;
        }
        let mut meta = req.meta.clone();
        meta.set_scopes(scopes::expand_selectors(&req.meta.scopes)?);
        provider
            .get_credential_for(&CredentialRequest::new(
                req.env,
                req.command,
                req.tier,
                &meta,
            ))
            .await
    }

    async fn status(&self, env: &str) -> Result<Credential> {
        if let Some(entry) = pat::resolve_pat(env).await {
            return Ok(pat_credential(env, &entry));
        }
        let provider = self.provider_for(env)?;
        provider.status(env).await
    }

    async fn logout(&self, env: &str) -> Result<()> {
        // Remove any stored PAT for the environment; ignore errors because the
        // OAuth logout that follows is authoritative and PAT may not exist.
        if let Err(err) = pat::delete_pat(env).await {
            tracing::debug!(env, error = %err, "ignoring PAT delete error during logout");
        }
        let provider = self.provider_for(env)?;
        provider.logout(env).await
    }

    async fn list_environments(&self) -> Result<Vec<String>> {
        // List every environment that could plausibly have a cached
        // credential — built-ins + locally-configured envs (env-var-only
        // envs are excluded from `listable`, matching the `env list`
        // contract) plus anything with a registered PAT. `listable` falls
        // back to built-ins on a malformed local config, so this never fails
        // wholesale.
        //
        // `PkceAuthProvider::list_environments` can't help here: keyring and
        // file-fallback storage aren't enumerable by prefix, so it only
        // reflects its own in-memory token cache — and since `provider_for`
        // builds a fresh provider per call, that cache is always empty. So
        // rather than ask providers to enumerate, list every *known*
        // environment name and let `Dispatcher::all_statuses` call `status`
        // on each; `status` does read real persisted storage, so a
        // "not logged in" result there is trustworthy in a way an empty
        // enumeration result is not.
        let listable = environments::listable()?;
        let mut envs: std::collections::BTreeSet<String> =
            listable.into_iter().map(|resolved| resolved.name).collect();
        match pat::registry_envs().await {
            Ok(pats) => envs.extend(pats),
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    "failed to load PAT registry while listing environments; continuing"
                );
            }
        }
        Ok(envs.into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PAT scopes are opaque and enforced entirely server-side (see
    /// `src/pat/guides/auth.md`); the CLI must never fabricate a scopes list
    /// for a PAT-backed credential, or `gddy auth status`/an eager-login
    /// planner built on it would report scopes the CLI has no actual
    /// visibility into.
    #[test]
    fn pat_credential_has_empty_scopes() {
        let entry = PatEntry {
            token: "gdapikeyabc123".to_owned(),
            name: "work".to_owned(),
        };
        let credential = pat_credential("prod", &entry);
        assert!(credential.scopes.is_empty());
    }

    #[test]
    fn built_in_environments_build_a_verifying_provider() {
        for env in ["prod", "ote"] {
            let resolved = environments::resolve_builtin(env).expect("built-in env resolves");
            assert!(build_provider(&resolved).is_ok(), "{env} must build");
        }
    }

    #[test]
    fn a_godaddy_api_host_is_recognized() {
        for (url, host) in [
            (
                "https://api.godaddy.com/v2/oauth2/authorize",
                "api.godaddy.com",
            ),
            (
                "https://api.ote-godaddy.com/v2/oauth2/authorize",
                "api.ote-godaddy.com",
            ),
            (
                "https://api.dev-godaddy.com/v2/oauth2/authorize",
                "api.dev-godaddy.com",
            ),
            (
                "https://api.test-godaddy.com/v2/oauth2/authorize",
                "api.test-godaddy.com",
            ),
        ] {
            assert_eq!(godaddy_api_host(url).as_deref(), Some(host), "{url}");
        }
    }

    #[test]
    fn an_address_that_is_not_a_godaddy_api_host_is_not_recognized() {
        for url in [
            "https://auth.example.test/authorize",
            "https://godaddy.com/v2/oauth2/authorize",
            "https://api.example.com/v2/oauth2/authorize",
            "https://api.notgodaddy.com/v2/oauth2/authorize",
            "http://api.godaddy.com/v2/oauth2/authorize",
            "https://api.godaddy.com:8443/v2/oauth2/authorize",
            "http://127.0.0.1:44181/v2/oauth2/authorize",
            "not a url",
            "",
        ] {
            assert_eq!(godaddy_api_host(url), None, "{url}");
        }
    }

    #[test]
    fn the_issuer_is_the_api_host_behind_oauth() {
        assert_eq!(
            issuer_for("api.ote-godaddy.com"),
            "https://oauth.api.ote-godaddy.com"
        );
    }

    #[test]
    fn the_same_host_shares_one_verifier() {
        let first = sign_in_verifier("api.test-godaddy.com").expect("verifier builds");
        let second = sign_in_verifier("api.test-godaddy.com").expect("verifier builds");
        assert!(Arc::ptr_eq(&first, &second));
    }

    /// The provider's settings as `Debug` prints them: the only view of which
    /// sign-in checks a provider was configured with.
    fn provider_settings(auth_url: &str) -> String {
        let mut env = environments::resolve_builtin("prod").expect("prod resolves");
        env.auth_url = auth_url.to_owned();
        format!("{:?}", build_provider(&env).expect("provider builds"))
    }

    #[test]
    fn a_godaddy_sign_in_requires_issuer_nonce_and_a_verified_id_token() {
        for (auth_url, issuer) in [
            (
                "https://api.godaddy.com/v2/oauth2/authorize",
                "https://oauth.api.godaddy.com",
            ),
            (
                "https://api.ote-godaddy.com/v2/oauth2/authorize",
                "https://oauth.api.ote-godaddy.com",
            ),
        ] {
            let settings = provider_settings(auth_url);
            assert!(
                settings.contains(&format!("expected_issuer: Some(\"{issuer}\")")),
                "{auth_url}: {settings}"
            );
            assert!(settings.contains("require_nonce: true"), "{auth_url}");
            assert!(settings.contains("verifier: Some("), "{auth_url}");
        }
    }

    #[test]
    fn a_local_sign_in_server_is_left_unchecked() {
        let settings = provider_settings("http://127.0.0.1:44181/v2/oauth2/authorize");
        assert!(settings.contains("expected_issuer: None"), "{settings}");
        assert!(settings.contains("require_nonce: false"), "{settings}");
        assert!(settings.contains("verifier: None"), "{settings}");
    }
}

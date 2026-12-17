//! GoDaddy Commerce Onboarding API client, limited to `createApplication`
//! (`POST /onboarding-applications`), the operation that creates a business and
//! its default store.
//!
//! The CLI calls it on the payments signup host
//! (`https://signup.payments.<env>/api/v1/commerce`), so the base URL passed to
//! [`client_with_builder`] includes the `/api/v1/commerce` prefix and the spec's
//! paths are relative to it.
//!
//! The contents of this crate are **generated** by `progenitor` at build
//! time from the vendored OpenAPI 3.0 spec. Run `cargo run -p
//! generate-api-catalog` at the workspace root to refresh the spec.
//! `BuildError`/`TransportObserver`/`set_transport_observer` are shared with
//! every other generated client crate — see `generated-client-support`.

/// progenitor-generated client + types. Exempt from the workspace's strict
/// style/rustdoc lints (it's machine-generated); the rest of the crate is not.
mod generated {
    #![allow(clippy::all)]
    #![allow(dead_code)]
    #![allow(unused_imports)]
    #![allow(rustdoc::all)]

    include!(concat!(env!("OUT_DIR"), "/codegen.rs"));
}

pub use generated::*;
pub use generated_client_support::{BuildError, TransportObserver, set_transport_observer};

/// Bridges generated requests/responses into the registered
/// [`TransportObserver`], if any. See `email-client`'s equivalent impl for why
/// this is the sanctioned extension point.
impl progenitor_client::ClientHooks<()> for Client {
    async fn pre<E>(
        &self,
        request: &mut reqwest::Request,
        _info: &progenitor_client::OperationInfo,
    ) -> Result<(), progenitor_client::Error<E>> {
        // Applications carry the applicant's name, email, phone and address,
        // so traces get the method, URL and headers only, never the body.
        generated_client_support::notify_request_metadata_only(request);
        Ok(())
    }

    async fn exec(
        &self,
        request: reqwest::Request,
        _info: &progenitor_client::OperationInfo,
    ) -> reqwest::Result<reqwest::Response> {
        // The response echoes the applicant's contact details, so traces get
        // status and headers only, never the body.
        generated_client_support::execute_and_observe_metadata_only(self.client(), request).await
    }
}

/// Builds a [`Client`] whose every request carries a pre-set `Authorization`
/// header and `x-request-id`.
///
/// `builder` carries the host application's shared transport policy
/// (user-agent, timeouts, default headers); `authorization` is the full header
/// value the API expects, e.g. `"Bearer <token>"`.
///
/// # Errors
///
/// [`BuildError`] if `base_url` is not HTTPS (plain HTTP is allowed only on a
/// loopback host), if a header value is invalid, or if the client cannot be
/// built.
pub fn client_with_builder(
    builder: reqwest::ClientBuilder,
    base_url: &str,
    authorization: &str,
    request_id: &str,
) -> Result<Client, BuildError> {
    generated_client_support::validate_base_url(base_url)?;
    let http = generated_client_support::build_authenticated_http_client(
        builder,
        authorization,
        request_id,
    )?;
    Ok(Client::new_with_client(base_url, http))
}

//! Generated GoDaddy Appointments API client (tenant + booking operations).
//!
//! The contents of this crate are **generated** by `progenitor` at build time
//! from the vendored OpenAPI 3.0 spec (`openapi/appointments.oas3.json`). Construct
//! [`Client`] with [`Client::new_with_client`] to supply a pre-authenticated
//! `reqwest::Client` (the CLI sets the `Authorization: Bearer <token>` header
//! itself) or use [`client_with_builder`]. The spec's paths are baked in as
//! `/v2/appointments/...` absolute paths, so callers pass a bare host `base_url`.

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
/// [`TransportObserver`], if any.
///
/// Appointments payloads can hold customer contact and participant data, so
/// this crate uses the metadata-only observer path (method/URL/status only).
impl progenitor_client::ClientHooks<()> for Client {
    async fn pre<E>(
        &self,
        request: &mut reqwest::Request,
        _info: &progenitor_client::OperationInfo,
    ) -> Result<(), progenitor_client::Error<E>> {
        // The vendored OpenAPI maps JSON Patch bodies to `application/json` so
        // progenitor can generate them; restore the wire content type the API
        // requires for PATCH.
        if request.method() == reqwest::Method::PATCH {
            request.headers_mut().insert(
                reqwest::header::CONTENT_TYPE,
                reqwest::header::HeaderValue::from_static("application/json-patch+json"),
            );
        }
        generated_client_support::notify_request_metadata_only(request);
        Ok(())
    }

    async fn exec(
        &self,
        request: reqwest::Request,
        _info: &progenitor_client::OperationInfo,
    ) -> reqwest::Result<reqwest::Response> {
        generated_client_support::execute_and_observe_metadata_only(self.client(), request).await
    }
}

/// Builds a [`Client`] whose every request carries a pre-set `Authorization`
/// header and `x-request-id`.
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

#[cfg(test)]
mod tests {
    use super::types::Tenant;

    /// Regression: OpenAPI 3.0 `$ref` + sibling `nullable` used to generate a
    /// non-`Option` `contact`, so create/list responses with `"contact": null`
    /// failed to decode.
    #[test]
    fn tenant_deserializes_null_contact_and_deleted_at() {
        let tenant: Tenant = serde_json::from_value(serde_json::json!({
            "id": "aba676ba-cc15-4d5a-9678-881fc71e71af",
            "contact": null,
            "status": "ACTIVE",
            "externalReferences": [],
            "createdAt": "2026-12-01T12:00:00Z",
            "updatedAt": "2026-12-01T12:00:00Z",
            "deletedAt": null,
            "etag": "\"1\""
        }))
        .expect("tenant with null contact/deletedAt should decode");
        assert!(tenant.contact.is_none());
        assert!(tenant.deleted_at.is_none());
    }

    #[test]
    fn contact_deserializes_email_with_null_phone() {
        let tenant: Tenant = serde_json::from_value(serde_json::json!({
            "id": "aba676ba-cc15-4d5a-9678-881fc71e71af",
            "contact": { "email": "reception@example.com", "phone": null },
            "status": "ACTIVE",
            "externalReferences": [],
            "createdAt": "2026-12-01T12:00:00Z",
            "updatedAt": "2026-12-01T12:00:00Z",
            "deletedAt": null,
            "etag": "\"1\""
        }))
        .expect("contact with null phone should decode");
        let contact = tenant.contact.expect("contact present");
        assert!(contact.email.is_some());
        assert!(contact.phone.is_none());
    }
}

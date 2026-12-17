//! Creating a sandbox store through the Commerce Onboarding API
//! (`onboarding-applications`), the service that provisions a business and its
//! default store.
//!
//! Only the sandbox path is used: `mock=true` makes Onboarding create a
//! `TEST_MERCHANT` business on the GoDaddy Payments mock processor, and no
//! products are requested. The applicant's GoDaddy customer id and email are not
//! sent: Onboarding takes them from the caller's token, so the new store belongs
//! to whoever is signed in.

use cli_engine::{CliCoreError, CommandContext, Result};
use onboarding_client::{
    Client, Error, client_with_builder,
    types::{
        Address, Application, ApplicationIntent, Company, CountryCode, Individual, IndividualType,
    },
};
use uuid::Uuid;

use crate::{environments, error::GddyError, http, scopes::COMMERCE_ONBOARDING_APPLICATION_WRITE};

const SYSTEM: &str = "commerce";

/// Path under the payments signup host that the Onboarding API is served from.
const API_PREFIX: &str = "/api/v1/commerce";

/// What Onboarding reports about a sandbox store it created.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CreatedStore {
    pub(crate) store_id: String,
    pub(crate) application_id: Option<String>,
}

/// An Onboarding client for the active environment, authenticated with a token
/// that carries the onboarding write scope.
pub(crate) async fn make_client(ctx: &CommandContext) -> Result<Client> {
    http::ensure_generated_client_transport_observer_registered();
    let required = vec![COMMERCE_ONBOARDING_APPLICATION_WRITE.to_owned()];
    let token = ctx.credential_with_scopes(&required).await?.token;
    let host = environments::resolve(&ctx.middleware.env)?.payments_signup_url;
    let base_url = format!("{}{API_PREFIX}", host.trim_end_matches('/'));
    client_with_builder(
        http::api_client_builder(),
        &base_url,
        &format!("Bearer {token}"),
        &Uuid::new_v4().to_string(),
    )
    .map_err(|error| {
        GddyError::config(format!(
            "failed to construct the Onboarding client: {error}"
        ))
        .with_system(SYSTEM)
        .into_cli_error()
    })
}

/// The `CREATE_BUSINESS` application for a sandbox store named `name` in the
/// market `country_code`.
fn sandbox_application(name: &str, country_code: &str) -> Application {
    Application {
        intent: Some(ApplicationIntent::CreateBusiness),
        individuals: vec![Individual {
            type_: Some(IndividualType::Applicant),
            ..Individual::default()
        }],
        company: Some(Company {
            dba: Some(name.to_owned()),
            address: Some(Address {
                country_code: Some(CountryCode(country_code.to_owned())),
                ..Address::default()
            }),
            ..Company::default()
        }),
        ..Application::default()
    }
}

/// Creates a sandbox (`mock=true`) business with one store for the caller and
/// returns the new store's id.
///
/// # Errors
///
/// An auth error with a sign-in fix on 401/403, a network error if Onboarding
/// cannot be reached, and an unexpected error if it answers without a store id.
pub(crate) async fn create_sandbox_store(
    client: &Client,
    name: &str,
    country_code: &str,
) -> Result<CreatedStore> {
    let response = client
        .create_application()
        .mock(true)
        .onboard(true)
        .body(sandbox_application(name, country_code))
        .send()
        .await;
    match response {
        Ok(application) => created_store(application.into_inner()),
        Err(Error::UnexpectedResponse(response)) => Err(http_error(response.status().as_u16())),
        Err(Error::CommunicationError(error)) => Err(GddyError::network(error.to_string())
            .with_system(SYSTEM)
            .into_cli_error()),
        Err(error) => Err(GddyError::unexpected(format!(
            "the store could not be created: {error}"
        ))
        .with_system(SYSTEM)
        .into_cli_error()),
    }
}

/// The store Onboarding created, or an error naming the application when it
/// answered without one.
fn created_store(application: Application) -> Result<CreatedStore> {
    let store_id = application
        .metadata
        .as_ref()
        .and_then(|metadata| metadata.store_id.clone())
        .filter(|id| !id.trim().is_empty());
    match store_id {
        Some(store_id) => Ok(CreatedStore {
            store_id,
            application_id: application.id,
        }),
        None => Err(GddyError::unexpected(format!(
            "Onboarding answered without a store id (application {})",
            application.id.as_deref().unwrap_or("unknown"),
        ))
        .with_system(SYSTEM)
        .into_cli_error()),
    }
}

/// Maps a failed create to a coded error. The response body is never put in the
/// error: an onboarding application carries the applicant's contact details.
fn http_error(status: u16) -> CliCoreError {
    if (200..300).contains(&status) {
        return GddyError::unexpected(format!(
            "Onboarding answered HTTP {status} in a form this CLI could not read; the store may \
             have been created"
        ))
        .with_system(SYSTEM)
        .into_cli_error();
    }
    let error = GddyError::from_status(
        status,
        format!("Onboarding refused to create the store (HTTP {status})"),
        SYSTEM,
    );
    match status {
        401 | 403 => error.with_fix("Sign in again, then retry: gddy auth login"),
        _ => error,
    }
    .into_cli_error()
}

#[cfg(test)]
mod tests {
    use httpmock::prelude::*;
    use serde_json::json;

    use super::*;

    fn client_for(server: &MockServer) -> Client {
        client_with_builder(
            reqwest::Client::builder(),
            &format!("{}{API_PREFIX}", server.base_url()),
            "Bearer tok",
            "req-1",
        )
        .expect("build client")
    }

    #[tokio::test]
    async fn posts_a_mock_create_business_application() {
        let server = MockServer::start_async().await;
        let mock = server
            .mock_async(|when, then| {
                when.method(POST)
                    .path("/api/v1/commerce/onboarding-applications")
                    .query_param("mock", "true")
                    .query_param("onboard", "true")
                    .header("authorization", "Bearer tok")
                    .json_body(json!({
                        "intent": "CREATE_BUSINESS",
                        "individuals": [{ "type": "APPLICANT" }],
                        "company": { "dba": "Test store", "address": { "countryCode": "US" } },
                    }));
                then.status(201).json_body(json!({
                    "id": "urn:app:abc",
                    "intent": "CREATE_BUSINESS",
                    "metadata": { "storeId": "store-1", "businessId": "biz-1" },
                }));
            })
            .await;

        let store = create_sandbox_store(&client_for(&server), "Test store", "US")
            .await
            .expect("create succeeds");

        mock.assert_async().await;
        assert_eq!(
            store,
            CreatedStore {
                store_id: "store-1".to_owned(),
                application_id: Some("urn:app:abc".to_owned()),
            }
        );
    }

    /// The service answers a completed create with 200, not the documented 201.
    #[tokio::test]
    async fn a_200_answer_is_a_created_store() {
        let server = MockServer::start_async().await;
        server
            .mock_async(|when, then| {
                when.method(POST);
                then.status(200).json_body(json!({
                    "id": "urn:app:abc",
                    "status": "COMPLETED",
                    "metadata": { "storeId": "store-1" },
                }));
            })
            .await;

        let store = create_sandbox_store(&client_for(&server), "Test store", "US")
            .await
            .expect("200 is a success");
        assert_eq!(store.store_id, "store-1");
    }

    #[tokio::test]
    async fn an_answer_without_a_store_id_names_the_application() {
        let server = MockServer::start_async().await;
        server
            .mock_async(|when, then| {
                when.method(POST);
                then.status(201)
                    .json_body(json!({ "id": "urn:app:abc", "metadata": {} }));
            })
            .await;

        let error = create_sandbox_store(&client_for(&server), "Test store", "US")
            .await
            .expect_err("no store id");
        assert!(error.to_string().contains("urn:app:abc"), "{error}");
    }

    #[tokio::test]
    async fn a_forbidden_answer_suggests_signing_in_again_without_the_body() {
        let server = MockServer::start_async().await;
        server
            .mock_async(|when, then| {
                when.method(POST);
                then.status(403)
                    .json_body(json!({ "message": "applicant jane@example.test" }));
            })
            .await;

        let error = create_sandbox_store(&client_for(&server), "Test store", "US")
            .await
            .expect_err("403 is an error");
        let envelope = cli_engine::build_error_envelope(&error, SYSTEM);
        assert!(
            envelope
                .fix
                .as_deref()
                .is_some_and(|fix| fix.contains("gddy auth login")),
            "{envelope:?}"
        );
        assert!(!format!("{envelope:?}").contains("jane@example.test"));
    }
}

//! Client for the Commerce Onboarding API (`onboarding-applications`), the
//! service that provisions a business and its default store.
//!
//! Only the sandbox path is wrapped: `mock=true` makes Onboarding create a
//! `TEST_MERCHANT` business on the GoDaddy Payments mock processor, and
//! `products: []` requests no live payments product. The applicant's GoDaddy
//! customer ID and email are not sent: Onboarding takes them from the caller's
//! token, so the new store belongs to whoever is signed in.

use reqwest::Client;
use serde_json::{Value, json};

use crate::http::make_http_client;

const APPLICATIONS_PATH: &str = "/api/v1/commerce/onboarding-applications";

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("HTTP error {status}: {body}")]
    Http { status: u16, body: String },
    #[error("network error: {0}")]
    Network(#[from] reqwest::Error),
}

impl From<ClientError> for crate::error::GddyError {
    fn from(value: ClientError) -> Self {
        match value {
            ClientError::Http { status, body } => Self::from_http(status, body, "commerce"),
            ClientError::Network(e) => {
                Self::network(format!("network error: {e}")).with_system("commerce")
            }
        }
    }
}

pub struct OnboardingClient {
    client: Client,
    base_url: String,
    token: String,
}

impl OnboardingClient {
    pub fn new(base_url: impl Into<String>, token: impl Into<String>) -> Self {
        Self {
            client: make_http_client(),
            base_url: base_url.into(),
            token: token.into(),
        }
    }

    /// Creates a sandbox (`mock=true`) business with one store for the caller,
    /// and returns the onboarding application Onboarding responds with.
    pub async fn create_test_business(
        &self,
        name: &str,
        country_code: &str,
    ) -> Result<Value, ClientError> {
        let body = json!({
            "intent": "CREATE_BUSINESS",
            "individuals": [{ "type": "APPLICANT" }],
            "company": { "dba": name, "address": { "countryCode": country_code } },
            "products": [],
        });
        let request = self
            .client
            .post(format!("{}{APPLICATIONS_PATH}", self.base_url))
            .query(&[("mock", "true"), ("onboard", "true")])
            .bearer_auth(&self.token)
            .json(&body)
            .build()?;
        cli_engine::transport::debug_log_reqwest_request(&request);
        let resp = self.client.execute(request).await?;

        let status = resp.status();
        let headers = resp.headers().clone();
        let bytes = resp.bytes().await?;
        cli_engine::transport::debug_log_reqwest_response(
            status,
            &headers,
            b"<redacted: onboarding application, carries the applicant's contact details>",
        );

        let status = status.as_u16();
        if !(200..300).contains(&status) {
            return Err(ClientError::Http {
                status,
                body: String::from_utf8_lossy(&bytes).into_owned(),
            });
        }
        serde_json::from_slice(&bytes).map_err(|e| ClientError::Http {
            status,
            body: format!(
                "invalid JSON response: {e} (body: {})",
                String::from_utf8_lossy(&bytes)
            ),
        })
    }
}

#[cfg(test)]
mod tests {
    use httpmock::prelude::*;
    use serde_json::json;

    use super::*;

    #[tokio::test]
    async fn create_test_business_posts_a_mock_create_business_application() {
        let server = MockServer::start_async().await;
        let mock = server
            .mock_async(|when, then| {
                when.method(POST)
                    .path("/api/v1/commerce/onboarding-applications")
                    .query_param("mock", "true")
                    .query_param("onboard", "true")
                    .header("authorization", "Bearer test-token")
                    .json_body(json!({
                        "intent": "CREATE_BUSINESS",
                        "individuals": [{ "type": "APPLICANT" }],
                        "company": { "dba": "Test store", "address": { "countryCode": "US" } },
                        "products": [],
                    }));
                then.status(200).json_body(json!({
                    "id": "urn:app:abc",
                    "status": "COMPLETED",
                    "metadata": { "storeId": "store-1", "businessId": "biz-1" },
                }));
            })
            .await;

        let application = OnboardingClient::new(server.base_url(), "test-token")
            .create_test_business("Test store", "US")
            .await
            .expect("create succeeds");

        mock.assert_async().await;
        assert_eq!(application["metadata"]["storeId"], "store-1");
    }

    #[tokio::test]
    async fn create_test_business_surfaces_the_error_body() {
        let server = MockServer::start_async().await;
        server
            .mock_async(|when, then| {
                when.method(POST)
                    .path("/api/v1/commerce/onboarding-applications");
                then.status(400)
                    .json_body(json!({ "message": "Incorrect customer id format" }));
            })
            .await;

        let err = OnboardingClient::new(server.base_url(), "test-token")
            .create_test_business("Test store", "US")
            .await
            .expect_err("400 is an error");

        let ClientError::Http { status, body } = err else {
            unreachable!("expected an HTTP error");
        };
        assert_eq!(status, 400);
        assert!(body.contains("Incorrect customer id format"), "{body}");
    }
}

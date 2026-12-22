//! The renewal requests as the API receives them: built by the same code the
//! commands use, sent through the generated client to a mock server. These
//! check the parts a real server would reject (path, header, body shape), which
//! the unit tests on the helpers can't.

use std::num::NonZeroU64;

use chrono::TimeZone;
use httpmock::prelude::*;
use serde_json::json;

use domains_client::types;

use super::cache::CachedRenewalQuote;
use super::purchase::renewal_request;

const TOKEN: &str = "7f3a2b1c-9d8e-4012-a5b6-c1d2e3f4a5b6";

fn client_for(server: &MockServer) -> domains_client::Client {
    domains_client::client_with_builder(
        reqwest::Client::builder(),
        &server.base_url(),
        "Bearer tok",
        "req-1",
    )
    .expect("build client")
}

fn cached() -> CachedRenewalQuote {
    CachedRenewalQuote {
        domain: "example.com".to_owned(),
        period: 2,
        price: Some("45.98".to_owned()),
        currency: Some("USD".to_owned()),
        current_expires_at: None,
        new_expires_at: None,
        expires_at: None,
        idempotency_key: "idem-1".to_owned(),
    }
}

#[tokio::test]
async fn quote_posts_the_domain_and_period() {
    let server = MockServer::start_async().await;
    let mock = server
        .mock_async(|when, then| {
            when.method(POST)
                .path("/v3/domains/renewal-quotes")
                .json_body(json!({"domain": "example.com", "period": 2}));
            then.status(200).json_body(json!({
                "domain": "example.com",
                "period": 2,
                "price": {"currencyCode": "USD", "value": 4598},
                "currentExpiresAt": "2027-03-15T00:00:00Z",
                "resolvedNewExpiresAt": "2029-03-15T00:00:00Z",
                "quoteToken": TOKEN,
                "expiresAt": "2026-09-01T14:10:00Z",
                "irreversible": true
            }));
        })
        .await;

    let quote = client_for(&server)
        .quote_renewal()
        .body(types::QuoteRenewalBody {
            domain: "example.com".to_owned(),
            period: NonZeroU64::new(2).expect("nonzero"),
        })
        .send()
        .await
        .expect("quote")
        .into_inner();

    mock.assert_async().await;
    assert_eq!(quote.quote_token.expect("token").to_string(), TOKEN);
    assert_eq!(
        quote
            .resolved_new_expires_at
            .expect("new expiry")
            .to_string(),
        "2029-03-15T00:00:00Z"
    );
}

#[tokio::test]
async fn renewal_sends_the_token_consent_and_idempotency_key() {
    let now = chrono::Utc
        .with_ymd_and_hms(2026, 9, 1, 14, 2, 0)
        .single()
        .expect("valid instant");
    let server = MockServer::start_async().await;
    let mock = server
        .mock_async(|when, then| {
            when.method(POST)
                .path("/v3/domains/renewals")
                .header("Idempotency-Key", "idem-1")
                // Exact body: nothing the server fills in (price, status, ids)
                // and no `agreedBy`, which the server derives from the login.
                .json_body(json!({
                    "domain": "example.com",
                    "period": 2,
                    "quoteToken": TOKEN,
                    "consent": {"agreedAt": "2026-09-01T14:02:00Z"}
                }));
            then.status(202).json_body(json!({
                "renewalId": "4b2f9e1a-8c7d-4a3b-b2d1-e3f4a5b6c7d8",
                "domain": "example.com",
                "period": 2,
                "consent": {
                    "agreedAt": "2026-09-01T14:02:00Z",
                    "agreedBy": {"type": "DIRECT", "principal": "550e8400-e29b-41d4-a716-446655440000"}
                },
                "status": "CONFIRMED",
                "operationId": "9f1c2e7a-4b3d-4e8f-a1c2-3d4e5f6a7b8c"
            }));
        })
        .await;

    let quote = cached();
    let accepted = client_for(&server)
        .renew_domain()
        .idempotency_key(quote.idempotency_key.clone())
        .body(renewal_request(
            &quote,
            TOKEN,
            NonZeroU64::new(quote.period).expect("nonzero"),
            now,
        ))
        .send()
        .await
        .expect("renew")
        .into_inner();

    mock.assert_async().await;
    assert_eq!(accepted.status.expect("status").to_string(), "CONFIRMED");
    assert_eq!(
        accepted.operation_id.expect("operation id").to_string(),
        "9f1c2e7a-4b3d-4e8f-a1c2-3d4e5f6a7b8c"
    );
}

use std::cell::Cell;

use super::*;
use crate::error::codes;
use cli_engine::{CliCoreError, build_error_envelope};
use httpmock::{HttpMockRequest, prelude::*};
use reqwest::Client as ReqwestClient;
use serde_json::{from_slice, json};

const STORE_ID: &str = "6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b";
const VARIANT_ID: &str = "0c3b1a52-77de-4c0e-8f6b-1d2a9e4f5b60";
const PRICE_ID: &str = "7a1b2c3d-0000-4000-8000-000000000001";

fn client_for(server: &MockServer) -> CatalogClient {
    CatalogClient::new(
        ReqwestClient::builder(),
        &server.base_url(),
        "tok",
        STORE_ID,
        "ote",
    )
    .expect("build client")
}

fn args(variant_id: &str) -> RemoveArgs {
    RemoveArgs {
        store: StoreIdArg { store_id: None },
        variant_id: variant_id.to_owned(),
    }
}

fn operation(request: &HttpMockRequest) -> Option<String> {
    from_slice::<Value>(request.body_ref())
        .ok()?
        .get("operationName")?
        .as_str()
        .map(str::to_owned)
}

fn variable(request: &HttpMockRequest, pointer: &str) -> Option<Value> {
    from_slice::<Value>(request.body_ref())
        .ok()?
        .pointer(&format!("/variables/{pointer}"))
        .cloned()
}

fn code_of(error: &CliCoreError) -> String {
    build_error_envelope(error, "commerce")
        .error
        .map(|e| e.code)
        .unwrap_or_default()
}

async fn run(server: &MockServer, given: &RemoveArgs, dry_run: bool) -> Result<CommandResult> {
    remove(given, "ote", dry_run, || {
        let client = client_for(server);
        async move { Ok(client) }
    })
    .await
}

async fn has_price(server: &MockServer, currency: &'static str) {
    server
        .mock_async(move |when, then| {
            when.method(POST)
                .is_true(|request| operation(request).as_deref() == Some("PriceFind"));
            then.status(200)
                .json_body(json!({ "data": { "skuPrices": { "edges": [
                { "node": {
                    "id": PRICE_ID,
                    "value": { "currencyCode": currency, "value": 1500.0 },
                    "compareAtValue": { "currencyCode": currency, "value": 1999.0 },
                    "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-02T00:00:00Z"
                } }
            ] } } }));
        })
        .await;
}

/// The variant's price is found, then removed by its id from the variant.
#[tokio::test]
async fn the_price_in_the_currency_is_removed_by_its_id() {
    let server = MockServer::start_async().await;
    has_price(&server, "GBP").await;
    let removal = server
        .mock_async(|when, then| {
            when.method(POST).is_true(|request| {
                operation(request).as_deref() == Some("PriceRemove")
                    && variable(request, "id") == Some(json!(VARIANT_ID))
                    && variable(request, "input") == Some(json!({ "priceIds": [PRICE_ID] }))
            });
            then.status(200)
                .json_body(json!({ "data": { "removePricesFromSku": { "id": VARIANT_ID } } }));
        })
        .await;

    let result = run(&server, &args(VARIANT_ID), false)
        .await
        .expect("removed");

    removal.assert_async().await;
    assert_eq!(result.data["action"], "removed");
    assert_eq!(result.data["currency"], "GBP");
    assert_eq!(result.data["price"], "15.00");
    assert_eq!(result.data["compareAtPrice"], "19.99");
}

/// A variant with no price is a not-found error that points at `price set`, and
/// removes nothing.
#[tokio::test]
async fn a_variant_with_no_price_is_not_found() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(POST)
                .is_true(|request| operation(request).as_deref() == Some("PriceFind"));
            then.status(200)
                .json_body(json!({ "data": { "skuPrices": { "edges": [] } } }));
        })
        .await;
    server
        .mock_async(|when, then| {
            when.method(POST)
                .is_true(|request| operation(request).as_deref() == Some("Variant"));
            then.status(200).json_body(json!({ "data": { "sku": {
                "id": VARIANT_ID, "name": "m", "label": "M", "code": "M", "status": "ACTIVE",
                "description": null, "weight": null, "unitOfWeight": null,
                "disableShipping": null, "createdAt": "2026-01-01T00:00:00Z",
                "updatedAt": "2026-01-01T00:00:00Z", "archivedAt": null, "skuGroup": null
            } } }));
        })
        .await;
    let removal = server
        .mock_async(|when, then| {
            when.method(POST)
                .is_true(|request| operation(request).as_deref() == Some("PriceRemove"));
            then.status(500);
        })
        .await;

    let error = run(&server, &args(VARIANT_ID), false)
        .await
        .expect_err("not found");

    assert_eq!(code_of(&error), codes::NOT_FOUND);
    let envelope = build_error_envelope(&error, "commerce");
    assert!(envelope.fix.unwrap_or_default().contains("price set"));
    assert_eq!(removal.calls_async().await, 0);
}

/// A variant the store does not have is named as that, not as a missing price.
#[tokio::test]
async fn a_variant_that_is_not_there_is_not_found() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(POST)
                .is_true(|request| operation(request).as_deref() == Some("PriceFind"));
            then.status(200)
                .json_body(json!({ "data": { "skuPrices": { "edges": [] } } }));
        })
        .await;
    server
        .mock_async(|when, then| {
            when.method(POST)
                .is_true(|request| operation(request).as_deref() == Some("Variant"));
            then.status(200)
                .json_body(json!({ "data": { "sku": null } }));
        })
        .await;

    let error = run(&server, &args(VARIANT_ID), false)
        .await
        .expect_err("not found");

    assert_eq!(code_of(&error), codes::NOT_FOUND);
    let envelope = build_error_envelope(&error, "commerce");
    assert!(
        envelope
            .error
            .map(|e| e.message)
            .unwrap_or_default()
            .contains("no variant")
    );
}

/// `--dry-run` finds the price and says what would be removed, and removes nothing.
#[tokio::test]
async fn a_dry_run_names_the_price_and_removes_nothing() {
    let server = MockServer::start_async().await;
    has_price(&server, "USD").await;
    let removal = server
        .mock_async(|when, then| {
            when.method(POST)
                .is_true(|request| operation(request).as_deref() == Some("PriceRemove"));
            then.status(500);
        })
        .await;

    let result = run(&server, &args(VARIANT_ID), true)
        .await
        .expect("preview");

    assert_eq!(removal.calls_async().await, 0);
    assert!(result.metadata.dry_run, "marked as a preview");
    assert_eq!(result.data["action"], "dry-run: would remove price");
    assert_eq!(result.data["id"], PRICE_ID);
}

#[tokio::test]
async fn a_malformed_variant_id_never_reaches_the_api() {
    let connected = Cell::new(false);

    let error = remove(&args("nope"), "ote", false, || {
        connected.set(true);
        async { Err(GddyError::config("unreachable").into_cli_error()) }
    })
    .await
    .expect_err("refused");

    assert_eq!(code_of(&error), codes::VALIDATION_ERROR);
    assert!(!connected.get());
}

/// An edge without a price in it is not "no price", so nothing is said to be
/// missing and nothing is removed.
#[tokio::test]
async fn an_edge_without_a_price_is_not_read_as_no_price() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(POST)
                .is_true(|request| operation(request).as_deref() == Some("PriceFind"));
            then.status(200)
                .json_body(json!({ "data": { "skuPrices": { "edges": [{ "node": null }] } } }));
        })
        .await;

    let error = run(&server, &args(VARIANT_ID), false)
        .await
        .expect_err("unusable");

    assert_eq!(code_of(&error), codes::UNEXPECTED_ERROR);
}

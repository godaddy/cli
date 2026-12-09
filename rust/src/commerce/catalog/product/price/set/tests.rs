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

/// A price as the API answers with it, in minor units.
fn price(currency: &str, value: f64, compare_at: Option<f64>) -> Value {
    json!({
        "id": PRICE_ID,
        "value": { "currencyCode": currency, "value": value },
        "compareAtValue": compare_at.map(|v| json!({ "currencyCode": currency, "value": v })),
        "createdAt": "2026-01-01T00:00:00Z",
        "updatedAt": "2026-01-02T00:00:00Z"
    })
}

/// A price whose compare-at amount is in another currency than the price, as the
/// API can leave it after a change of currency.
fn price_with_stale_compare_at(
    currency: &str,
    value: f64,
    compare_currency: &str,
    compare: f64,
) -> Value {
    json!({
        "id": PRICE_ID,
        "value": { "currencyCode": currency, "value": value },
        "compareAtValue": { "currencyCode": compare_currency, "value": compare },
        "createdAt": "2026-01-01T00:00:00Z",
        "updatedAt": "2026-01-02T00:00:00Z"
    })
}

fn found(node: Option<Value>) -> Value {
    json!({ "data": { "skuPrices": { "edges": node.map(|n| vec![json!({ "node": n })]).unwrap_or_default() } } })
}

fn args(amount: &str, currency: &str) -> SetArgs {
    SetArgs {
        store: StoreIdArg { store_id: None },
        variant_id: VARIANT_ID.to_owned(),
        amount: amount.to_owned(),
        currency: currency.to_owned(),
        compare_at: None,
        clear_compare_at: false,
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

fn text_of(error: &CliCoreError) -> String {
    let envelope = build_error_envelope(error, "commerce");
    format!(
        "{} {}",
        envelope.error.map(|e| e.message).unwrap_or_default(),
        envelope.fix.unwrap_or_default()
    )
}

fn code_of(error: &CliCoreError) -> String {
    build_error_envelope(error, "commerce")
        .error
        .map(|e| e.code)
        .unwrap_or_default()
}

async fn run(server: &MockServer, given: &SetArgs, dry_run: bool) -> Result<CommandResult> {
    set(given, "ote", dry_run, || {
        let client = client_for(server);
        async move { Ok(client) }
    })
    .await
}

/// Answers the lookup of the variant's price in the currency with `existing`.
async fn lookup(server: &MockServer, existing: Option<Value>) -> httpmock::Mock<'_> {
    server
        .mock_async(move |when, then| {
            when.method(POST)
                .is_true(|request| operation(request).as_deref() == Some("PriceFind"));
            then.status(200).json_body(found(existing.clone()));
        })
        .await
}

/// A variant with no price in the currency is given one: the amount goes as minor
/// units, in the currency, for this variant.
#[tokio::test]
async fn a_variant_with_no_price_in_the_currency_is_given_one() {
    let server = MockServer::start_async().await;
    let find = lookup(&server, None).await;
    let create = server
        .mock_async(|when, then| {
            when.method(POST).is_true(|request| {
                operation(request).as_deref() == Some("PriceCreate")
                    && variable(request, "input")
                        == Some(json!({
                            "skuId": VARIANT_ID,
                            "value": { "currencyCode": "USD", "value": 1999.0 }
                        }))
            });
            then.status(200)
                .json_body(json!({ "data": { "createSkuPrice": price("USD", 1999.0, None) } }));
        })
        .await;

    let result = run(&server, &args("19.99", "USD"), false)
        .await
        .expect("set");

    find.assert_async().await;
    create.assert_async().await;
    assert_eq!(result.data["action"], "created");
    assert_eq!(result.data["price"], "19.99");
    assert_eq!(result.data["currency"], "USD");
    assert_eq!(result.data["onSale"], false);
    assert_eq!(result.data["compareAtPrice"], Value::Null);
}

/// A price and a compare-at price set together are read back as the price and the
/// sale price they were given as.
#[tokio::test]
async fn a_price_and_a_compare_at_price_are_set_together_and_read_back() {
    let server = MockServer::start_async().await;
    lookup(&server, None).await;
    let create = server
        .mock_async(|when, then| {
            when.method(POST).is_true(|request| {
                operation(request).as_deref() == Some("PriceCreate")
                    && variable(request, "input")
                        == Some(json!({
                            "skuId": VARIANT_ID,
                            "value": { "currencyCode": "USD", "value": 1500.0 },
                            "compareAtValue": { "currencyCode": "USD", "value": 1999.0 }
                        }))
            });
            then.status(200).json_body(
                json!({ "data": { "createSkuPrice": price("USD", 1500.0, Some(1999.0)) } }),
            );
        })
        .await;
    let mut given = args("15", "USD");
    given.compare_at = Some("19.99".to_owned());

    let result = run(&server, &given, false).await.expect("set");

    create.assert_async().await;
    assert_eq!(result.data["price"], "15.00");
    assert_eq!(result.data["compareAtPrice"], "19.99");
    assert_eq!(result.data["onSale"], true);
}

/// A currency other than the variant's price is in changes the one price in place, by its id, to the
/// new currency and amount. It is not added beside the first.
#[tokio::test]
async fn another_currency_updates_the_one_price_in_place() {
    let server = MockServer::start_async().await;
    lookup(&server, Some(price("USD", 2495.0, None))).await;
    let update = server
        .mock_async(|when, then| {
            when.method(POST).is_true(|request| {
                operation(request).as_deref() == Some("PriceUpdate")
                    && variable(request, "id") == Some(json!(PRICE_ID))
                    && variable(request, "input")
                        == Some(json!({ "value": { "currencyCode": "CAD", "value": 2517.0 } }))
            });
            then.status(200)
                .json_body(json!({ "data": { "updateSkuPrice": price("CAD", 2517.0, None) } }));
        })
        .await;
    let create = server
        .mock_async(|when, then| {
            when.method(POST)
                .is_true(|request| operation(request).as_deref() == Some("PriceCreate"));
            then.status(500);
        })
        .await;
    let given = args("25.17", "CAD");

    let result = run(&server, &given, false).await.expect("set");

    update.assert_async().await;
    assert_eq!(create.calls_async().await, 0);
    assert_eq!(result.data["action"], "updated");
    assert_eq!(result.data["currency"], "CAD");
    assert_eq!(result.data["price"], "25.17");
}

/// A compare-at price is an amount in the old currency, so changing the currency
/// ends the sale, with the compare-at price written
/// as `null` in the query itself, since a `null` variable is left out.
#[tokio::test]
async fn changing_the_currency_ends_the_sale() {
    let server = MockServer::start_async().await;
    lookup(&server, Some(price("USD", 1500.0, Some(1999.0)))).await;
    let update = server
        .mock_async(|when, then| {
            when.method(POST).is_true(|request| {
                operation(request).as_deref() == Some("PriceClearCompareAt")
                    && variable(request, "id") == Some(json!(PRICE_ID))
                    && variable(request, "value")
                        == Some(json!({ "currencyCode": "CAD", "value": 1500.0 }))
                    && from_slice::<Value>(request.body_ref()).is_ok_and(|body| {
                        body["query"]
                            .as_str()
                            .is_some_and(|q| q.contains("compareAtValue: null"))
                    })
            });
            then.status(200)
                .json_body(json!({ "data": { "updateSkuPrice": price("CAD", 1500.0, None) } }));
        })
        .await;
    let given = args("15", "CAD");

    let result = run(&server, &given, false).await.expect("set");

    update.assert_async().await;
    assert_eq!(result.data["onSale"], false);
    assert_eq!(result.data["compareAtPrice"], Value::Null);
}

/// A dry run says the currency would change, and from what.
#[tokio::test]
async fn a_dry_run_says_the_currency_would_change() {
    let server = MockServer::start_async().await;
    lookup(&server, Some(price("USD", 2495.0, None))).await;
    let given = args("25.17", "CAD");

    let result = run(&server, &given, true).await.expect("preview");

    assert_eq!(result.data["changesCurrencyFrom"], "USD");
    assert_eq!(result.data["currency"], "CAD");
}

/// A variant that has a price in the currency has it changed in place, by its id,
/// and the compare-at price it has is left alone when none was given.
#[tokio::test]
async fn an_existing_price_is_updated_and_its_compare_at_price_is_kept() {
    let server = MockServer::start_async().await;
    lookup(&server, Some(price("USD", 1999.0, Some(2999.0)))).await;
    let update = server
        .mock_async(|when, then| {
            when.method(POST).is_true(|request| {
                operation(request).as_deref() == Some("PriceUpdate")
                    && variable(request, "id") == Some(json!(PRICE_ID))
                    && variable(request, "input")
                        == Some(json!({ "value": { "currencyCode": "USD", "value": 2499.0 } }))
            });
            then.status(200).json_body(
                json!({ "data": { "updateSkuPrice": price("USD", 2499.0, Some(2999.0)) } }),
            );
        })
        .await;
    let create = server
        .mock_async(|when, then| {
            when.method(POST)
                .is_true(|request| operation(request).as_deref() == Some("PriceCreate"));
            then.status(500);
        })
        .await;

    let result = run(&server, &args("24.99", "USD"), false)
        .await
        .expect("set");

    update.assert_async().await;
    assert_eq!(create.calls_async().await, 0);
    assert_eq!(result.data["action"], "updated");
    assert_eq!(result.data["price"], "24.99");
    assert_eq!(result.data["compareAtPrice"], "29.99");
    assert_eq!(result.data["onSale"], true);
}

/// A new compare-at price on an existing price is sent with the amount.
#[tokio::test]
async fn a_compare_at_price_is_added_to_an_existing_price() {
    let server = MockServer::start_async().await;
    lookup(&server, Some(price("USD", 1999.0, None))).await;
    let update = server
        .mock_async(|when, then| {
            when.method(POST).is_true(|request| {
                operation(request).as_deref() == Some("PriceUpdate")
                    && variable(request, "input")
                        == Some(json!({
                            "value": { "currencyCode": "USD", "value": 1999.0 },
                            "compareAtValue": { "currencyCode": "USD", "value": 2999.0 }
                        }))
            });
            then.status(200).json_body(
                json!({ "data": { "updateSkuPrice": price("USD", 1999.0, Some(2999.0)) } }),
            );
        })
        .await;
    let mut given = args("19.99", "USD");
    given.compare_at = Some("29.99".to_owned());

    let result = run(&server, &given, false).await.expect("set");

    update.assert_async().await;
    assert_eq!(result.data["onSale"], true);
}

/// `--clear-compare-at` ends a sale with a compare-at price of `null`, which the
/// API stores as none. It is written in the query, since a `null` variable is
/// left out of a request.
#[tokio::test]
async fn clearing_the_compare_at_price_ends_the_sale() {
    let server = MockServer::start_async().await;
    lookup(&server, Some(price("USD", 1500.0, Some(1999.0)))).await;
    let update = server
        .mock_async(|when, then| {
            when.method(POST).is_true(|request| {
                operation(request).as_deref() == Some("PriceClearCompareAt")
                    && variable(request, "value")
                        == Some(json!({ "currencyCode": "USD", "value": 1500.0 }))
            });
            then.status(200)
                .json_body(json!({ "data": { "updateSkuPrice": price("USD", 1500.0, None) } }));
        })
        .await;
    let mut given = args("15", "USD");
    given.clear_compare_at = true;

    let result = run(&server, &given, false).await.expect("set");

    update.assert_async().await;
    assert_eq!(result.data["onSale"], false);
    assert_eq!(result.data["compareAtPrice"], Value::Null);
}

/// Clearing a compare-at price that is not there changes nothing about the
/// compare-at price, and the price is still set.
#[tokio::test]
async fn clearing_a_compare_at_price_that_is_not_there_still_sets_the_price() {
    let server = MockServer::start_async().await;
    lookup(&server, Some(price("USD", 1999.0, None))).await;
    let update = server
        .mock_async(|when, then| {
            when.method(POST).is_true(|request| {
                operation(request).as_deref() == Some("PriceUpdate")
                    && variable(request, "input")
                        == Some(json!({ "value": { "currencyCode": "USD", "value": 2000.0 } }))
            });
            then.status(200)
                .json_body(json!({ "data": { "updateSkuPrice": price("USD", 2000.0, None) } }));
        })
        .await;
    let mut given = args("20", "USD");
    given.clear_compare_at = true;

    run(&server, &given, false).await.expect("set");

    update.assert_async().await;
}

/// A value with more decimal places than the currency has is refused, and nothing
/// is requested: not the lookup, and not a connection.
#[tokio::test]
async fn too_many_decimals_is_refused_before_anything_is_requested() {
    let server = MockServer::start_async().await;
    let any = server
        .mock_async(|when, then| {
            when.method(POST);
            then.status(200).json_body(json!({}));
        })
        .await;
    let connected = Cell::new(false);

    for (amount, currency) in [("19.999", "USD"), ("5.5", "JPY"), ("1.2345", "KWD")] {
        let given = args(amount, currency);
        let error = set(&given, "ote", false, || {
            connected.set(true);
            let client = client_for(&server);
            async move { Ok(client) }
        })
        .await
        .expect_err("refused");

        assert_eq!(
            code_of(&error),
            codes::VALIDATION_ERROR,
            "{amount} {currency}"
        );
        let text = text_of(&error);
        assert!(
            text.contains("decimal place"),
            "{amount} {currency}: {text}"
        );
        assert!(text.contains("the amount"), "{text}");
    }

    assert!(!connected.get());
    assert_eq!(any.calls_async().await, 0);
}

/// Too many decimals in `--compare-at` is refused too, and named as that flag.
#[tokio::test]
async fn too_many_decimals_in_the_compare_at_price_is_refused_by_name() {
    let server = MockServer::start_async().await;
    let mut given = args("15", "USD");
    given.compare_at = Some("19.999".to_owned());

    let error = run(&server, &given, false).await.expect_err("refused");

    assert_eq!(code_of(&error), codes::VALIDATION_ERROR);
    assert!(text_of(&error).contains("--compare-at"));
}

/// A compare-at price below the price is refused before any request, `--dry-run`
/// or not. One equal to the price is accepted.
#[tokio::test]
async fn a_compare_at_price_below_the_price_is_refused_and_an_equal_one_is_not() {
    let server = MockServer::start_async().await;
    let mut given = args("19.99", "USD");
    given.compare_at = Some("15".to_owned());
    for dry_run in [false, true] {
        let connected = Cell::new(false);
        let error = set(&given, "ote", dry_run, || {
            connected.set(true);
            let client = client_for(&server);
            async move { Ok(client) }
        })
        .await
        .expect_err("refused");

        assert_eq!(code_of(&error), codes::VALIDATION_ERROR);
        assert!(
            text_of(&error).contains("below the price"),
            "{}",
            text_of(&error)
        );
        assert!(!connected.get());
    }

    lookup(&server, None).await;
    server
        .mock_async(|when, then| {
            when.method(POST)
                .is_true(|request| operation(request).as_deref() == Some("PriceCreate"));
            then.status(200).json_body(
                json!({ "data": { "createSkuPrice": price("USD", 1999.0, Some(1999.0)) } }),
            );
        })
        .await;
    given.compare_at = Some("19.99".to_owned());
    run(&server, &given, false)
        .await
        .expect("equal is accepted");
}

/// Raising the price past a compare-at price the variant already has would leave
/// a "sale" that costs more than it did, so it is refused, and says how to end it.
#[tokio::test]
async fn raising_the_price_past_the_existing_compare_at_price_is_refused() {
    let server = MockServer::start_async().await;
    lookup(&server, Some(price("USD", 1500.0, Some(1999.0)))).await;
    let update = server
        .mock_async(|when, then| {
            when.method(POST)
                .is_true(|request| operation(request).as_deref() == Some("PriceUpdate"));
            then.status(200).json_body(json!({}));
        })
        .await;

    let error = run(&server, &args("25", "USD"), false)
        .await
        .expect_err("refused");

    assert_eq!(code_of(&error), codes::VALIDATION_ERROR);
    assert!(text_of(&error).contains("--clear-compare-at"));
    assert_eq!(update.calls_async().await, 0);
}

/// A currency that is not one, and one with no minor unit, are refused when the
/// arguments are parsed.
#[test]
fn a_currency_is_checked_and_upper_cased() {
    assert_eq!(parse_currency("usd").as_deref(), Ok("USD"));
    assert!(parse_currency("ZZZ").is_err());
    assert!(parse_currency("XAU").is_err());
    assert!(parse_currency("").is_err());
}

/// Naming a bad id is refused before the API is connected to.
#[tokio::test]
async fn a_malformed_variant_id_never_reaches_the_api() {
    let connected = Cell::new(false);
    let mut given = args("19.99", "USD");
    given.variant_id = "not-an-id".to_owned();

    let error = set(&given, "ote", false, || {
        connected.set(true);
        async { Err(GddyError::config("unreachable").into_cli_error()) }
    })
    .await
    .expect_err("refused");

    assert_eq!(code_of(&error), codes::VALIDATION_ERROR);
    assert!(!connected.get());
}

/// `--dry-run` looks for the price and changes nothing: it says what would be
/// done, for the amounts as they would be stored.
#[tokio::test]
async fn a_dry_run_says_what_would_be_done_and_changes_nothing() {
    let server = MockServer::start_async().await;
    lookup(&server, Some(price("USD", 1999.0, None))).await;
    let writes = server
        .mock_async(|when, then| {
            when.method(POST).is_true(|request| {
                matches!(
                    operation(request).as_deref(),
                    Some("PriceCreate" | "PriceUpdate")
                )
            });
            then.status(500);
        })
        .await;
    let mut given = args("15", "USD");
    given.compare_at = Some("19.99".to_owned());

    let result = run(&server, &given, true).await.expect("preview");

    assert_eq!(writes.calls_async().await, 0);
    assert!(result.metadata.dry_run, "marked as a preview");
    assert_eq!(result.data["action"], "dry-run: would update price");
    assert_eq!(result.data["price"], "15.00");
    assert_eq!(result.data["compareAtPrice"], "19.99");
    assert_eq!(result.data["id"], PRICE_ID);
}

/// A dry run for a variant that has no price in the currency checks the variant is
/// there, since the real run would be refused if it were not.
#[tokio::test]
async fn a_dry_run_for_a_variant_that_is_not_there_is_refused() {
    let server = MockServer::start_async().await;
    lookup(&server, None).await;
    server
        .mock_async(|when, then| {
            when.method(POST)
                .is_true(|request| operation(request).as_deref() == Some("Variant"));
            then.status(200)
                .json_body(json!({ "data": { "sku": null } }));
        })
        .await;

    let error = run(&server, &args("19.99", "USD"), true)
        .await
        .expect_err("refused");

    assert_eq!(code_of(&error), codes::NOT_FOUND);
}

/// A variant the API says it does not have is a not-found error naming it.
#[tokio::test]
async fn a_variant_that_is_not_there_is_not_found() {
    let server = MockServer::start_async().await;
    lookup(&server, None).await;
    server
        .mock_async(|when, then| {
            when.method(POST)
                .is_true(|request| operation(request).as_deref() == Some("PriceCreate"));
            then.status(200).json_body(json!({
                "data": null,
                "errors": [{ "message": "x", "extensions": { "code": "NOT_FOUND" } }]
            }));
        })
        .await;

    let error = run(&server, &args("19.99", "USD"), false)
        .await
        .expect_err("not found");

    assert_eq!(code_of(&error), codes::NOT_FOUND);
    assert!(text_of(&error).contains(VARIANT_ID));
}

/// A price the API answers with that is not a whole number of minor units is an
/// answer that cannot be used, never one that is rounded into a price.
#[tokio::test]
async fn a_price_that_is_not_a_whole_amount_is_not_shown() {
    let server = MockServer::start_async().await;
    lookup(&server, None).await;
    server
        .mock_async(|when, then| {
            when.method(POST)
                .is_true(|request| operation(request).as_deref() == Some("PriceCreate"));
            then.status(200)
                .json_body(json!({ "data": { "createSkuPrice": price("USD", 1999.5, None) } }));
        })
        .await;

    let error = run(&server, &args("19.99", "USD"), false)
        .await
        .expect_err("unusable");

    assert!(
        text_of(&error).contains("cannot be used"),
        "{}",
        text_of(&error)
    );
}

/// A compare-at amount in another currency than the price is never compared with
/// it: yen 1500 is not below dollars 1999. Setting the price ends it, and is not
/// refused for a "compare-at below the price" that is a comparison of two
/// currencies.
#[tokio::test]
async fn a_compare_at_price_in_another_currency_is_ended_not_compared() {
    let server = MockServer::start_async().await;
    lookup(
        &server,
        Some(price_with_stale_compare_at("JPY", 1500.0, "USD", 1999.0)),
    )
    .await;
    let update = server
        .mock_async(|when, then| {
            when.method(POST).is_true(|request| {
                operation(request).as_deref() == Some("PriceClearCompareAt")
                    && variable(request, "value")
                        == Some(json!({ "currencyCode": "JPY", "value": 2500.0 }))
            });
            then.status(200)
                .json_body(json!({ "data": { "updateSkuPrice": price("JPY", 2500.0, None) } }));
        })
        .await;

    let result = run(&server, &args("2500", "JPY"), false)
        .await
        .expect("set");

    update.assert_async().await;
    assert_eq!(result.data["onSale"], false);
}

/// A compare-at amount in another currency is shown in its own currency, and is
/// not a sale beside the price.
#[tokio::test]
async fn a_compare_at_price_in_another_currency_is_not_shown_as_the_prices() {
    let server = MockServer::start_async().await;
    lookup(
        &server,
        Some(price_with_stale_compare_at("JPY", 1500.0, "USD", 1999.0)),
    )
    .await;

    let result = run(&server, &args("1500", "JPY"), true)
        .await
        .expect("preview");

    assert_eq!(result.data["clearsCompareAt"], true);
}

/// A lookup that lists an edge without a price in it is not "no price": it would
/// have `set` add a second one. It is refused as an answer that cannot be used.
#[tokio::test]
async fn an_edge_without_a_price_is_not_read_as_no_price() {
    for edges in [json!([null]), json!([{ "node": null }])] {
        let server = MockServer::start_async().await;
        server
            .mock_async(|when, then| {
                when.method(POST)
                    .is_true(|request| operation(request).as_deref() == Some("PriceFind"));
                then.status(200)
                    .json_body(json!({ "data": { "skuPrices": { "edges": edges.clone() } } }));
            })
            .await;
        let create = server
            .mock_async(|when, then| {
                when.method(POST)
                    .is_true(|request| operation(request).as_deref() == Some("PriceCreate"));
                then.status(500);
            })
            .await;

        for dry_run in [false, true] {
            let error = run(&server, &args("19.99", "USD"), dry_run)
                .await
                .expect_err("unusable");

            assert_eq!(code_of(&error), codes::UNEXPECTED_ERROR, "{edges}");
        }
        assert_eq!(create.calls_async().await, 0, "{edges}");
    }
}

//! Tests for the client's variant mutations: how a run of creations is split into
//! requests of at most 25, what a failure part of the way through leaves behind,
//! and how a conflict and a variant that is not there are told apart. Split from
//! `tests.rs` for the repository's per-file size limit; the helpers are that
//! file's.

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

use super::*;
use crate::commerce::catalog::operations::{variant_create, variant_update};
use httpmock::HttpMockResponse;

const PRODUCT_ID: &str = "0c3b1a52-77de-4c0e-8f6b-1d2a9e4f5b60";

fn made(code: &str) -> Value {
    json!({
        "id": format!("id-{code}"), "name": format!("name-{code}"), "label": format!("Label {code}"),
        "code": code, "status": "DRAFT", "description": null,
        "weight": null, "unitOfWeight": null, "disableShipping": null,
        "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-02T00:00:00Z",
        "archivedAt": null, "skuGroup": { "id": PRODUCT_ID }
    })
}

/// A server that gives the same answer to every request.
async fn serve(server: &MockServer, body: Value) {
    server
        .mock_async(move |when, then| {
            when.method(POST);
            then.status(200).json_body(body.clone());
        })
        .await;
}

fn input(code: &str) -> variant_create::CreateSKUInput {
    variant_create::CreateSKUInput {
        sku_group_id: Some(PRODUCT_ID.to_owned()),
        label: format!("Label {code}"),
        code: Some(code.to_owned()),
        ..variant_create::CreateSKUInput::default()
    }
}

fn inputs(count: usize) -> Vec<variant_create::CreateSKUInput> {
    (0..count)
        .map(|index| input(&format!("C{index}")))
        .collect()
}

/// The error a run stopped with, or a failure of the test itself if it did not stop
/// with one.
fn stopped_with(batch: VariantBatch) -> CliCoreError {
    match batch.failure {
        Some(VariantBatchFailure::Refused(error))
        | Some(VariantBatchFailure::Unknown { error, .. }) => error,
        Some(VariantBatchFailure::ProductNotFound) => {
            GddyError::unexpected("the run stopped because the product was not found")
                .into_cli_error()
        }
        None => GddyError::unexpected("the run did not stop").into_cli_error(),
    }
}

/// The span a run said it cannot vouch for, if its failure was an unknown outcome:
/// where it starts in the order the variants were given, and how many.
fn uncertain_span(batch: &VariantBatch) -> Option<(usize, usize)> {
    match batch.failure {
        Some(VariantBatchFailure::Unknown { from, count, .. }) => Some((from, count)),
        _ => None,
    }
}

fn is_refused(batch: &VariantBatch) -> bool {
    matches!(batch.failure, Some(VariantBatchFailure::Refused(_)))
}

fn codes_sent(request: &HttpMockRequest) -> Vec<String> {
    from_slice::<Value>(request.body_ref())
        .ok()
        .and_then(|body| body.pointer("/variables/input").cloned())
        .and_then(|input| input.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .map(|row| row["code"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// A server that makes whatever it is asked for, so a test can see how many
/// requests it took and what each carried.
async fn serve_creation(server: &MockServer, batches: &'static AtomicUsize) {
    server
        .mock_async(move |when, then| {
            when.method(POST);
            then.respond_with(move |request: &HttpMockRequest| {
                batches.fetch_add(1, Ordering::SeqCst);
                let rows: Vec<Value> = codes_sent(request).iter().map(|code| made(code)).collect();
                HttpMockResponse::builder()
                    .status(200)
                    .header("content-type", "application/json")
                    .body(json!({ "data": { "createSkus": rows } }).to_string())
                    .build()
            });
        })
        .await;
}

/// The API takes 25 variants a request. More are sent as several requests, each of
/// at most 25, in the order given and with none lost or repeated.
#[tokio::test]
async fn more_than_the_limit_is_split_into_requests_of_at_most_25_in_order() {
    static BATCHES: AtomicUsize = AtomicUsize::new(0);
    BATCHES.store(0, Ordering::SeqCst);
    let server = MockServer::start_async().await;
    serve_creation(&server, &BATCHES).await;

    let batch = client_for(&server, STORE_ID)
        .create_variants(inputs(60))
        .await;

    assert!(batch.failure.is_none());
    assert_eq!(BATCHES.load(Ordering::SeqCst), 3, "25 + 25 + 10");
    let codes: Vec<String> = batch
        .created
        .iter()
        .map(|variant| variant.code.clone())
        .collect();
    let expected: Vec<String> = (0..60).map(|index| format!("C{index}")).collect();
    assert_eq!(codes, expected);
}

#[tokio::test]
async fn exactly_the_limit_is_one_request_and_one_over_is_two() {
    for (count, requests) in [(1, 1), (25, 1), (26, 2), (50, 2), (51, 3)] {
        static BATCHES: AtomicUsize = AtomicUsize::new(0);
        BATCHES.store(0, Ordering::SeqCst);
        let server = MockServer::start_async().await;
        serve_creation(&server, &BATCHES).await;

        let batch = client_for(&server, STORE_ID)
            .create_variants(inputs(count))
            .await;

        assert_eq!(batch.created.len(), count, "{count}");
        assert_eq!(BATCHES.load(Ordering::SeqCst), requests, "{count}");
    }
}

#[tokio::test]
async fn nothing_to_create_sends_nothing() {
    static BATCHES: AtomicUsize = AtomicUsize::new(0);
    BATCHES.store(0, Ordering::SeqCst);
    let server = MockServer::start_async().await;
    serve_creation(&server, &BATCHES).await;

    let batch = client_for(&server, STORE_ID)
        .create_variants(Vec::new())
        .await;

    assert!(batch.created.is_empty() && batch.failure.is_none());
    assert_eq!(BATCHES.load(Ordering::SeqCst), 0);
}

/// A request that fails leaves what came before it created and stops: none of its
/// own rows were made (the API makes a request's rows all or none), and no later
/// request is sent, so the caller can say exactly which were made and which were
/// not.
#[tokio::test]
async fn a_failed_request_stops_the_run_and_keeps_what_was_made_before_it() {
    let server = MockServer::start_async().await;
    let later = server
        .mock_async(|when, then| {
            when.method(POST)
                .is_true(|request| codes_sent(request).first().map(String::as_str) == Some("C50"));
            then.status(200)
                .json_body(json!({ "data": { "createSkus": [] } }));
        })
        .await;
    server
        .mock_async(|when, then| {
            when.method(POST)
                .is_true(|request| codes_sent(request).first().map(String::as_str) == Some("C25"));
            then.status(200).json_body(json!({ "errors": [{
                "message": "SKU with code 'C30' already exists",
                "extensions": { "code": "CONFLICT" }
            }], "data": null }));
        })
        .await;
    server
        .mock_async(|when, then| {
            when.method(POST)
                .is_true(|request| codes_sent(request).first().map(String::as_str) == Some("C0"));
            then.respond_with(|request: &HttpMockRequest| {
                let rows: Vec<Value> = codes_sent(request).iter().map(|code| made(code)).collect();
                HttpMockResponse::builder()
                    .status(200)
                    .header("content-type", "application/json")
                    .body(json!({ "data": { "createSkus": rows } }).to_string())
                    .build()
            });
        })
        .await;

    let batch = client_for(&server, STORE_ID)
        .create_variants(inputs(60))
        .await;

    assert_eq!(
        batch.created.len(),
        25,
        "the first request's rows were made"
    );
    assert!(is_refused(&batch), "a refusal is a known outcome");
    let error = stopped_with(batch);
    assert_eq!(code_of(&error), codes::VALIDATION_ERROR);
    assert_eq!(later.calls_async().await, 0, "no request after the failure");
}

/// A conflict is a person's input, so it says what to change, and it does not quote
/// the API's text, which names the value.
#[tokio::test]
async fn a_conflict_is_a_validation_error_that_does_not_quote_the_api() {
    let server = MockServer::start_async().await;
    serve(
        &server,
        json!({ "errors": [{
            "message": "SKU with code 'SECRET-CODE-9' already exists",
            "extensions": { "code": "CONFLICT" }
        }], "data": null }),
    )
    .await;

    let batch = client_for(&server, STORE_ID)
        .create_variants(inputs(1))
        .await;

    let error = stopped_with(batch);
    let text = text_of(&error);
    assert_eq!(code_of(&error), codes::VALIDATION_ERROR);
    assert!(text.contains("already in use"), "{text}");
    assert!(
        text.contains("--code") && text.contains("--handle"),
        "{text}"
    );
    assert!(!text.contains("SECRET-CODE-9"), "{text}");
}

/// A mutation that names a product the store does not have is answered with
/// `ENTITY_NOT_FOUND`, which is not the `NOT_FOUND` a missing variant gets. Both
/// mean it is not there.
#[tokio::test]
async fn a_product_that_is_not_there_is_told_apart_from_a_failure() {
    let server = MockServer::start_async().await;
    serve(
        &server,
        json!({ "errors": [{
            "message": "x", "extensions": { "code": "ENTITY_NOT_FOUND" }
        }], "data": null }),
    )
    .await;

    let batch = client_for(&server, STORE_ID)
        .create_variants(inputs(1))
        .await;

    assert!(matches!(
        batch.failure,
        Some(VariantBatchFailure::ProductNotFound)
    ));
    assert!(batch.created.is_empty());
}

#[tokio::test]
async fn an_answer_with_the_wrong_number_of_variants_is_malformed() {
    for rows in [json!([]), json!(null)] {
        let server = MockServer::start_async().await;
        serve(&server, json!({ "data": { "createSkus": rows } })).await;

        let batch = client_for(&server, STORE_ID)
            .create_variants(inputs(2))
            .await;

        let error = stopped_with(batch);
        assert_eq!(code_of(&error), codes::UNEXPECTED_ERROR);
    }
}

#[tokio::test]
async fn an_update_or_archive_of_a_missing_variant_is_none_not_a_failure() {
    let server = MockServer::start_async().await;
    serve(
        &server,
        json!({ "errors": [{ "message": "x", "extensions": { "code": "NOT_FOUND" } }], "data": null }),
    )
    .await;
    let client = client_for(&server, STORE_ID);

    assert!(
        client
            .update_variant("v-1", variant_update::MutationUpdateSkuInput::default())
            .await
            .expect("not a failure")
            .is_none()
    );
    assert!(
        client
            .archive_variant("v-1")
            .await
            .expect("not a failure")
            .is_none()
    );
}

/// A mutation's answer must carry its own field, so an answer to some other
/// operation is not read as "the variant is gone".
#[tokio::test]
async fn a_variant_mutation_answer_without_its_field_is_malformed() {
    let server = MockServer::start_async().await;
    serve(&server, json!({ "data": { "sku": null } })).await;
    let client = client_for(&server, STORE_ID);

    for error in [
        client
            .update_variant("v-1", variant_update::MutationUpdateSkuInput::default())
            .await
            .expect_err("malformed"),
        client.archive_variant("v-1").await.expect_err("malformed"),
    ] {
        assert_eq!(code_of(&error), codes::UNEXPECTED_ERROR);
    }
}

// --- a request whose outcome is not known ---------------------------------

/// A server that makes the first 25 and then answers the second request with
/// `second`, so a test can see what a run says about a request that failed in
/// each way.
async fn serve_then(server: &MockServer, second: Answer) {
    server
        .mock_async(|when, then| {
            when.method(POST)
                .is_true(|request| codes_sent(request).first().map(String::as_str) == Some("C25"));
            then.respond_with(move |_request: &HttpMockRequest| second());
        })
        .await;
    server
        .mock_async(|when, then| {
            when.method(POST)
                .is_true(|request| codes_sent(request).first().map(String::as_str) == Some("C0"));
            then.respond_with(|request: &HttpMockRequest| {
                let rows: Vec<Value> = codes_sent(request).iter().map(|code| made(code)).collect();
                HttpMockResponse::builder()
                    .status(200)
                    .header("content-type", "application/json")
                    .body(json!({ "data": { "createSkus": rows } }).to_string())
                    .build()
            });
        })
        .await;
}

/// How a server answers the second request of a run: a function, so a case is a
/// plain value.
type Answer = fn() -> HttpMockResponse;

fn answer_with(status: u16, body: &str) -> HttpMockResponse {
    HttpMockResponse::builder()
        .status(status)
        .header("content-type", "application/json")
        .body(body.to_owned())
        .build()
}

/// The API may have committed a request and the answer been lost on the way back.
/// Each of these says nothing of whether the second request's 25 variants exist, so
/// the run reports that outcome as unknown, with the span to look at, and not as
/// "none were made".
#[tokio::test]
async fn an_answer_that_does_not_say_what_happened_is_an_unknown_outcome() {
    let cases: [(&str, Answer); 5] = [
        ("an answer that is not JSON", || answer_with(200, "<html>")),
        ("an answer cut off", || {
            answer_with(200, "{\"data\": {\"createSk")
        }),
        ("a gateway error", || answer_with(502, "")),
        ("a server error", || answer_with(500, "")),
        ("a timeout at the gateway", || answer_with(504, "")),
    ];

    for (what, second) in cases {
        let server = MockServer::start_async().await;
        serve_then(&server, second).await;

        let batch = client_for(&server, STORE_ID)
            .create_variants(inputs(60))
            .await;

        assert_eq!(batch.created.len(), 25, "{what}: only what was confirmed");
        assert_eq!(
            uncertain_span(&batch),
            Some((25, 25)),
            "{what}: the second request is the one to look at"
        );
        assert!(!is_refused(&batch), "{what}");
    }
}

/// An answer with data in the wrong shape, or with the wrong number of variants,
/// does not say which were made either.
#[tokio::test]
async fn an_answer_of_the_wrong_size_or_shape_is_an_unknown_outcome() {
    let cases: [(&str, Answer); 4] = [
        ("no variants", || {
            answer_with(200, r#"{"data":{"createSkus":[]}}"#)
        }),
        ("null", || {
            answer_with(200, r#"{"data":{"createSkus":null}}"#)
        }),
        ("another field", || {
            answer_with(200, r#"{"data":{"sku":null}}"#)
        }),
        ("neither data nor an error", || answer_with(200, "{}")),
    ];

    for (what, second) in cases {
        let server = MockServer::start_async().await;
        serve_then(&server, second).await;

        let batch = client_for(&server, STORE_ID)
            .create_variants(inputs(60))
            .await;

        assert_eq!(batch.created.len(), 25, "{what}");
        assert_eq!(uncertain_span(&batch), Some((25, 25)), "{what}");
    }
}

/// A refusal is the API saying it did not do it, and a 4xx is it declining before it
/// did anything: both are known outcomes, so nothing is reported as uncertain and
/// the caller can say the rest was not made.
#[tokio::test]
async fn a_refusal_and_a_client_error_are_known_outcomes() {
    let cases: [(&str, Answer); 3] = [
        ("a conflict", || {
            answer_with(
                200,
                r#"{"errors":[{"message":"x","extensions":{"code":"CONFLICT"}}],"data":null}"#,
            )
        }),
        ("a validation error", || {
            answer_with(
                200,
                r#"{"errors":[{"message":"x","extensions":{"code":"VALIDATION_ERROR"}}],"data":null}"#,
            )
        }),
        ("a 403", || answer_with(403, "")),
    ];

    for (what, second) in cases {
        let server = MockServer::start_async().await;
        serve_then(&server, second).await;

        let batch = client_for(&server, STORE_ID)
            .create_variants(inputs(60))
            .await;

        assert_eq!(batch.created.len(), 25, "{what}");
        assert!(is_refused(&batch), "{what} is a known outcome");
        assert_eq!(uncertain_span(&batch), None, "{what}");
    }
}

/// The span to look at is the failed request's own place in the order, wherever it
/// falls: the first request, a later one, and a last one that is short.
#[tokio::test]
async fn the_uncertain_span_is_where_the_failed_request_was() {
    for (count, failing, expected) in [
        (10, "C0", (0, 10)),
        (60, "C50", (50, 10)),
        (51, "C50", (50, 1)),
    ] {
        let server = MockServer::start_async().await;
        let first = failing.to_owned();
        server
            .mock_async(move |when, then| {
                when.method(POST).is_true(move |request| {
                    codes_sent(request).first().map(String::as_str) == Some(first.as_str())
                });
                then.status(502);
            })
            .await;
        server
            .mock_async(|when, then| {
                when.method(POST);
                then.respond_with(|request: &HttpMockRequest| {
                    let rows: Vec<Value> =
                        codes_sent(request).iter().map(|code| made(code)).collect();
                    HttpMockResponse::builder()
                        .status(200)
                        .header("content-type", "application/json")
                        .body(json!({ "data": { "createSkus": rows } }).to_string())
                        .build()
                });
            })
            .await;

        let batch = client_for(&server, STORE_ID)
            .create_variants(inputs(count))
            .await;

        assert_eq!(
            uncertain_span(&batch),
            Some(expected),
            "{count} at {failing}"
        );
        assert_eq!(batch.created.len(), expected.0, "{count} at {failing}");
    }
}

/// A request that never got an answer at all (nothing was listening, the connection
/// dropped) may still have been acted on, if the connection was lost after the API
/// received it, and is indistinguishable from one that never arrived. So it is an
/// unknown outcome, not a refusal.
#[tokio::test]
async fn a_request_that_got_no_answer_at_all_is_an_unknown_outcome() {
    let free_port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port");
        listener.local_addr().expect("an address").port()
    };
    let client = CatalogClient::new(
        ReqwestClient::builder(),
        &format!("http://127.0.0.1:{free_port}"),
        "tok",
        STORE_ID,
        "ote",
    )
    .expect("build client");

    let batch = client.create_variants(inputs(3)).await;

    assert!(batch.created.is_empty());
    assert_eq!(uncertain_span(&batch), Some((0, 3)));
    assert!(!is_refused(&batch));
}

/// The batching consumes the inputs once, so every variant goes out exactly once and
/// in the order given, whatever the count: the last request is the short one, and
/// the requests are the right sizes. A rewrite of how the inputs are cut up would
/// show here as a lost, repeated or reordered variant.
#[tokio::test]
async fn every_variant_goes_out_once_in_order_in_requests_of_the_right_size() {
    for count in [1, 24, 25, 26, 49, 50, 51, 75, 76, 130] {
        let sizes = Arc::new(Mutex::new(Vec::<Vec<String>>::new()));
        let seen = Arc::clone(&sizes);
        let server = MockServer::start_async().await;
        server
            .mock_async(move |when, then| {
                when.method(POST);
                let seen = Arc::clone(&seen);
                then.respond_with(move |request: &HttpMockRequest| {
                    let codes = codes_sent(request);
                    let rows: Vec<Value> = codes.iter().map(|code| made(code)).collect();
                    if let Ok(mut all) = seen.lock() {
                        all.push(codes);
                    }
                    HttpMockResponse::builder()
                        .status(200)
                        .header("content-type", "application/json")
                        .body(json!({ "data": { "createSkus": rows } }).to_string())
                        .build()
                });
            })
            .await;

        let batch = client_for(&server, STORE_ID)
            .create_variants(inputs(count))
            .await;

        let requests = sizes.lock().map(|all| all.clone()).unwrap_or_default();
        let expected_sizes: Vec<usize> = (0..count)
            .step_by(VARIANT_BATCH_LIMIT)
            .map(|start| VARIANT_BATCH_LIMIT.min(count - start))
            .collect();
        assert_eq!(
            requests.iter().map(Vec::len).collect::<Vec<_>>(),
            expected_sizes,
            "{count}: the sizes of the requests"
        );
        let sent: Vec<String> = requests.into_iter().flatten().collect();
        let expected: Vec<String> = (0..count).map(|index| format!("C{index}")).collect();
        assert_eq!(sent, expected, "{count}: each once, in order");
        let confirmed: Vec<String> = batch.created.iter().map(|v| v.code.clone()).collect();
        assert_eq!(confirmed, expected, "{count}: and each confirmed");
        assert!(batch.failure.is_none(), "{count}");
    }
}

/// A conflict on a price is not about a code or a handle, so it does not say to
/// change either. A variant has one price, and this is the API refusing a second.
#[tokio::test]
async fn a_conflict_on_a_price_does_not_talk_about_codes_or_handles() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(POST);
            then.status(200).json_body(json!({
                "errors": [{
                    "message": "Price already exists in SKU with ID \"SECRET-ID\"",
                    "extensions": { "code": "CONFLICT" }
                }],
                "data": { "createSkuPrice": null }
            }));
        })
        .await;

    let error = client_for(&server, STORE_ID)
        .create_price(PRODUCT_ID, "USD", 1000, None)
        .await
        .expect_err("refused");

    let text = text_of(&error);
    assert!(text.contains("already has a price"), "{text}");
    assert!(
        !text.contains("--code") && !text.contains("--handle"),
        "{text}"
    );
    assert!(!text.contains("SECRET-ID"), "{text}");
}

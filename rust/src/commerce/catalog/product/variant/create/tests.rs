use std::cell::Cell;

use super::*;
use crate::error::{GddyError, codes};
use cli_engine::{CliCoreError, build_error_envelope};
use httpmock::{HttpMockRequest, prelude::*};
use reqwest::Client as ReqwestClient;
use serde_json::{Value, from_slice, json};

const STORE_ID: &str = "6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b";
const PRODUCT_ID: &str = "11111111-2222-4333-8444-555555555555";
const VARIANT_ID: &str = "0c3b1a52-77de-4c0e-8f6b-1d2a9e4f5b60";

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

fn made() -> Value {
    json!({
        "id": VARIANT_ID, "name": "medium", "label": "Medium", "code": "TEE-M",
        "status": "DRAFT", "description": null, "weight": 0.25, "unitOfWeight": "KG",
        "disableShipping": false,
        "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-01T00:00:00Z",
        "archivedAt": null, "skuGroup": { "id": PRODUCT_ID }
    })
}

/// A product, as the API describes it, for the read a preview makes.
fn product() -> Value {
    json!({
        "id": PRODUCT_ID, "name": "tee", "label": "Tee", "status": "ACTIVE", "type": "PHYSICAL",
        "description": null, "htmlDescription": null, "skuCount": 1,
        "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-02T00:00:00Z",
        "activatedAt": null, "archivedAt": null,
        "priceRange": null, "compareAtPriceRange": null
    })
}

fn args(store_id: Option<&str>) -> CreateArgs {
    CreateArgs {
        store: StoreIdArg {
            store_id: store_id.map(str::to_owned),
        },
        product_id: PRODUCT_ID.to_owned(),
        name: "Medium".to_owned(),
        code: None,
        handle: None,
        description: None,
        status: None,
        weight: None,
        weight_unit: None,
        ships: None,
    }
}

fn row_sent(request: &HttpMockRequest) -> Option<Value> {
    from_slice::<Value>(request.body_ref())
        .ok()?
        .pointer("/variables/input/0")
        .cloned()
}

fn code_of(error: &CliCoreError) -> String {
    build_error_envelope(error, "commerce")
        .error
        .map(|e| e.code)
        .unwrap_or_default()
}

async fn run(server: &MockServer, given: &CreateArgs, dry_run: bool) -> Result<CommandResult> {
    create(given, "ote", dry_run, || {
        let client = client_for(server);
        async move { Ok(client) }
    })
    .await
}

fn creates(body: Value) -> Value {
    json!({ "data": { "createSkus": [body] } })
}

/// Only what the person gave is sent, with the product it belongs to, so the API's
/// own defaults apply to the rest. Nothing unset is sent as `null`, which the API
/// refuses.
#[tokio::test]
async fn only_the_details_given_are_sent_with_the_product() {
    let server = MockServer::start_async().await;
    let mock = server
        .mock_async(|when, then| {
            when.method(POST).is_true(|request| {
                row_sent(request) == Some(json!({ "skuGroupId": PRODUCT_ID, "label": "Medium" }))
            });
            then.status(200).json_body(creates(made()));
        })
        .await;

    run(&server, &args(None), false).await.expect("created");

    mock.assert_async().await;
}

/// Shipping is sent the way the API stores it, as a flag that it is switched off,
/// which is the opposite of `--ships`.
#[tokio::test]
async fn every_detail_given_is_sent_and_shipping_is_sent_the_right_way_round() {
    for (ships, disabled) in [(true, false), (false, true)] {
        let server = MockServer::start_async().await;
        let mock = server
            .mock_async(move |when, then| {
                when.method(POST).is_true(move |request| {
                    row_sent(request)
                        == Some(json!({
                            "skuGroupId": PRODUCT_ID, "label": "Medium", "code": "TEE-M",
                            "name": "medium-1", "description": "Soft", "status": "ACTIVE",
                            "weight": 0.25, "unitOfWeight": "KG", "disableShipping": disabled
                        }))
                });
                then.status(200).json_body(creates(made()));
            })
            .await;
        let mut given = args(None);
        given.code = Some("TEE-M".to_owned());
        given.handle = Some("medium-1".to_owned());
        given.description = Some("Soft".to_owned());
        given.status = Some("ACTIVE".to_owned());
        given.weight = Some(0.25);
        given.weight_unit = Some("KG".to_owned());
        given.ships = Some(ships);

        run(&server, &given, false).await.expect("created");

        mock.assert_async().await;
    }
}

/// The result is the variant as the API stored it, in the same terms `get` shows,
/// and the next step reads it back from the same store.
#[tokio::test]
async fn the_result_is_the_new_variant_and_a_step_to_read_it_back() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(POST);
            then.status(200).json_body(creates(made()));
        })
        .await;

    let named = run(&server, &args(Some(STORE_ID)), false)
        .await
        .expect("created");
    let selected = run(&server, &args(None), false).await.expect("created");

    assert_eq!(named.data["id"], VARIANT_ID);
    assert_eq!(named.data["code"], "TEE-M");
    assert_eq!(named.data["ships"], true);
    assert_eq!(named.data["productId"], PRODUCT_ID);
    assert!(
        named.data.get("disableShipping").is_none(),
        "{}",
        named.data
    );
    let action = &named.metadata.next_actions[0];
    assert!(
        action
            .command
            .ends_with("product variant get <variant-id> --store-id <store-id>"),
        "{}",
        action.command
    );
    assert_eq!(
        action.params["variant-id"].value.as_deref(),
        Some(VARIANT_ID)
    );
    assert_eq!(action.params["store-id"].value.as_deref(), Some(STORE_ID));
    assert!(
        !selected.metadata.next_actions[0]
            .command
            .contains("--store-id")
    );
}

/// A code or a handle that is taken is a validation error that says what to
/// change, and a product that is not there is the same not-found as `product get`.
#[tokio::test]
async fn a_taken_code_and_a_missing_product_are_clear_errors() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(POST);
            then.status(200).json_body(json!({ "errors": [{
                "message": "SKU with code 'SECRET' already exists",
                "extensions": { "code": "CONFLICT" }
            }], "data": null }));
        })
        .await;
    let conflict = run(&server, &args(None), false).await.expect_err("taken");
    let text = format!("{:?}", build_error_envelope(&conflict, "commerce"));
    assert_eq!(code_of(&conflict), codes::VALIDATION_ERROR);
    assert!(text.contains("already in use"), "{text}");
    assert!(!text.contains("SECRET"), "{text}");

    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(POST);
            then.status(200).json_body(json!({ "errors": [{
                "message": "x", "extensions": { "code": "ENTITY_NOT_FOUND" }
            }], "data": null }));
        })
        .await;
    let missing = run(&server, &args(None), false).await.expect_err("missing");
    let text = format!("{:?}", build_error_envelope(&missing, "commerce"));
    assert_eq!(code_of(&missing), codes::NOT_FOUND);
    assert!(text.contains(PRODUCT_ID), "{text}");
    assert!(text.contains("product list"), "{text}");
}

/// A malformed product id is refused before the API is connected to, so it costs
/// no request and does not need a sign-in.
#[tokio::test]
async fn a_malformed_product_id_never_reaches_the_api() {
    let server = MockServer::start_async().await;
    let mock = server
        .mock_async(|when, then| {
            when.method(POST);
            then.status(200).json_body(creates(made()));
        })
        .await;
    let connected = Cell::new(false);
    let mut given = args(None);
    given.product_id = "not-a-uuid".to_owned();

    for dry_run in [false, true] {
        let error = create(&given, "ote", dry_run, || {
            connected.set(true);
            let client = client_for(&server);
            async move { Ok(client) }
        })
        .await
        .expect_err("malformed");
        assert_eq!(code_of(&error), codes::VALIDATION_ERROR);
    }

    assert!(!connected.get(), "the API was connected to");
    assert_eq!(mock.calls_async().await, 0);
}

/// A preview reads the product, since the real run needs it to be there, and makes
/// nothing: no creation request is sent. It says what it would create.
#[tokio::test]
async fn a_preview_reads_the_product_and_creates_nothing() {
    let server = MockServer::start_async().await;
    let read = server
        .mock_async(|when, then| {
            when.method(POST)
                .is_true(|request| request.body_ref().windows(8).any(|w| w == b"skuGroup"));
            then.status(200)
                .json_body(json!({ "data": { "skuGroup": product() } }));
        })
        .await;
    let write = server
        .mock_async(|when, then| {
            when.method(POST)
                .is_true(|request| request.body_ref().windows(10).any(|w| w == b"createSkus"));
            then.status(200).json_body(creates(made()));
        })
        .await;
    let mut given = args(None);
    given.code = Some("TEE-M".to_owned());
    given.weight = Some(0.25);
    given.weight_unit = Some("KG".to_owned());

    let result = run(&server, &given, true).await.expect("a preview");

    assert!(result.metadata.dry_run, "marked as a preview");
    assert_eq!(write.calls_async().await, 0, "nothing was created");
    assert_eq!(read.calls_async().await, 1, "the product was read");
    assert_eq!(result.data["action"], "dry-run: would create variant");
    assert_eq!(result.data["productId"], PRODUCT_ID);
    assert!(result.data.get("variantId").is_none(), "{}", result.data);
    assert_eq!(
        result.data["changes"],
        json!({ "name": "Medium", "code": "TEE-M", "weight": "0.25", "weightUnit": "KG" })
    );
    assert!(result.metadata.next_actions.is_empty());
}

#[tokio::test]
async fn a_preview_of_a_missing_product_is_not_found() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(POST);
            then.status(200)
                .json_body(json!({ "data": { "skuGroup": null } }));
        })
        .await;

    let error = run(&server, &args(None), true).await.expect_err("missing");

    assert_eq!(code_of(&error), codes::NOT_FOUND);
}

#[tokio::test]
async fn a_preview_fails_where_connecting_fails() {
    let error = create(&args(None), "ote", true, || async {
        Err(GddyError::config("no store selected").into_cli_error())
    })
    .await
    .expect_err("not connected");

    assert_eq!(code_of(&error), codes::CONFIG_ERROR);
}

#[test]
fn the_command_is_a_mutation_that_declares_the_write_scope_and_its_own_preview() {
    let spec = command().spec;
    let meta = spec.metadata();

    assert_eq!(spec.tier, Some(Tier::Mutate));
    assert!(spec.mutates);
    assert!(meta.handles_dry_run && meta.dry_run_prompt);
    assert_eq!(meta.scopes, vec![COMMERCE_PRODUCT_WRITE.to_owned()]);
}

/// `--name` is what customers see and `--handle` is the short identifier, each sent
/// to the API's field of the other name: its `label` and its `name`.
#[tokio::test]
async fn name_is_what_customers_see_and_handle_is_the_identifier() {
    let server = MockServer::start_async().await;
    let mock = server
        .mock_async(|when, then| {
            when.method(POST).is_true(|request| {
                row_sent(request)
                    == Some(json!({
                        "skuGroupId": PRODUCT_ID, "label": "Medium", "name": "medium-1"
                    }))
            });
            then.status(200).json_body(creates(made()));
        })
        .await;
    let mut given = args(None);
    given.handle = Some("medium-1".to_owned());

    run(&server, &given, false).await.expect("created");

    mock.assert_async().await;
}

/// Two previews with the same flags for different products have to differ, or a
/// person cannot check where the variant would go. The product is the canonical id,
/// however it was written.
#[tokio::test]
async fn a_preview_names_the_product_it_would_add_the_variant_to() {
    let other = "99999999-aaaa-4bbb-8ccc-dddddddddddd";
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(POST);
            then.status(200)
                .json_body(json!({ "data": { "skuGroup": product() } }));
        })
        .await;
    let mut first = args(None);
    first.product_id = format!("  {}  ", PRODUCT_ID.to_uppercase());
    let mut second = args(None);
    second.product_id = other.to_owned();

    let one = run(&server, &first, true).await.expect("a preview");
    let two = run(&server, &second, true).await.expect("a preview");

    assert_eq!(one.data["productId"], PRODUCT_ID);
    assert_eq!(two.data["productId"], other);
    assert_ne!(one.data, two.data);
}

/// A create whose answer was lost may have made the variant, and saying only that it
/// failed would invite a second run. The error says it may exist, says not to run
/// create again yet, and says how to look, in the same store.
#[tokio::test]
async fn a_create_with_an_unknown_outcome_says_to_look_before_trying_again() {
    for (code, wanted) in [
        (Some("TEE-M"), "the variant with code TEE-M"),
        (None, "a variant named \"Medium\""),
    ] {
        for store in [None, Some(STORE_ID)] {
            let server = MockServer::start_async().await;
            server
                .mock_async(|when, then| {
                    when.method(POST);
                    then.status(502);
                })
                .await;
            let mut given = args(store);
            given.code = code.map(str::to_owned);

            let error = run(&server, &given, false).await.expect_err("unknown");

            let envelope = build_error_envelope(&error, "commerce");
            let text = format!(
                "{} {}",
                envelope.error.map(|e| e.message).unwrap_or_default(),
                envelope.fix.unwrap_or_default()
            );
            assert!(text.contains("may or may not have been created"), "{text}");
            assert!(text.contains("Do not run create again yet"), "{text}");
            assert!(text.contains(wanted), "{wanted}: {text}");
            assert!(
                text.contains(&format!("product variant list {PRODUCT_ID}")),
                "{text}"
            );
            assert_eq!(
                text.contains(&format!("--store-id {STORE_ID}")),
                store.is_some(),
                "the store is named only when it was given: {text}"
            );
        }
    }
}

/// A refusal is a known outcome: nothing was made, so there is nothing to look for
/// and the error is the refusal's own, not "may or may not".
#[tokio::test]
async fn a_refused_create_is_not_reported_as_uncertain() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(POST);
            then.status(200).json_body(json!({ "errors": [{
                "message": "x", "extensions": { "code": "CONFLICT" }
            }], "data": null }));
        })
        .await;

    let error = run(&server, &args(None), false).await.expect_err("refused");

    let text = format!("{:?}", build_error_envelope(&error, "commerce"));
    assert_eq!(code_of(&error), codes::VALIDATION_ERROR);
    assert!(!text.contains("may or may not"), "{text}");
}

/// The advice names what to look for by the most specific thing the person gave: a
/// code or a handle is unique across the store and a name is not, so a same-named
/// variant that already exists must not be taken for the one that was being made.
/// It asks for the handle to be shown, since the default list does not always have
/// room for it.
#[tokio::test]
async fn the_advice_looks_for_the_code_then_the_handle_then_the_name() {
    let cases = [
        (
            Some("TEE-M"),
            Some("medium-2"),
            "the variant with code TEE-M",
        ),
        (None, Some("medium-2"), "the variant with handle medium-2"),
        (None, None, "a variant named \"Medium\""),
    ];

    for (code, handle, wanted) in cases {
        let server = MockServer::start_async().await;
        server
            .mock_async(|when, then| {
                when.method(POST);
                then.status(502);
            })
            .await;
        let mut given = args(None);
        given.code = code.map(str::to_owned);
        given.handle = handle.map(str::to_owned);

        let error = run(&server, &given, false).await.expect_err("unknown");

        let fix = build_error_envelope(&error, "commerce")
            .fix
            .unwrap_or_default();
        assert!(fix.contains(wanted), "{wanted}: {fix}");
        assert!(
            fix.contains(&format!(
                "variant list {PRODUCT_ID} --fields id,code,name,handle"
            )),
            "the command shows the handle: {fix}"
        );
        for other in ["code TEE-M", "handle medium-2", "named"] {
            if !wanted.contains(other) {
                assert!(
                    !fix.contains(&format!("looking for {other}")),
                    "{other}: {fix}"
                );
            }
        }
    }
}

/// The command in the advice is one that runs: its fields are ones `variant list`
/// accepts, or the advice would send a person to an error.
#[test]
fn the_fields_in_the_advice_are_ones_the_list_accepts() {
    use super::super::list::view_columns;

    let known: Vec<String> = view_columns().iter().map(|c| c.field.clone()).collect();
    for field in SHOW_TO_TELL_APART.split(',') {
        assert!(known.iter().any(|k| k == field), "{field} is not a column");
    }
}

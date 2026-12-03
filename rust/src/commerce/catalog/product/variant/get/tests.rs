use std::cell::Cell;

use super::*;
use crate::error::codes;
use cli_engine::{
    OutputSchema, PipelineOpts, apply_pipeline, build_error_envelope, preview_human_view,
};
use httpmock::prelude::*;
use reqwest::Client as ReqwestClient;
use serde_json::{from_slice, json};

const STORE_ID: &str = "6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b";
const VARIANT_ID: &str = "0c3b1a52-77de-4c0e-8f6b-1d2a9e4f5b60";
const PRODUCT_ID: &str = "11111111-2222-4333-8444-555555555555";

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

fn variant() -> Value {
    json!({
        "id": VARIANT_ID, "name": "classic-tee-m", "label": "Classic Tee, M", "code": "TEE-M",
        "status": "ACTIVE", "description": "Medium", "weight": 0.25, "unitOfWeight": "KG",
        "disableShipping": false,
        "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-02T00:00:00Z",
        "archivedAt": null,
        "skuGroup": { "id": PRODUCT_ID }
    })
}

async fn serve(server: &MockServer, sku: Value) {
    server
        .mock_async(move |when, then| {
            when.method(POST);
            then.status(200)
                .json_body(json!({ "data": { "sku": sku.clone() } }));
        })
        .await;
}

fn args(store_id: Option<&str>, variant_id: &str) -> GetArgs {
    GetArgs {
        store: StoreIdArg {
            store_id: store_id.map(str::to_owned),
        },
        variant_id: variant_id.to_owned(),
    }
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

#[tokio::test]
async fn a_variant_is_shown_in_merchant_terms() {
    let server = MockServer::start_async().await;
    serve(&server, variant()).await;

    let result = show(&client_for(&server), VARIANT_ID, "ote", None)
        .await
        .expect("the variant is shown");

    let data = &result.data;
    assert_eq!(data["id"], VARIANT_ID);
    assert_eq!(data["code"], "TEE-M");
    assert_eq!(data["name"], "Classic Tee, M");
    assert_eq!(data["handle"], "classic-tee-m");
    assert_eq!(data["weight"], 0.25);
    assert_eq!(data["unitOfWeight"], "KG");
    assert_eq!(data["ships"], true);
    assert_eq!(data["productId"], PRODUCT_ID);
    assert_eq!(data["description"], "Medium");
    assert!(data.get("disableShipping").is_none(), "{data}");
    assert!(data.get("skuGroup").is_none(), "{data}");
}

/// An archived variant is still shown, with when it was archived.
#[tokio::test]
async fn an_archived_variant_is_shown_with_when_it_was_archived() {
    let mut archived = variant();
    archived["status"] = json!("ARCHIVED");
    archived["archivedAt"] = json!("2026-02-01T00:00:00Z");
    let server = MockServer::start_async().await;
    serve(&server, archived).await;

    let result = show(&client_for(&server), VARIANT_ID, "ote", None)
        .await
        .expect("shown");

    assert_eq!(result.data["status"], "ARCHIVED");
    assert_eq!(result.data["archivedAt"], "2026-02-01T00:00:00Z");
}

/// A variant the store does not have is a not-found error that names it and says
/// how to find real ones, not an empty result and not the API's own wording.
#[tokio::test]
async fn a_missing_variant_is_a_clear_not_found() {
    let server = MockServer::start_async().await;
    serve(&server, Value::Null).await;

    let error = show(&client_for(&server), VARIANT_ID, "ote", None)
        .await
        .expect_err("a missing variant is an error");

    let text = text_of(&error);
    assert_eq!(code_of(&error), codes::NOT_FOUND);
    assert!(text.contains(VARIANT_ID), "{text}");
    assert!(text.contains("ote"), "{text}");
    assert!(text.contains("variant list"), "{text}");
}

#[test]
fn a_variant_id_is_checked_before_anything_is_sent() {
    for given in [
        "",
        "nope",
        "not-a-uuid",
        "6d1f0f4c",
        "6d1f0f4c-8a2e-4a52-9a5b",
    ] {
        let error = parse_variant_id(given, None).expect_err("not a variant id");

        let text = text_of(&error);
        assert_eq!(code_of(&error), codes::VALIDATION_ERROR, "{given:?}");
        assert!(text.contains("is not a variant id"), "{given:?}: {text}");
        assert!(text.contains("variant list"), "{given:?}: {text}");
    }
}

#[test]
fn a_variant_id_is_sent_hyphenated_and_in_lower_case() {
    for given in [
        VARIANT_ID.to_uppercase(),
        VARIANT_ID.replace('-', ""),
        format!("  {VARIANT_ID}  "),
    ] {
        assert_eq!(
            parse_variant_id(&given, None).expect("valid"),
            VARIANT_ID,
            "{given:?}"
        );
    }
}

/// Through the command: a malformed id is refused before the API is connected to
/// or asked anything, so a mistyped id costs no request and needs no sign-in.
#[tokio::test]
async fn a_malformed_id_never_reaches_the_api() {
    let server = MockServer::start_async().await;
    let mock = server
        .mock_async(|when, then| {
            when.method(POST);
            then.status(200)
                .json_body(json!({ "data": { "sku": null } }));
        })
        .await;
    let connected = Cell::new(false);

    for given in ["", "not-a-uuid", "6d1f0f4c-8a2e-4a52-9a5b"] {
        let error = get(&args(None, given), "ote", || {
            connected.set(true);
            let client = client_for(&server);
            async move { Ok(client) }
        })
        .await
        .expect_err("a malformed id is refused");

        assert_eq!(code_of(&error), codes::VALIDATION_ERROR, "{given:?}");
    }

    assert!(!connected.get(), "the API was connected to");
    assert_eq!(mock.calls_async().await, 0);
}

#[tokio::test]
async fn a_valid_id_connects_once_and_asks_for_the_variant_in_the_form_the_api_takes() {
    let server = MockServer::start_async().await;
    let mock = server
        .mock_async(|when, then| {
            when.method(POST).is_true(|request| {
                from_slice::<Value>(request.body_ref())
                    .ok()
                    .and_then(|body| body.pointer("/variables/id").cloned())
                    == Some(json!(VARIANT_ID))
            });
            then.status(200)
                .json_body(json!({ "data": { "sku": variant() } }));
        })
        .await;
    let connected = Cell::new(0);

    let result = get(&args(None, &VARIANT_ID.to_uppercase()), "ote", || {
        connected.set(connected.get() + 1);
        let client = client_for(&server);
        async move { Ok(client) }
    })
    .await
    .expect("shown");

    assert_eq!(result.data["id"], VARIANT_ID);
    assert_eq!(connected.get(), 1);
    assert_eq!(mock.calls_async().await, 1);
}

/// Both hints that send a person to the variant list name the store when
/// `--store-id` chose it, in its canonical form, and only then; a value that is
/// not a store id is never put into a command.
#[tokio::test]
async fn the_hints_name_the_store_only_when_one_was_given() {
    let server = MockServer::start_async().await;
    serve(&server, Value::Null).await;
    let padded = format!("  {}  ", STORE_ID.to_uppercase());
    let named = format!("variant list <product-id> --store-id {STORE_ID}");

    for (given, expected) in [
        (Some(padded.as_str()), Some(named.as_str())),
        (Some(STORE_ID), Some(named.as_str())),
        (None, None),
        (Some("not a store; rm -rf"), None),
    ] {
        let not_found = show(&client_for(&server), VARIANT_ID, "ote", given)
            .await
            .expect_err("missing");
        let malformed = parse_variant_id("nope", given).expect_err("malformed");

        for (what, error) in [("not found", &not_found), ("malformed", &malformed)] {
            let fix = build_error_envelope(error, "commerce")
                .fix
                .unwrap_or_default();
            match expected {
                Some(command) => assert!(fix.ends_with(command), "{what} {given:?}: {fix}"),
                None => {
                    assert!(
                        fix.ends_with("variant list <product-id>"),
                        "{what} {given:?}: {fix}"
                    );
                    assert!(!fix.contains("--store-id"), "{what} {given:?}: {fix}");
                }
            }
        }
    }
}

/// The step after `get` leads to the product the variant belongs to, with its id
/// filled in, from the same store when `--store-id` chose it.
#[tokio::test]
async fn the_next_step_leads_to_the_product_in_the_same_store() {
    let server = MockServer::start_async().await;
    serve(&server, variant()).await;

    let named = show(&client_for(&server), VARIANT_ID, "ote", Some(STORE_ID))
        .await
        .expect("shown");
    let selected = show(&client_for(&server), VARIANT_ID, "ote", None)
        .await
        .expect("shown");

    let action = &named.metadata.next_actions[0];
    assert!(
        action
            .command
            .ends_with("commerce catalog product get <product-id> --store-id <store-id>"),
        "{}",
        action.command
    );
    assert_eq!(
        action.params["product-id"].value.as_deref(),
        Some(PRODUCT_ID)
    );
    assert!(action.params["product-id"].required);
    assert_eq!(action.params["store-id"].value.as_deref(), Some(STORE_ID));
    assert!(
        !selected.metadata.next_actions[0]
            .command
            .contains("--store-id")
    );
}

/// A variant with no product in the answer has nowhere to lead, so no step is
/// offered, rather than one with a blank id.
#[tokio::test]
async fn no_next_step_without_a_product() {
    let mut orphan = variant();
    orphan["skuGroup"] = Value::Null;
    let server = MockServer::start_async().await;
    serve(&server, orphan).await;

    let result = show(&client_for(&server), VARIANT_ID, "ote", None)
        .await
        .expect("shown");

    assert!(result.metadata.next_actions.is_empty());
    assert!(result.data["productId"].is_null());
}

#[tokio::test]
async fn the_default_output_shows_every_field_the_command_emits() {
    let server = MockServer::start_async().await;
    serve(&server, variant()).await;
    let result = show(&client_for(&server), VARIANT_ID, "ote", None)
        .await
        .expect("shown");
    let emitted: Vec<String> = result
        .data
        .as_object()
        .expect("an object")
        .keys()
        .cloned()
        .collect();
    let mut data = result.data.clone();
    if let Some(fields) = command().spec.default_fields {
        apply_pipeline(
            &mut data,
            &PipelineOpts {
                fields,
                fields_are_default: true,
                ..PipelineOpts::default()
            },
        )
        .expect("the default projection applies");
    }

    for field in &emitted {
        assert!(
            data.get(field).is_some(),
            "{field} is emitted but not shown: {data}"
        );
    }
}

#[tokio::test]
async fn the_advertised_fields_match_what_the_command_emits() {
    let server = MockServer::start_async().await;
    serve(&server, variant()).await;
    let result = show(&client_for(&server), VARIANT_ID, "ote", None)
        .await
        .expect("shown");
    let mut emitted: Vec<&str> = result
        .data
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect();
    let mut advertised: Vec<&str> = VariantResult::fields().iter().map(|f| f.name).collect();
    emitted.sort_unstable();
    advertised.sort_unstable();

    assert_eq!(advertised, emitted);
}

#[tokio::test]
async fn a_variant_renders_for_a_person_in_merchant_terms() {
    let server = MockServer::start_async().await;
    serve(&server, variant()).await;
    let result = show(&client_for(&server), VARIANT_ID, "ote", None)
        .await
        .expect("shown");

    let rendered = preview_human_view(result.data, &view_columns());

    for label in [
        "Code: TEE-M",
        "Name: Classic Tee, M",
        "Weight: 0.25",
        "Unit: KG",
        "Ships: yes",
    ] {
        assert!(rendered.contains(label), "{label} missing: {rendered}");
    }
    for jargon in ["SKU", "sku", "{\"", "disableShipping"] {
        assert!(!rendered.contains(jargon), "{jargon} leaked: {rendered}");
    }
}

#[test]
fn every_column_is_a_field_the_command_advertises() {
    let advertised: Vec<&str> = VariantResult::fields().iter().map(|f| f.name).collect();
    for column in view_columns() {
        assert!(
            advertised.contains(&column.field.as_str()),
            "{} is a column but not a field",
            column.field
        );
    }
}

#[test]
fn the_command_declares_the_product_read_scope_and_is_read_only() {
    let spec = command().spec;
    assert_eq!(spec.tier, Some(Tier::Read));
    assert_eq!(
        spec.metadata().scopes,
        vec![COMMERCE_PRODUCT_READ.to_owned()]
    );
}

/// The variant's `name` is what customers see and its `handle` is the identifier.
#[tokio::test]
async fn the_output_calls_the_display_text_name_and_the_identifier_handle() {
    let server = MockServer::start_async().await;
    serve(&server, variant()).await;

    let result = show(&client_for(&server), VARIANT_ID, "ote", None)
        .await
        .expect("shown");

    assert_eq!(result.data["name"], "Classic Tee, M");
    assert_eq!(result.data["handle"], "classic-tee-m");
    assert!(result.data.get("label").is_none(), "{}", result.data);
    let rendered = preview_human_view(result.data, &view_columns());
    assert!(rendered.contains("Name: Classic Tee, M"), "{rendered}");
    assert!(rendered.contains("Handle: classic-tee-m"), "{rendered}");
}

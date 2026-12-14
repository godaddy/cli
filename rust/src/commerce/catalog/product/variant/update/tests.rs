use std::cell::Cell;

use super::*;
use crate::error::{GddyError, codes};
use cli_engine::{CliCoreError, build_error_envelope};
use httpmock::{HttpMockRequest, prelude::*};
use reqwest::Client as ReqwestClient;
use serde_json::{Value, from_slice, json};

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
        "id": VARIANT_ID, "name": "medium", "label": "Medium", "code": "TEE-M",
        "status": "ACTIVE", "description": "Soft", "weight": 0.3, "unitOfWeight": "KG",
        "disableShipping": false,
        "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-02T00:00:00Z",
        "archivedAt": null, "skuGroup": { "id": PRODUCT_ID }
    })
}

fn args(variant_id: &str) -> UpdateArgs {
    UpdateArgs {
        store: StoreIdArg { store_id: None },
        variant_id: variant_id.to_owned(),
        name: None,
        code: None,
        handle: None,
        description: None,
        status: None,
        weight: None,
        weight_unit: None,
        ships: None,
    }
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

async fn run(server: &MockServer, given: &UpdateArgs, dry_run: bool) -> Result<CommandResult> {
    update(given, "ote", dry_run, || {
        let client = client_for(server);
        async move { Ok(client) }
    })
    .await
}

fn updates(body: Value) -> Value {
    json!({ "data": { "updateSku": body } })
}

/// Only the details named are sent, with the variant's id as its own variable, so
/// everything else on the variant is left as it is.
#[tokio::test]
async fn only_the_details_named_are_sent() {
    let server = MockServer::start_async().await;
    let mock = server
        .mock_async(|when, then| {
            when.method(POST).is_true(|request| {
                variable(request, "id") == Some(json!(VARIANT_ID))
                    && variable(request, "input") == Some(json!({ "label": "Medium" }))
            });
            then.status(200).json_body(updates(variant()));
        })
        .await;
    let mut given = args(VARIANT_ID);
    given.name = Some("Medium".to_owned());

    let result = run(&server, &given, false).await.expect("updated");

    mock.assert_async().await;
    assert_eq!(result.data["name"], "Medium");
    assert_eq!(result.data["productId"], PRODUCT_ID);
}

#[tokio::test]
async fn every_detail_named_is_sent_and_shipping_the_right_way_round() {
    for (ships, disabled) in [(true, false), (false, true)] {
        let server = MockServer::start_async().await;
        let mock = server
            .mock_async(move |when, then| {
                when.method(POST).is_true(move |request| {
                    variable(request, "input")
                        == Some(json!({
                            "label": "L", "code": "TEE-L", "name": "n-1", "description": "D",
                            "status": "ACTIVE", "weight": 0.4, "unitOfWeight": "KG",
                            "disableShipping": disabled
                        }))
                });
                then.status(200).json_body(updates(variant()));
            })
            .await;
        let mut given = args(VARIANT_ID);
        given.name = Some("L".to_owned());
        given.code = Some("TEE-L".to_owned());
        given.handle = Some("n-1".to_owned());
        given.description = Some("D".to_owned());
        given.status = Some("ACTIVE".to_owned());
        given.weight = Some(0.4);
        given.weight_unit = Some("KG".to_owned());
        given.ships = Some(ships);

        run(&server, &given, false).await.expect("updated");

        mock.assert_async().await;
    }
}

/// Each detail alone is a change. A flag that was forgotten in the check for "was
/// anything given" would be refused as "nothing to change" when it is the only one,
/// which no test with several flags at once can see.
#[tokio::test]
async fn each_detail_on_its_own_is_enough_to_change() {
    type Set = fn(&mut UpdateArgs);
    let each: [(&str, Set); 8] = [
        ("name", |a| a.name = Some("L".to_owned())),
        ("code", |a| a.code = Some("TEE-L".to_owned())),
        ("handle", |a| a.handle = Some("n-1".to_owned())),
        ("description", |a| a.description = Some(String::new())),
        ("status", |a| a.status = Some("ACTIVE".to_owned())),
        ("weight", |a| a.weight = Some(1.0)),
        ("weight unit", |a| a.weight_unit = Some("KG".to_owned())),
        ("ships", |a| a.ships = Some(true)),
    ];

    for (what, set) in each {
        let server = MockServer::start_async().await;
        let mock = server
            .mock_async(|when, then| {
                when.method(POST);
                then.status(200).json_body(updates(variant()));
            })
            .await;
        let mut given = args(VARIANT_ID);
        set(&mut given);

        let result = run(&server, &given, false).await;

        assert!(result.is_ok(), "{what} alone was refused");
        assert_eq!(mock.calls_async().await, 1, "{what}");
    }
}

/// A variant id in another case, or padded, is sent in the form the API takes.
#[tokio::test]
async fn the_id_is_sent_hyphenated_and_in_lower_case() {
    let server = MockServer::start_async().await;
    let mock = server
        .mock_async(|when, then| {
            when.method(POST)
                .is_true(|request| variable(request, "id") == Some(json!(VARIANT_ID)));
            then.status(200).json_body(updates(variant()));
        })
        .await;
    let mut given = args(&format!("  {}  ", VARIANT_ID.to_uppercase()));
    given.name = Some("L".to_owned());

    run(&server, &given, false).await.expect("updated");

    mock.assert_async().await;
}

/// Naming nothing to change, or a malformed id, is refused before the API is
/// connected to, with `--dry-run` as without, so it costs no request.
#[tokio::test]
async fn nothing_to_change_and_a_malformed_id_never_reach_the_api() {
    let server = MockServer::start_async().await;
    let mock = server
        .mock_async(|when, then| {
            when.method(POST);
            then.status(200).json_body(updates(variant()));
        })
        .await;
    let connected = Cell::new(false);
    let mut malformed = args("not-a-uuid");
    malformed.name = Some("L".to_owned());

    for (given, wanted) in [
        (args(VARIANT_ID), "--name"),
        (malformed, "not a variant id"),
    ] {
        for dry_run in [false, true] {
            let error = update(&given, "ote", dry_run, || {
                connected.set(true);
                let client = client_for(&server);
                async move { Ok(client) }
            })
            .await
            .expect_err("refused");

            assert_eq!(code_of(&error), codes::VALIDATION_ERROR);
            assert!(text_of(&error).contains(wanted), "{}", text_of(&error));
        }
    }

    assert!(!connected.get(), "the API was connected to");
    assert_eq!(mock.calls_async().await, 0);
}

#[tokio::test]
async fn a_missing_variant_is_a_clear_not_found() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(POST);
            then.status(200).json_body(json!({ "errors": [{
                "message": "x", "extensions": { "code": "NOT_FOUND" }
            }], "data": null }));
        })
        .await;
    let mut given = args(VARIANT_ID);
    given.name = Some("L".to_owned());

    let error = run(&server, &given, false).await.expect_err("missing");

    let text = text_of(&error);
    assert_eq!(code_of(&error), codes::NOT_FOUND);
    assert!(text.contains(VARIANT_ID), "{text}");
    assert!(text.contains("variant list"), "{text}");
}

#[tokio::test]
async fn a_taken_code_says_what_to_change_and_does_not_quote_the_api() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(POST);
            then.status(200).json_body(json!({ "errors": [{
                "message": "SKU with code 'SECRET-CODE' already exists",
                "extensions": { "code": "CONFLICT" }
            }], "data": null }));
        })
        .await;
    let mut given = args(VARIANT_ID);
    given.code = Some("TEE-L".to_owned());

    let error = run(&server, &given, false).await.expect_err("taken");

    let text = text_of(&error);
    assert_eq!(code_of(&error), codes::VALIDATION_ERROR);
    assert!(text.contains("already in use"), "{text}");
    assert!(!text.contains("SECRET-CODE"), "{text}");
}

#[tokio::test]
async fn the_read_back_step_names_the_store_only_when_one_was_given() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(POST);
            then.status(200).json_body(updates(variant()));
        })
        .await;
    let mut named = args(VARIANT_ID);
    named.name = Some("L".to_owned());
    named.store.store_id = Some(STORE_ID.to_owned());
    let mut selected = named.clone();
    selected.store.store_id = None;

    let with = run(&server, &named, false).await.expect("updated");
    let without = run(&server, &selected, false).await.expect("updated");

    let action = &with.metadata.next_actions[0];
    assert_eq!(action.params["store-id"].value.as_deref(), Some(STORE_ID));
    assert_eq!(
        action.params["variant-id"].value.as_deref(),
        Some(VARIANT_ID)
    );
    assert!(
        !without.metadata.next_actions[0]
            .command
            .contains("--store-id")
    );
}

/// A preview reads the variant, since the real run needs it to be there, and
/// changes nothing. An empty description is listed as being cleared.
#[tokio::test]
async fn a_preview_reads_the_variant_and_changes_nothing() {
    let server = MockServer::start_async().await;
    let read = server
        .mock_async(|when, then| {
            when.method(POST)
                .is_true(|request| request.body_ref().windows(4).any(|w| w == b"sku("));
            then.status(200)
                .json_body(json!({ "data": { "sku": variant() } }));
        })
        .await;
    let write = server
        .mock_async(|when, then| {
            when.method(POST)
                .is_true(|request| request.body_ref().windows(9).any(|w| w == b"updateSku"));
            then.status(200).json_body(updates(variant()));
        })
        .await;
    let mut given = args(VARIANT_ID);
    given.name = Some("New".to_owned());
    given.description = Some(String::new());
    given.weight = Some(0.5);
    given.weight_unit = Some("LB".to_owned());

    let result = run(&server, &given, true).await.expect("a preview");

    assert!(result.metadata.dry_run, "marked as a preview");
    assert_eq!(write.calls_async().await, 0, "nothing was changed");
    assert_eq!(read.calls_async().await, 1, "the variant was read");
    assert_eq!(result.data["action"], "dry-run: would update variant");
    assert_eq!(result.data["variantId"], VARIANT_ID);
    assert_eq!(
        result.data["changes"],
        json!({ "name": "New", "description": "", "weight": "0.5", "weightUnit": "LB" })
    );
    assert_eq!(result.data["clears"], json!(["description"]));
}

#[tokio::test]
async fn a_preview_of_a_missing_variant_is_not_found() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(POST);
            then.status(200)
                .json_body(json!({ "data": { "sku": null } }));
        })
        .await;
    let mut given = args(VARIANT_ID);
    given.name = Some("New".to_owned());

    let error = run(&server, &given, true).await.expect_err("missing");

    assert_eq!(code_of(&error), codes::NOT_FOUND);
}

#[tokio::test]
async fn a_preview_fails_where_connecting_fails() {
    let mut given = args(VARIANT_ID);
    given.name = Some("New".to_owned());

    let error = update(&given, "ote", true, || async {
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

/// Setting a status on an archived variant is how it comes back, so the flag's own
/// help says what it does there.
#[test]
fn the_status_help_says_it_brings_an_archived_variant_back() {
    let help = command()
        .spec
        .args
        .iter()
        .find(|arg| arg.get_id() == "status")
        .and_then(|arg| arg.get_help().map(ToString::to_string))
        .unwrap_or_default();

    assert!(help.contains("archived variant"), "{help}");
    assert!(help.contains("back"), "{help}");
}

/// Restoring is an update that sets a status, with nothing else, and it is one that
/// the command accepts: it is sent as a status and is not refused as "nothing to
/// change".
#[tokio::test]
async fn setting_only_a_status_restores_and_is_sent_as_a_status() {
    for status in ["DRAFT", "ACTIVE"] {
        let server = MockServer::start_async().await;
        let mock = server
            .mock_async(move |when, then| {
                when.method(POST).is_true(move |request| {
                    variable(request, "input") == Some(json!({ "status": status }))
                });
                then.status(200).json_body(updates(variant()));
            })
            .await;
        let mut given = args(VARIANT_ID);
        given.status = Some(status.to_owned());

        run(&server, &given, false).await.expect("restored");

        mock.assert_async().await;
    }
}

/// `--name` is what customers see and `--handle` is the short identifier, each sent
/// to the API's field of the other name: its `label` and its `name`.
#[tokio::test]
async fn name_is_what_customers_see_and_handle_is_the_identifier() {
    let server = MockServer::start_async().await;
    let mock = server
        .mock_async(|when, then| {
            when.method(POST).is_true(|request| {
                variable(request, "input") == Some(json!({ "label": "Large", "name": "large-2" }))
            });
            then.status(200).json_body(updates(variant()));
        })
        .await;
    let mut given = args(VARIANT_ID);
    given.name = Some("Large".to_owned());
    given.handle = Some("large-2".to_owned());

    run(&server, &given, false).await.expect("updated");

    mock.assert_async().await;
}

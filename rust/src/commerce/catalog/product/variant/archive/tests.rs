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

fn archived() -> Value {
    json!({
        "id": VARIANT_ID, "name": "medium", "label": "Medium", "code": "TEE-M",
        "status": "ARCHIVED", "description": null, "weight": null, "unitOfWeight": null,
        "disableShipping": false,
        "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-03T00:00:00Z",
        "archivedAt": "2026-01-03T00:00:00Z", "skuGroup": { "id": PRODUCT_ID }
    })
}

fn args(variant_id: &str) -> ArchiveArgs {
    ArchiveArgs {
        store: StoreIdArg { store_id: None },
        variant_id: variant_id.to_owned(),
    }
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

async fn run(server: &MockServer, given: &ArchiveArgs, dry_run: bool) -> Result<CommandResult> {
    archive(given, "ote", dry_run, || {
        let client = client_for(server);
        async move { Ok(client) }
    })
    .await
}

#[tokio::test]
async fn the_variant_is_archived_and_shown_as_it_now_is() {
    let server = MockServer::start_async().await;
    let mock = server
        .mock_async(|when, then| {
            when.method(POST)
                .is_true(|request| variable(request, "id") == Some(json!(VARIANT_ID)));
            then.status(200)
                .json_body(json!({ "data": { "archiveSku": archived() } }));
        })
        .await;

    let result = run(&server, &args(&VARIANT_ID.to_uppercase()), false)
        .await
        .expect("archived");

    mock.assert_async().await;
    assert_eq!(result.data["status"], "ARCHIVED");
    assert_eq!(result.data["archivedAt"], "2026-01-03T00:00:00Z");
    assert_eq!(result.data["productId"], PRODUCT_ID);
}

#[tokio::test]
async fn a_malformed_id_never_reaches_the_api() {
    let server = MockServer::start_async().await;
    let mock = server
        .mock_async(|when, then| {
            when.method(POST);
            then.status(200)
                .json_body(json!({ "data": { "archiveSku": archived() } }));
        })
        .await;
    let connected = Cell::new(false);

    for dry_run in [false, true] {
        let error = archive(&args("not-a-uuid"), "ote", dry_run, || {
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

    let error = run(&server, &args(VARIANT_ID), false)
        .await
        .expect_err("missing");

    let envelope = build_error_envelope(&error, "commerce");
    assert_eq!(code_of(&error), codes::NOT_FOUND);
    assert!(
        envelope
            .error
            .map(|e| e.message)
            .unwrap_or_default()
            .contains(VARIANT_ID)
    );
}

#[tokio::test]
async fn the_read_back_step_names_the_store_only_when_one_was_given() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(POST);
            then.status(200)
                .json_body(json!({ "data": { "archiveSku": archived() } }));
        })
        .await;
    let mut named = args(VARIANT_ID);
    named.store.store_id = Some(STORE_ID.to_owned());

    let with = run(&server, &named, false).await.expect("archived");
    let without = run(&server, &args(VARIANT_ID), false)
        .await
        .expect("archived");

    assert_eq!(
        with.metadata.next_actions[0].params["store-id"]
            .value
            .as_deref(),
        Some(STORE_ID)
    );
    assert!(
        !without.metadata.next_actions[0]
            .command
            .contains("--store-id")
    );
}

/// A preview reads the variant, since the real run needs it to be there, and
/// archives nothing.
#[tokio::test]
async fn a_preview_reads_the_variant_and_archives_nothing() {
    let server = MockServer::start_async().await;
    let read = server
        .mock_async(|when, then| {
            when.method(POST)
                .is_true(|request| request.body_ref().windows(4).any(|w| w == b"sku("));
            then.status(200)
                .json_body(json!({ "data": { "sku": archived() } }));
        })
        .await;
    let write = server
        .mock_async(|when, then| {
            when.method(POST)
                .is_true(|request| request.body_ref().windows(10).any(|w| w == b"archiveSku"));
            then.status(200)
                .json_body(json!({ "data": { "archiveSku": archived() } }));
        })
        .await;

    let result = run(&server, &args(VARIANT_ID), true)
        .await
        .expect("a preview");

    assert!(result.metadata.dry_run, "marked as a preview");
    assert_eq!(write.calls_async().await, 0, "nothing was archived");
    assert_eq!(read.calls_async().await, 1, "the variant was read");
    assert_eq!(result.data["action"], "dry-run: would archive variant");
    assert_eq!(result.data["variantId"], VARIANT_ID);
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

    let error = run(&server, &args(VARIANT_ID), true)
        .await
        .expect_err("missing");

    assert_eq!(code_of(&error), codes::NOT_FOUND);
}

#[tokio::test]
async fn a_preview_fails_where_connecting_fails() {
    let error = archive(&args(VARIANT_ID), "ote", true, || async {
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

/// Archiving deletes nothing, and the way back is not a command of its own: the API
/// restores a variant when its status is set to draft or active. The help says so,
/// since a merchant who archives by mistake would not guess it.
#[test]
fn the_help_says_how_to_bring_an_archived_variant_back() {
    let long = command().spec.long.expect("long help");

    assert!(
        long.contains("variant update <variant-id> --status"),
        "{long}"
    );
    assert!(long.contains("--status active"), "{long}");
}

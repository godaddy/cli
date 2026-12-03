//! Tests for how the catalog client validates what the API answers with: an
//! answer that is not an answer to the query, a page that does not add up, and
//! the wording of the failures. Split from `tests.rs` for the repository's
//! per-file size limit; the helpers are that file's.

use super::*;

fn product_node() -> Value {
    json!({
        "id": "p-1", "name": "tee", "label": "Tee", "status": "ACTIVE", "type": "PHYSICAL",
        "description": null, "skuCount": 1,
        "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-02T00:00:00Z",
        "priceRange": null, "compareAtPriceRange": null
    })
}

fn page_with(edges: Value, page_info: Value, total: Value) -> Value {
    json!({ "data": { "skuGroups": {
        "totalCount": total, "pageInfo": page_info, "edges": edges
    } } })
}

async fn list_with_body(body: Value) -> Result<Option<product_list::ProductListSkuGroups>> {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(POST);
            then.status(200).json_body(body);
        })
        .await;
    client_for(&server, STORE_ID)
        .list_products(10, None, None)
        .await
}

/// A successful answer has to be one: an empty `data` object, or one with none of
/// the fields that were asked for, is a broken response and not an empty
/// catalog. Only a `skuGroups` that is explicitly `null` means no products.
#[tokio::test]
async fn an_answer_without_the_requested_field_is_not_an_empty_catalog() {
    for (label, body) in [
        ("empty data", json!({ "data": {} })),
        (
            "data without the field",
            json!({ "data": { "somethingElse": 1 } }),
        ),
        ("data that is not an object", json!({ "data": 7 })),
        ("data that is a list", json!({ "data": [] })),
    ] {
        let error = list_with_body(body)
            .await
            .expect_err("an answer with nothing in it is a failure");

        assert_eq!(code_of(&error), codes::UNEXPECTED_ERROR, "{label}");
        assert!(text_of(&error).contains("cannot be used"), "{label}");
    }
}

#[tokio::test]
async fn an_explicit_null_connection_is_still_no_products_not_a_failure() {
    let page = list_with_body(json!({ "data": { "skuGroups": null } }))
        .await
        .expect("an explicit null is an answer");

    assert!(page.is_none());
}

/// A page that says there is more, with no cursor to get it, would send a caller
/// that pages on `hasNextPage` round again from the start, or stop early.
#[tokio::test]
async fn a_page_with_a_next_page_but_no_cursor_is_rejected() {
    for cursor in [Value::Null, json!(""), json!("   ")] {
        let body = page_with(
            json!([{ "node": product_node() }]),
            json!({ "hasNextPage": true, "endCursor": cursor }),
            json!(5),
        );

        let error = list_with_body(body)
            .await
            .expect_err("a next page nobody can reach is a failure");

        assert_eq!(code_of(&error), codes::UNEXPECTED_ERROR, "{cursor}");
    }
}

#[tokio::test]
async fn a_last_page_needs_no_cursor() {
    let body = page_with(
        json!([{ "node": product_node() }]),
        json!({ "hasNextPage": false, "endCursor": null }),
        json!(1),
    );

    let page = list_with_body(body)
        .await
        .expect("a last page without a cursor is fine")
        .expect("a connection");

    assert!(!page.page_info.has_next_page);
}

/// A null edge, or an edge with a null node, would drop a product from the list
/// without any sign that it had gone.
#[tokio::test]
async fn an_edge_that_does_not_describe_a_product_is_rejected() {
    for (label, edges) in [
        ("a null edge", json!([null])),
        ("a null node", json!([{ "node": null }])),
        (
            "one good and one null",
            json!([{ "node": product_node() }, null]),
        ),
    ] {
        let body = page_with(
            edges,
            json!({ "hasNextPage": false, "endCursor": null }),
            json!(2),
        );

        let error = list_with_body(body)
            .await
            .expect_err("a product that is not there is a failure");

        assert_eq!(code_of(&error), codes::UNEXPECTED_ERROR, "{label}");
    }
}

/// No edges, or a null list of them, is an empty page, which is a real answer.
#[tokio::test]
async fn a_page_with_no_edges_is_an_empty_page() {
    for edges in [json!([]), Value::Null] {
        let body = page_with(
            edges,
            json!({ "hasNextPage": false, "endCursor": null }),
            json!(0),
        );

        let page = list_with_body(body)
            .await
            .expect("an empty page is an answer")
            .expect("a connection");

        assert_eq!(page.edges.unwrap_or_default().len(), 0);
    }
}

/// The reasons are written in gddy: nothing from the answer is quoted, even when
/// the answer is the wrong shape and holds a value a merchant would not want in a
/// bug report.
#[tokio::test]
async fn a_malformed_answer_is_described_without_quoting_it() {
    let secret = "SECRET-GOV-ID-123-45-6789";
    for body in [
        json!({ "data": { "skuGroups": secret } }),
        json!({ "data": { "skuGroups": { "totalCount": secret, "pageInfo": {}, "edges": [] } } }),
        page_with(
            json!([{ "node": { "id": secret, "label": 1 } }]),
            json!({ "hasNextPage": secret, "endCursor": null }),
            json!(1),
        ),
    ] {
        let error = list_with_body(body.clone())
            .await
            .expect_err("a malformed answer is a failure");

        let text = format!("{:?}", build_error_envelope(&error, "commerce"));
        assert!(!text.contains(secret), "{body}: {text}");
        assert_eq!(code_of(&error), codes::UNEXPECTED_ERROR, "{body}");
        assert!(!fix_of(&error).contains("corrected input"), "{body}");
    }
}

/// Every root field a query selects must be in the answer, not just one of them.
/// An entry that is `null` counts: that is how a server says "nothing".
#[test]
fn an_answer_has_to_contain_every_field_that_was_asked_for() {
    for (data, fields, expected) in [
        (json!({ "a": 1, "b": 2 }), vec!["a", "b"], true),
        (json!({ "a": null, "b": null }), vec!["a", "b"], true),
        (json!({ "a": 1 }), vec!["a", "b"], false),
        (json!({ "b": 1 }), vec!["a", "b"], false),
        (json!({}), vec!["a"], false),
        (json!({ "a": 1, "extra": 2 }), vec!["a"], true),
        (json!(null), vec!["a"], false),
        (json!([1]), vec!["a"], false),
        (json!({ "a": 1 }), vec![], true),
        // a path goes below a root field: a missing member is a failure, `null`
        // (nothing there) is not, and something that is not an object cannot have one
        (json!({ "a": { "b": 1 } }), vec!["a", "a.b"], true),
        (json!({ "a": { "b": null } }), vec!["a", "a.b"], true),
        (json!({ "a": { "b": { "c": null } } }), vec!["a.b.c"], true),
        (json!({ "a": null }), vec!["a", "a.b"], true),
        (json!({ "a": {} }), vec!["a", "a.b"], false),
        (json!({ "a": { "b": {} } }), vec!["a.b.c"], false),
        (json!({ "a": 1 }), vec!["a.b"], false),
        (json!({ "a": [] }), vec!["a.b"], false),
        (json!(null), vec![], false),
    ] {
        assert_eq!(answers(&data, &fields), expected, "{data} {fields:?}");
    }
}

fn bad_request() -> Value {
    json!({ "errors": [{
        "message": "SECRET-LABEL-FROM-THE-API",
        "extensions": { "code": "BAD_REQUEST" }
    }] })
}

/// The subgraph refuses a cursor it did not issue with `BAD_REQUEST`. For a
/// listing that carries one, that is the person's `--continue` token, so it is
/// reported as that, with what to do, and not as a failure of the request.
#[tokio::test]
async fn a_refused_cursor_is_a_bad_continue_token() {
    let error = list_with_body_and_cursor(bad_request(), Some("made-up"))
        .await
        .expect_err("a refused cursor is a failure");

    let text = text_of(&error);
    assert_eq!(code_of(&error), codes::VALIDATION_ERROR);
    assert!(text.contains("--continue"), "{text}");
    assert!(text.contains("leave --continue off"), "{text}");
    assert!(!text.contains("SECRET-LABEL"), "{text}");
}

/// Without a cursor there is no token to blame: the same answer is a failure of
/// the request, which no change to the command's input would repair.
#[tokio::test]
async fn a_refusal_without_a_cursor_is_not_blamed_on_a_token() {
    let error = list_with_body_and_cursor(bad_request(), None)
        .await
        .expect_err("a refusal is a failure");

    let text = text_of(&error);
    assert_eq!(code_of(&error), codes::UNEXPECTED_ERROR);
    assert!(!text.contains("--continue"), "{text}");
    assert!(!text.contains("SECRET-LABEL"), "{text}");
    assert!(
        !fix_of(&error).contains("corrected input"),
        "{}",
        fix_of(&error)
    );
}

/// Another operation's refusal is not a token problem either, whatever it
/// carries: only the listing's cursor is something a person types.
#[tokio::test]
async fn a_refusal_from_another_operation_is_not_blamed_on_a_token() {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(POST);
            then.status(200).json_body(bad_request());
        })
        .await;

    let error = client_for(&server, STORE_ID)
        .get_product("0c3b1a52-77de-4c0e-8f6b-1d2a9e4f5b60")
        .await
        .expect_err("a refusal is a failure");

    assert_eq!(code_of(&error), codes::UNEXPECTED_ERROR);
    assert!(
        !text_of(&error).contains("--continue"),
        "{}",
        text_of(&error)
    );
}

/// A cursor the subgraph accepts is passed through untouched.
#[tokio::test]
async fn a_cursor_is_sent_as_given() {
    let server = MockServer::start_async().await;
    let mock = server
        .mock_async(|when, then| {
            when.method(POST).is_true(|request| {
                from_slice::<Value>(request.body_ref())
                    .ok()
                    .and_then(|body| body.pointer("/variables/after").cloned())
                    == Some(json!("opaque=="))
            });
            then.status(200).json_body(page_with(
                json!([]),
                json!({ "hasNextPage": false, "endCursor": null }),
                json!(0),
            ));
        })
        .await;

    client_for(&server, STORE_ID)
        .list_products(10, Some("opaque=="), None)
        .await
        .expect("the cursor is accepted");

    mock.assert_async().await;
}

async fn list_with_body_and_cursor(
    body: Value,
    after: Option<&str>,
) -> Result<Option<product_list::ProductListSkuGroups>> {
    let server = MockServer::start_async().await;
    server
        .mock_async(move |when, then| {
            when.method(POST);
            then.status(200).json_body(body.clone());
        })
        .await;
    client_for(&server, STORE_ID)
        .list_products(10, after, None)
        .await
}

// --- variants -------------------------------------------------------------

fn variant_node() -> Value {
    json!({
        "id": "v-1", "name": "tee-m", "label": "Tee M", "code": "TEE-M", "status": "ACTIVE",
        "description": null, "weight": null, "unitOfWeight": null, "disableShipping": null,
        "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-02T00:00:00Z",
        "archivedAt": null
    })
}

fn variants_with(edges: Value, page_info: Value) -> Value {
    json!({ "data": { "skuGroup": { "id": "p-1", "skus": {
        "totalCount": 1, "pageInfo": page_info, "edges": edges
    } } } })
}

async fn list_variants_with_body(
    body: Value,
    after: Option<&str>,
) -> Result<Option<variant_list::VariantListSkuGroup>> {
    let server = MockServer::start_async().await;
    server
        .mock_async(|when, then| {
            when.method(POST);
            then.status(200).json_body(body);
        })
        .await;
    client_for(&server, STORE_ID)
        .list_variants("p-1", 10, after, None)
        .await
}

/// The same checks as a list of products: a next page has to be reachable, and
/// every variant listed has to be described.
#[tokio::test]
async fn a_variant_page_that_does_not_add_up_is_a_failure() {
    for (label, body, wanted) in [
        (
            "a next page with no cursor",
            variants_with(
                json!([{ "node": variant_node() }]),
                json!({ "hasNextPage": true, "endCursor": "  " }),
            ),
            "gave no way to reach it",
        ),
        (
            "a null edge",
            variants_with(
                json!([null]),
                json!({ "hasNextPage": false, "endCursor": null }),
            ),
            "listed a variant without describing it",
        ),
        (
            "an edge with no node",
            variants_with(
                json!([{ "node": null }]),
                json!({ "hasNextPage": false, "endCursor": null }),
            ),
            "listed a variant without describing it",
        ),
    ] {
        let error = list_variants_with_body(body, None)
            .await
            .expect_err("a page that does not add up is a failure");

        assert_eq!(code_of(&error), codes::UNEXPECTED_ERROR, "{label}");
        assert!(
            text_of(&error).contains(wanted),
            "{label}: {}",
            text_of(&error)
        );
    }
}

/// An answer that has no `skuGroup` at all is not an answer to the query; a
/// `skuGroup` that is `null` is a product the store does not have.
#[tokio::test]
async fn a_variant_answer_without_the_requested_field_is_malformed_and_null_is_a_missing_product() {
    let error = list_variants_with_body(json!({ "data": {} }), None)
        .await
        .expect_err("not an answer");
    assert_eq!(code_of(&error), codes::UNEXPECTED_ERROR);

    let missing = list_variants_with_body(json!({ "data": { "skuGroup": null } }), None)
        .await
        .expect("a missing product is not a failure");
    assert!(missing.is_none());
}

/// A refused cursor is the person's `--continue` token, and only when the request
/// carried one.
#[tokio::test]
async fn a_refused_variant_cursor_is_a_bad_continue_token_only_when_one_was_sent() {
    let refused = json!({ "errors": [{
        "message": "Invalid cursor format: x",
        "extensions": { "code": "BAD_REQUEST" }
    }], "data": null });

    let with = list_variants_with_body(refused.clone(), Some("x"))
        .await
        .expect_err("refused");
    assert_eq!(code_of(&with), codes::VALIDATION_ERROR);
    assert!(text_of(&with).contains("--continue"), "{}", text_of(&with));

    let without = list_variants_with_body(refused, None)
        .await
        .expect_err("refused");
    assert_eq!(code_of(&without), codes::UNEXPECTED_ERROR);
    assert!(
        !text_of(&without).contains("--continue"),
        "{}",
        text_of(&without)
    );
}

// --- fields that are nullable but whose absence ends a walk ---------------

/// A nullable field that was left out reads the same as one that is empty, and an
/// empty page ends a walk: a product whose `skus` is missing would list as having
/// no variants, and a page whose `edges` is missing would end the list early. Each
/// is refused, while an explicit `null` (nothing there) is still accepted.
#[tokio::test]
async fn a_missing_nested_field_is_refused_and_an_explicit_null_is_not() {
    for (label, body) in [
        (
            "skuGroup without skus",
            json!({ "data": { "skuGroup": { "id": "p-1" } } }),
        ),
        (
            "skus without edges",
            json!({ "data": { "skuGroup": { "id": "p-1", "skus": {
                "totalCount": 3, "pageInfo": { "hasNextPage": true, "endCursor": "c1" }
            } } } }),
        ),
    ] {
        let error = list_variants_with_body(body, None)
            .await
            .expect_err("an incomplete answer is a failure");

        assert_eq!(code_of(&error), codes::UNEXPECTED_ERROR, "{label}");
        assert!(
            text_of(&error).contains("did not contain what was asked for"),
            "{label}: {}",
            text_of(&error)
        );
    }

    for (label, body) in [
        (
            "skus null",
            json!({ "data": { "skuGroup": { "id": "p-1", "skus": null } } }),
        ),
        (
            "edges null",
            json!({ "data": { "skuGroup": { "id": "p-1", "skus": {
                "totalCount": 0, "pageInfo": { "hasNextPage": false, "endCursor": null },
                "edges": null
            } } } }),
        ),
        ("skuGroup null", json!({ "data": { "skuGroup": null } })),
    ] {
        let answered = list_variants_with_body(body, None).await;

        assert!(answered.is_ok(), "{label} was refused");
    }
}

/// The same for a list of products: a `skuGroups` with no `edges` is not an empty
/// page.
#[tokio::test]
async fn a_product_page_without_edges_is_refused_and_null_edges_is_not() {
    let missing = list_with_body(json!({ "data": { "skuGroups": {
        "totalCount": 3, "pageInfo": { "hasNextPage": true, "endCursor": "c1" }
    } } }))
    .await
    .expect_err("an incomplete answer is a failure");
    assert_eq!(code_of(&missing), codes::UNEXPECTED_ERROR);
    assert!(
        text_of(&missing).contains("did not contain what was asked for"),
        "{}",
        text_of(&missing)
    );

    let explicit = list_with_body(json!({ "data": { "skuGroups": {
        "totalCount": 0, "pageInfo": { "hasNextPage": false, "endCursor": null },
        "edges": null
    } } }))
    .await
    .expect("an explicit null is nothing there");
    assert!(explicit.is_some());
}

// --- naming a refused field ----------------------------------------------

/// A refusal names the field as the CLI does, not as the API does: the API's `label`
/// is the CLI's name and its `name` is the CLI's handle, so the words in the error
/// are the words of the flag a person would change. The API's `input` wrapper is
/// not something they typed, and is left off.
#[tokio::test]
async fn a_refused_field_is_named_as_the_cli_names_it() {
    for (path, wanted) in [
        (json!(["input", "label"]), "name (invalid_string)"),
        (json!(["input", "name"]), "handle (invalid_string)"),
        (
            json!(["input", "unitOfWeight"]),
            "weightUnit (invalid_string)",
        ),
        (
            json!(["input", "disableShipping"]),
            "ships (invalid_string)",
        ),
        (json!(["input", "weight"]), "weight (invalid_string)"),
        (json!(["input", 0, "label"]), "0.name (invalid_string)"),
        (json!(["limit"]), "limit (invalid_string)"),
    ] {
        let body = json!({ "errors": [{
            "message": "SECRET-VALUE-FROM-THE-API",
            "extensions": { "code": "VALIDATION_ERROR", "fields": [
                { "code": "invalid_string", "path": path }
            ] }
        }], "data": null });

        let error = list_with_body(body).await.expect_err("refused");

        let text = text_of(&error);
        assert!(text.contains(wanted), "{path}: {text}");
        assert!(
            !text.contains("input."),
            "{path}: the wrapper is shown: {text}"
        );
        assert!(!text.contains("SECRET-VALUE"), "{path}: {text}");
    }
}

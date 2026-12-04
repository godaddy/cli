use std::cell::Cell;

use super::*;
use crate::error::codes;
use cli_engine::{
    OutputSchema, PipelineOpts, apply_pipeline, build_error_envelope, preview_human_view,
};
use httpmock::{HttpMockRequest, prelude::*};
use reqwest::Client as ReqwestClient;
use serde_json::{from_slice, json};

const STORE_ID: &str = "6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b";
const PRODUCT_ID: &str = "0c3b1a52-77de-4c0e-8f6b-1d2a9e4f5b60";
const OTHER_PRODUCT_ID: &str = "11111111-2222-4333-8444-555555555555";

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

fn node(code: &str) -> Value {
    json!({
        "id": format!("id-{code}"), "name": format!("name-{code}"), "label": format!("Variant {code}"),
        "code": code, "status": "ACTIVE", "description": null,
        "weight": 1.5, "unitOfWeight": "KG", "disableShipping": false,
        "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-02T00:00:00Z",
        "archivedAt": null
    })
}

/// A product's answer: its variants as a connection.
fn answer(codes: &[&str], next: Option<&str>, total: usize) -> Value {
    json!({ "data": { "skuGroup": { "id": PRODUCT_ID, "skus": {
        "totalCount": total,
        "pageInfo": { "hasNextPage": next.is_some(), "endCursor": next },
        "edges": codes.iter().map(|code| json!({ "node": node(code) })).collect::<Vec<_>>()
    } } } })
}

fn variable(request: &HttpMockRequest, pointer: &str) -> Option<Value> {
    from_slice::<Value>(request.body_ref())
        .ok()?
        .pointer(&format!("/variables/{pointer}"))
        .cloned()
}

fn statuses(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

fn args(product_id: &str, status: &[&str]) -> ListArgs {
    ListArgs {
        store: StoreIdArg { store_id: None },
        product_id: product_id.to_owned(),
        status: statuses(status),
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

async fn serve(server: &MockServer, body: Value) {
    server
        .mock_async(move |when, then| {
            when.method(POST);
            then.status(200).json_body(body.clone());
        })
        .await;
}

async fn run(
    server: &MockServer,
    given: &ListArgs,
    token: Option<&str>,
    limit: i64,
) -> Result<CommandResult> {
    list(given, token, limit, "ote", || {
        let client = client_for(server);
        async move { Ok(client) }
    })
    .await
}

/// A server that answers the request carrying cursor `c{n}` with `chain[n]`, and
/// one with no cursor with `chain[0]`.
async fn serve_chain(server: &MockServer, chain: Vec<Value>) {
    for (index, body) in chain.into_iter().enumerate() {
        let cursor = (index > 0).then(|| json!(format!("c{index}")));
        server
            .mock_async(move |when, then| {
                when.method(POST)
                    .is_true(move |request| variable(request, "after") == cursor);
                then.status(200).json_body(body.clone());
            })
            .await;
    }
}

fn codes_of(result: &CommandResult) -> Vec<String> {
    result
        .data
        .as_array()
        .expect("a list")
        .iter()
        .map(|item| item["code"].as_str().unwrap_or_default().to_owned())
        .collect()
}

// --- paging ---------------------------------------------------------------

/// One page is one request: the product's other variants are not read, and the
/// page says where it leaves off.
#[tokio::test]
async fn a_page_is_one_request_and_says_where_it_leaves_off() {
    let server = MockServer::start_async().await;
    let first = server
        .mock_async(|when, then| {
            when.method(POST)
                .is_true(|request| variable(request, "after").is_none());
            then.status(200)
                .json_body(answer(&["a", "b"], Some("c1"), 5));
        })
        .await;
    let second = server
        .mock_async(|when, then| {
            when.method(POST)
                .is_true(|request| variable(request, "after") == Some(json!("c1")));
            then.status(200).json_body(answer(&["c"], None, 5));
        })
        .await;

    let result = run(&server, &args(PRODUCT_ID, &[]), None, 2)
        .await
        .expect("the first page");

    assert_eq!(codes_of(&result), ["a", "b"]);
    let cursor = result.metadata.cursor.expect("a cursor");
    assert_eq!(
        cursor.continue_from.as_deref(),
        Some(format!("{PRODUCT_ID}||c1").as_str())
    );
    assert_eq!(cursor.total, Some(5));
    assert_eq!(first.calls_async().await, 1);
    assert_eq!(second.calls_async().await, 0, "the next page is not read");
}

#[tokio::test]
async fn the_product_and_the_page_size_are_sent() {
    for limit in [1, 25, 100] {
        let server = MockServer::start_async().await;
        let mock = server
            .mock_async(move |when, then| {
                when.method(POST).is_true(move |request| {
                    variable(request, "id") == Some(json!(PRODUCT_ID))
                        && variable(request, "first") == Some(json!(limit))
                });
                then.status(200).json_body(answer(&[], None, 0));
            })
            .await;

        run(&server, &args(PRODUCT_ID, &[]), None, limit)
            .await
            .expect("a page");

        mock.assert_async().await;
    }
}

/// Following the printed tokens reads every variant once, and the last page ends
/// the list.
#[tokio::test]
async fn following_the_tokens_walks_the_variants_once() {
    let server = MockServer::start_async().await;
    serve_chain(
        &server,
        vec![
            answer(&["a", "b"], Some("c1"), 5),
            answer(&["c", "d"], Some("c2"), 5),
            answer(&["e"], None, 5),
        ],
    )
    .await;
    let given = args(PRODUCT_ID, &["ACTIVE"]);

    let mut seen = Vec::new();
    let mut token: Option<String> = None;
    for _ in 0..10 {
        let result = run(&server, &given, token.as_deref(), 2)
            .await
            .expect("a page");
        seen.extend(codes_of(&result));
        token = result.metadata.cursor.expect("a cursor").continue_from;
        if token.is_none() {
            break;
        }
    }

    assert_eq!(seen, ["a", "b", "c", "d", "e"]);
    assert!(token.is_none(), "the last page has no token");
}

/// A last page still has an end cursor, since it is the cursor of its last
/// variant. What ends the list is `hasNextPage`.
#[tokio::test]
async fn a_last_page_that_has_an_end_cursor_still_has_no_token() {
    let server = MockServer::start_async().await;
    serve(
        &server,
        json!({ "data": { "skuGroup": { "id": PRODUCT_ID, "skus": {
            "totalCount": 1,
            "pageInfo": { "hasNextPage": false, "endCursor": "last-variant-cursor" },
            "edges": [{ "node": node("a") }]
        } } } }),
    )
    .await;

    let result = run(&server, &args(PRODUCT_ID, &[]), None, 25)
        .await
        .expect("a page");

    assert_eq!(
        result.metadata.cursor.expect("a cursor").continue_from,
        None
    );
}

/// A product with no variants is an empty list, not an error, and offers nothing
/// to show.
#[tokio::test]
async fn a_product_with_no_variants_is_an_empty_page() {
    let server = MockServer::start_async().await;
    serve(&server, answer(&[], None, 0)).await;

    let result = run(&server, &args(PRODUCT_ID, &[]), None, 25)
        .await
        .expect("an empty page");

    assert!(codes_of(&result).is_empty());
    assert_eq!(
        result.metadata.cursor.expect("a cursor").continue_from,
        None
    );
    assert!(result.metadata.next_actions.is_empty());
}

#[tokio::test]
async fn a_product_with_no_variants_connection_is_an_empty_page_too() {
    let server = MockServer::start_async().await;
    serve(
        &server,
        json!({ "data": { "skuGroup": { "id": PRODUCT_ID, "skus": null } } }),
    )
    .await;

    let result = run(&server, &args(PRODUCT_ID, &[]), None, 25)
        .await
        .expect("an empty page");

    assert!(codes_of(&result).is_empty());
}

/// A product the store does not have is not found, not an empty list: an empty
/// list would say the product has no variants.
#[tokio::test]
async fn a_missing_product_is_not_found_and_not_an_empty_list() {
    let server = MockServer::start_async().await;
    serve(&server, json!({ "data": { "skuGroup": null } })).await;

    let error = run(&server, &args(PRODUCT_ID, &[]), None, 25)
        .await
        .expect_err("not found");

    let text = text_of(&error);
    assert_eq!(code_of(&error), codes::NOT_FOUND);
    assert!(text.contains(PRODUCT_ID), "{text}");
    assert!(text.contains("product list"), "{text}");
}

/// The status filter is sent only when given, so the API's own default applies
/// otherwise.
#[tokio::test]
async fn the_status_filter_is_sent_only_when_given() {
    for (given, expected) in [
        (vec![], None),
        (vec!["ARCHIVED"], Some(json!({ "in": ["ARCHIVED"] }))),
    ] {
        let server = MockServer::start_async().await;
        let wanted = expected.clone();
        let mock = server
            .mock_async(move |when, then| {
                when.method(POST)
                    .is_true(move |request| variable(request, "status") == wanted);
                then.status(200).json_body(answer(&[], None, 0));
            })
            .await;

        run(&server, &args(PRODUCT_ID, &given), None, 25)
            .await
            .expect("a page");

        mock.assert_async().await;
    }
}

// --- the --continue token -------------------------------------------------

#[test]
fn no_token_starts_from_the_first_page() {
    assert_eq!(resume(PRODUCT_ID, None, &[]).expect("starts over"), None);
}

#[test]
fn a_token_resumes_the_list_it_was_printed_for() {
    let token = issue(PRODUCT_ID, &statuses(&["DRAFT", "ACTIVE"]), "c1");

    for same in [
        statuses(&["ACTIVE", "DRAFT"]),
        statuses(&["DRAFT", "ACTIVE", "ACTIVE"]),
    ] {
        assert_eq!(
            resume(PRODUCT_ID, Some(&token), &same).expect("the same list"),
            Some("c1".to_owned()),
            "{same:?}"
        );
    }
}

/// The API does not refuse another product's cursor: it reads it as the end of
/// this product's list, so a walk would stop early with no sign. The token names
/// its product, and one for another is refused and says so.
#[test]
fn a_token_for_another_product_is_refused_and_says_so() {
    let token = issue(OTHER_PRODUCT_ID, &[], "c1");

    let error = resume(PRODUCT_ID, Some(&token), &[]).expect_err("another product");

    let text = text_of(&error);
    assert_eq!(code_of(&error), codes::VALIDATION_ERROR);
    assert!(text.contains("another product"), "{text}");
    assert!(text.contains("same product id"), "{text}");
}

#[test]
fn a_token_for_another_filter_is_refused_and_says_so() {
    let token = issue(PRODUCT_ID, &statuses(&["ACTIVE"]), "c1");

    for other in [statuses(&[]), statuses(&["DRAFT"])] {
        let error = resume(PRODUCT_ID, Some(&token), &other).expect_err("another list");

        let text = text_of(&error);
        assert_eq!(code_of(&error), codes::VALIDATION_ERROR, "{other:?}");
        assert!(text.contains("--status active"), "{text}");
    }
}

/// Anything that is not a token this command printed is an error, and says so,
/// not a quiet return to the first page. A token from `product list` has no
/// product in front, so it is one of these.
#[test]
fn a_token_this_command_did_not_print_is_refused() {
    for token in [
        "",
        "   ",
        "garbage",
        "|c1",
        "|",
        PRODUCT_ID,
        &format!("{PRODUCT_ID}|"),
        &format!("{PRODUCT_ID}|c1"),
        &format!("{PRODUCT_ID}||"),
        &format!("not-a-product|{}", issue_token(&[], "c1")),
        &issue_token(&[], "c1"),
    ] {
        let error = resume(PRODUCT_ID, Some(token), &[]).expect_err(&format!("{token:?}"));

        let text = text_of(&error);
        assert_eq!(code_of(&error), codes::VALIDATION_ERROR, "{token:?}");
        assert!(
            text.contains("the --continue token is invalid"),
            "{token:?}: {text}"
        );
        assert!(text.contains("leave --continue off"), "{token:?}: {text}");
    }
}

/// The API's cursor is opaque and may contain anything, including the separator.
#[test]
fn a_cursor_containing_the_separator_survives_the_round_trip() {
    for cursor in ["a|b", "||", "x|", "=="] {
        let token = issue(PRODUCT_ID, &[], cursor);

        assert_eq!(
            resume(PRODUCT_ID, Some(&token), &[]).expect("round trips"),
            Some(cursor.to_owned()),
            "{cursor:?}"
        );
    }
}

/// The product in a token is compared as the same product however its id was
/// written when the page was asked for.
#[tokio::test]
async fn a_token_follows_the_product_however_its_id_is_written() {
    let server = MockServer::start_async().await;
    serve_chain(
        &server,
        vec![answer(&["a"], Some("c1"), 2), answer(&["b"], None, 2)],
    )
    .await;

    let first = run(&server, &args(&PRODUCT_ID.to_uppercase(), &[]), None, 1)
        .await
        .expect("a page");
    let token = first.metadata.cursor.expect("a cursor").continue_from;
    let second = run(&server, &args(PRODUCT_ID, &[]), token.as_deref(), 1)
        .await
        .expect("the next page");

    assert_eq!(codes_of(&second), ["b"]);
}

// --- before anything is requested -----------------------------------------

/// A bad product id or token is refused before the API is connected to, so it
/// costs no request and does not need a sign-in.
#[tokio::test]
async fn a_bad_product_id_or_token_never_reaches_the_api() {
    let server = MockServer::start_async().await;
    let mock = server
        .mock_async(|when, then| {
            when.method(POST);
            then.status(200).json_body(answer(&["a"], None, 1));
        })
        .await;
    let connected = Cell::new(false);

    for (product, token) in [
        ("not-a-uuid", None),
        ("", None),
        (PRODUCT_ID, Some("garbage")),
        (PRODUCT_ID, Some("")),
    ] {
        let error = list(&args(product, &[]), token, 25, "ote", || {
            connected.set(true);
            let client = client_for(&server);
            async move { Ok(client) }
        })
        .await
        .expect_err("refused");

        assert_eq!(
            code_of(&error),
            codes::VALIDATION_ERROR,
            "{product:?} {token:?}"
        );
    }

    assert!(!connected.get(), "the API was connected to");
    assert_eq!(mock.calls_async().await, 0);
}

// --- the command's shape --------------------------------------------------

#[test]
fn the_command_pages_with_a_cursor_not_an_offset() {
    let spec = command().spec;

    assert_eq!(spec.cursor, Some(CursorConfig::new(25, 100)));
    assert!(spec.pagination.is_none(), "offset paging is not registered");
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

/// The help says which variants are listed by default, since it is what a person
/// would otherwise count and find short.
#[test]
fn the_help_says_archived_variants_are_left_out_by_default() {
    let long = command().spec.long.expect("long help");

    assert!(long.contains("Archived ones are left out"), "{long}");
    assert!(long.contains("--status archived"), "{long}");
}

/// "Show one variant" is offered when there are variants, and names the store the
/// list was for only when `--store-id` chose it.
#[test]
fn the_next_step_is_offered_only_with_a_variant_and_names_the_store_when_given() {
    let with = |store| {
        list_result(
            vec![json!({ "id": "a" })],
            CursorContinuation::done(),
            store,
        )
    };

    let given = with(Some(STORE_ID));
    let action = &given.metadata.next_actions[0];
    assert!(
        action
            .command
            .ends_with("product variant get <variant-id> --store-id <store-id>"),
        "{}",
        action.command
    );
    assert_eq!(action.params["store-id"].value.as_deref(), Some(STORE_ID));
    assert!(action.params["variant-id"].required);
    assert_eq!(action.params["variant-id"].value, None);

    let selected = with(None);
    assert!(
        !selected.metadata.next_actions[0]
            .command
            .contains("--store-id")
    );
    assert!(
        list_result(vec![], CursorContinuation::done(), None)
            .metadata
            .next_actions
            .is_empty()
    );
}

// --- what is shown --------------------------------------------------------

#[tokio::test]
async fn variants_are_shown_in_merchant_terms() {
    let server = MockServer::start_async().await;
    serve(&server, answer(&["a"], None, 1)).await;

    let result = run(&server, &args(PRODUCT_ID, &[]), None, 25)
        .await
        .expect("a page");

    let shown = &result.data[0];
    assert_eq!(shown["code"], "a");
    assert_eq!(shown["weight"], 1.5);
    assert_eq!(shown["unitOfWeight"], "KG");
    assert_eq!(shown["ships"], true);
    assert!(shown.get("disableShipping").is_none(), "{shown}");
    assert!(
        shown.get("sku").is_none() && shown.get("skuGroup").is_none(),
        "{shown}"
    );
}

/// The API stores whether shipping is switched off. A variant that ships is shown
/// as shipping, and one with shipping switched off as not.
#[tokio::test]
async fn shipping_is_shown_the_right_way_round() {
    for (disabled, ships) in [
        (json!(false), json!(true)),
        (json!(true), json!(false)),
        (Value::Null, Value::Null),
    ] {
        let mut shipped = node("a");
        shipped["disableShipping"] = disabled.clone();
        let server = MockServer::start_async().await;
        serve(
            &server,
            json!({ "data": { "skuGroup": { "id": PRODUCT_ID, "skus": {
                "totalCount": 1,
                "pageInfo": { "hasNextPage": false, "endCursor": null },
                "edges": [{ "node": shipped }]
            } } } }),
        )
        .await;

        let result = run(&server, &args(PRODUCT_ID, &[]), None, 25)
            .await
            .expect("a page");

        assert_eq!(result.data[0]["ships"], ships, "disableShipping={disabled}");
    }
}

#[tokio::test]
async fn every_default_field_is_one_the_command_emits() {
    let server = MockServer::start_async().await;
    serve(&server, answer(&["a"], None, 1)).await;
    let result = run(&server, &args(PRODUCT_ID, &[]), None, 25)
        .await
        .expect("a page");
    let mut data = result.data.clone();
    let fields = command().spec.default_fields.expect("default fields");

    apply_pipeline(
        &mut data,
        &PipelineOpts {
            fields: fields.clone(),
            fields_are_default: true,
            ..PipelineOpts::default()
        },
    )
    .expect("the default projection applies");

    for field in fields.split(',') {
        assert!(
            data[0].get(field).is_some_and(|v| !v.is_null()),
            "{field} is a default field but is missing from the output: {data}"
        );
    }
}

#[tokio::test]
async fn the_advertised_fields_match_what_the_command_emits() {
    let server = MockServer::start_async().await;
    serve(&server, answer(&["a"], None, 1)).await;
    let result = run(&server, &args(PRODUCT_ID, &[]), None, 25)
        .await
        .expect("a page");
    let mut emitted: Vec<&str> = result.data[0]
        .as_object()
        .expect("object")
        .keys()
        .map(String::as_str)
        .collect();
    let mut advertised: Vec<&str> = VariantListItem::fields().iter().map(|f| f.name).collect();
    emitted.sort_unstable();
    advertised.sort_unstable();

    assert_eq!(advertised, emitted);
}

#[tokio::test]
async fn the_list_renders_for_a_person_in_merchant_terms() {
    let server = MockServer::start_async().await;
    serve(&server, answer(&["a"], None, 1)).await;
    let result = run(&server, &args(PRODUCT_ID, &[]), None, 25)
        .await
        .expect("a page");

    let rendered = preview_human_view(result.data, &view_columns());

    for heading in ["CODE", "NAME", "STATUS", "WEIGHT", "UNIT", "SHIPS"] {
        assert!(rendered.contains(heading), "{heading} missing: {rendered}");
    }
    assert!(rendered.contains("1.5"), "{rendered}");
    for jargon in ["SKU", "sku", "{\"", "disableShipping"] {
        assert!(!rendered.contains(jargon), "{jargon} leaked: {rendered}");
    }
}

#[test]
fn every_column_is_a_field_the_command_advertises() {
    let advertised: Vec<&str> = VariantListItem::fields().iter().map(|f| f.name).collect();
    for column in view_columns() {
        assert!(
            advertised.contains(&column.field.as_str()),
            "{} is a column but not a field",
            column.field
        );
    }
}

/// What `get`, `update` and `archive` take is the variant's id, and the code beside
/// it looks like something that could be. The id comes first, in the columns and
/// in the default fields, and is never hidden or cut short on a narrow terminal,
/// where a cut id cannot be pasted into the next command.
#[test]
fn the_id_is_the_first_column_and_is_never_hidden_or_cut_short() {
    let columns = view_columns();

    assert_eq!(columns[0].field, "id");
    assert!(
        columns[0].essential,
        "the id has to survive a narrow terminal"
    );
    assert!(
        columns.iter().skip(1).all(|column| !column.essential),
        "only the id is essential: the rest give way to it"
    );
    let defaults = command().spec.default_fields.expect("default fields");
    assert_eq!(defaults.split(',').next(), Some("id"), "{defaults}");
}

#[tokio::test]
async fn the_list_shows_the_id_before_the_code() {
    let server = MockServer::start_async().await;
    serve(&server, answer(&["a"], None, 1)).await;
    let result = run(&server, &args(PRODUCT_ID, &[]), None, 25)
        .await
        .expect("a page");

    let rendered = preview_human_view(result.data, &view_columns());

    let header = rendered.lines().next().expect("a header");
    let id = header.find("ID").expect("an ID heading");
    let code = header.find("CODE").expect("a CODE heading");
    assert!(id < code, "the id comes first: {header}");
    assert!(header.trim_start().starts_with("ID"), "{header}");
}

/// A listing's rows say `name` for what customers see and `handle` for the
/// identifier, and not `label`, in the data, the schema and the table.
#[tokio::test]
async fn the_list_calls_the_display_text_name_and_has_no_label() {
    let server = MockServer::start_async().await;
    serve(&server, answer(&["a"], None, 1)).await;
    let result = run(&server, &args(PRODUCT_ID, &[]), None, 25)
        .await
        .expect("a page");

    let shown = &result.data[0];
    assert_eq!(shown["name"], "Variant a");
    assert_eq!(shown["handle"], "name-a");
    assert!(shown.get("label").is_none(), "{shown}");
    let advertised: Vec<&str> = VariantListItem::fields().iter().map(|f| f.name).collect();
    assert!(advertised.contains(&"name") && advertised.contains(&"handle"));
    assert!(!advertised.contains(&"label"), "{advertised:?}");
    let columns = view_columns();
    assert!(
        columns
            .iter()
            .any(|c| c.field == "name" && c.header == "Name")
    );
    assert!(
        command()
            .spec
            .default_fields
            .expect("default fields")
            .split(',')
            .any(|field| field == "name"),
    );
}

/// Two variants can share a name, and the handle is what tells them apart, so the
/// list can show it and shows it by default.
#[test]
fn the_list_can_show_the_handle_and_does_by_default() {
    let columns = view_columns();
    assert!(
        columns
            .iter()
            .any(|c| c.field == "handle" && c.header == "Handle")
    );
    let defaults = command().spec.default_fields.expect("default fields");
    assert!(
        defaults.split(',').any(|field| field == "handle"),
        "{defaults}"
    );
    let advertised: Vec<&str> = VariantListItem::fields().iter().map(|f| f.name).collect();
    assert!(advertised.contains(&"handle"));
}

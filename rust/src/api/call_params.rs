//! Parameter handling for `api call`: `--param` routing by the operation's
//! declared locations, required-value validation, and query-string assembly.

use cli_engine::CliCoreError;
use serde_json::Value;

use super::catalog::Endpoint;
use super::http::split_kv;

/// `--param name=value` pairs partitioned by where they belong in the request,
/// per the resolved operation's declared parameters.
#[derive(Debug, Default, PartialEq)]
pub(super) struct PartitionedParams {
    pub(super) path: Vec<(String, String)>,
    pub(super) query: Vec<(String, String)>,
    pub(super) header: Vec<(String, String)>,
    pub(super) body: Vec<(String, String)>,
}

/// Parses `--param NAME=VALUE` and routes each by `ep`'s declared parameter
/// locations — mode-agnostic: `ep` is `None` for an unmatched literal path,
/// in which case every value becomes a body field, same as `--field`. A
/// name matching nothing declared also becomes a body field — REST
/// `requestBody` properties aren't enumerated the way `ep.parameters` is, so
/// (like `--field`) there's no reliable way to distinguish "body field" from
/// "typo" by name alone.
pub(super) fn partition_call_params(
    ep: Option<&Endpoint>,
    param: &[String],
) -> Result<PartitionedParams, CliCoreError> {
    let mut parts = PartitionedParams::default();
    for raw in param {
        let (name, value) = split_kv(raw).ok_or_else(|| {
            crate::error::GddyError::validation(format!(
                "invalid --param '{raw}': expected name=value"
            ))
            .into_cli_error()
        })?;
        let location = ep.and_then(|ep| {
            ep.parameters
                .iter()
                .find(|p| p.get("name").and_then(Value::as_str) == Some(name))
                .or_else(|| {
                    // HTTP header names are case-insensitive (RFC 9110), so
                    // e.g. `--param idempotency-key=...` should still match
                    // a declared `Idempotency-Key` header/cookie parameter,
                    // even though path/query names are exact-case.
                    ep.parameters.iter().find(|p| {
                        matches!(
                            p.get("in").and_then(Value::as_str),
                            Some("header" | "cookie")
                        ) && p
                            .get("name")
                            .and_then(Value::as_str)
                            .is_some_and(|n| n.eq_ignore_ascii_case(name))
                    })
                })
                .and_then(|p| p.get("in").and_then(Value::as_str))
        });
        match location {
            Some("path") => parts.path.push((name.to_owned(), value.to_owned())),
            Some("query") => parts.query.push((name.to_owned(), value.to_owned())),
            Some("header" | "cookie") => parts.header.push((name.to_owned(), value.to_owned())),
            _ => parts.body.push((name.to_owned(), value.to_owned())),
        }
    }
    Ok(parts)
}

/// Query parameter names already present in a literal path's own `?...`
/// suffix (e.g. `/v1/foo?limit=10`) — the literal-path analog of a path
/// template's `{name}` placeholder already being filled in with a concrete
/// value: the caller has already supplied it, so required-value validation
/// shouldn't ask for it again via `--param`.
pub(super) fn existing_query_param_names(path: &str) -> Vec<&str> {
    let Some((_, query)) = path.split_once('?') else {
        return Vec::new();
    };
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| pair.split('=').next().unwrap_or(pair))
        .collect()
}

/// Every parameter `ep` declares required (any location) must be satisfied
/// by something — a routed `--param` value; for `path`, its `{name}`
/// placeholder no longer being present in `path` (substituted by `--param`,
/// or the caller already passed a literal path with the value filled in);
/// for `query`, the name already present in `path`'s own `?...` suffix; for
/// `header`/`cookie`, a matching entry in `headers` (from `--header` or a
/// routed `--param`). Batches every unsatisfied name into one error, mirroring
/// `build_graphql_call`'s missing-required check (`graphql/call.rs`). Body
/// location isn't enforced — same as `--field` never validating the body
/// against a schema.
pub(super) fn validate_required_params(
    ep: &Endpoint,
    path: &str,
    parts: &PartitionedParams,
    headers: &[(String, String)],
) -> Result<(), CliCoreError> {
    let existing_query = existing_query_param_names(path);
    let missing: Vec<&str> = ep
        .parameters
        .iter()
        .filter(|p| p.get("required").and_then(Value::as_bool).unwrap_or(false))
        .filter_map(|p| {
            let name = p.get("name").and_then(Value::as_str)?;
            let satisfied = match p.get("in").and_then(Value::as_str) {
                Some("path") => !path.contains(&format!("{{{name}}}")),
                Some("query") => {
                    parts.query.iter().any(|(n, _)| n == name) || existing_query.contains(&name)
                }
                Some("header" | "cookie") => {
                    headers.iter().any(|(n, _)| n.eq_ignore_ascii_case(name))
                }
                _ => true,
            };
            (!satisfied).then_some(name)
        })
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    Err(crate::error::GddyError::validation(format!(
        "missing required --param value(s) for {}: {}",
        ep.operation_id,
        missing.join(", "),
    ))
    .with_fix(format!("Run: gddy api operation get {}", ep.operation_id))
    .into_cli_error())
}

/// Appends `query` to `url` as URL-encoded query-string pairs. A no-op (and
/// no parse attempt) when `query` is empty, so an unmatched/query-param-free
/// call never risks failing on an otherwise-valid `url`.
pub(super) fn append_query(url: &str, query: &[(String, String)]) -> Result<String, CliCoreError> {
    if query.is_empty() {
        return Ok(url.to_owned());
    }
    let mut parsed = url::Url::parse(url).map_err(|e| {
        crate::error::GddyError::validation(format!("invalid URL '{url}': {e}")).into_cli_error()
    })?;
    {
        let mut qp = parsed.query_pairs_mut();
        for (k, v) in query {
            qp.append_pair(k, v);
        }
    }
    Ok(parsed.to_string())
}

#[cfg(test)]
mod tests {
    use super::{
        Endpoint, PartitionedParams, append_query, partition_call_params, validate_required_params,
    };

    fn endpoint_fixture(json: &str) -> Endpoint {
        serde_json::from_str(json).expect("valid endpoint fixture")
    }

    #[test]
    fn partition_call_params_routes_by_declared_location() {
        let ep = endpoint_fixture(
            r#"{
                "operationId": "testOp",
                "method": "POST",
                "path": "/things/{thingId}",
                "summary": "",
                "parameters": [
                    {"name": "thingId", "in": "path", "required": true},
                    {"name": "filter", "in": "query", "required": false},
                    {"name": "x-trace-id", "in": "header", "required": false}
                ]
            }"#,
        );
        let parts = partition_call_params(
            Some(&ep),
            &[
                "thingId=abc".to_owned(),
                "filter=active".to_owned(),
                "x-trace-id=t1".to_owned(),
                "note=hello".to_owned(),
            ],
        )
        .expect("valid args");
        assert_eq!(parts.path, vec![("thingId".to_owned(), "abc".to_owned())]);
        assert_eq!(
            parts.query,
            vec![("filter".to_owned(), "active".to_owned())]
        );
        assert_eq!(
            parts.header,
            vec![("x-trace-id".to_owned(), "t1".to_owned())]
        );
        assert_eq!(parts.body, vec![("note".to_owned(), "hello".to_owned())]);
    }

    /// HTTP header names are case-insensitive (RFC 9110) — a `--param` with
    /// different casing than the declared header parameter must still route
    /// to `header`, not fall through to the body.
    #[test]
    fn partition_call_params_routes_a_header_case_insensitively() {
        let ep = endpoint_fixture(
            r#"{
                "operationId": "testOp",
                "method": "PUT",
                "path": "/things",
                "summary": "",
                "parameters": [
                    {"name": "Idempotency-Key", "in": "header", "required": true}
                ]
            }"#,
        );
        let parts = partition_call_params(Some(&ep), &["idempotency-key=abc".to_owned()])
            .expect("valid args");
        assert!(parts.body.is_empty(), "must not fall through to the body");
        assert_eq!(
            parts.header,
            vec![("idempotency-key".to_owned(), "abc".to_owned())]
        );
    }

    /// No matched endpoint (e.g. an unmatched literal path) means no
    /// declared parameters to route against — every `--param` falls through
    /// to the body, same permissiveness as `--field`.
    #[test]
    fn partition_call_params_with_no_endpoint_routes_everything_to_body() {
        let parts =
            partition_call_params(None, &["a=1".to_owned(), "b=2".to_owned()]).expect("valid args");
        assert!(parts.path.is_empty());
        assert!(parts.query.is_empty());
        assert!(parts.header.is_empty());
        assert_eq!(
            parts.body,
            vec![
                ("a".to_owned(), "1".to_owned()),
                ("b".to_owned(), "2".to_owned())
            ]
        );
    }

    #[test]
    fn partition_call_params_rejects_a_malformed_pair() {
        let ep = endpoint_fixture(
            r#"{"operationId": "testOp", "method": "GET", "path": "/things", "summary": ""}"#,
        );
        let err = partition_call_params(Some(&ep), &["no-equals-sign".to_owned()])
            .expect_err("must reject a value with no '='");
        assert!(err.to_string().contains("expected name=value"), "{err}");
    }

    #[test]
    fn validate_required_params_batches_every_missing_name() {
        let ep = endpoint_fixture(
            r#"{
                "operationId": "testOp",
                "method": "POST",
                "path": "/things/{thingId}",
                "summary": "",
                "parameters": [
                    {"name": "thingId", "in": "path", "required": true},
                    {"name": "x-trace-id", "in": "header", "required": true}
                ]
            }"#,
        );
        let err =
            validate_required_params(&ep, &ep.path.clone(), &PartitionedParams::default(), &[])
                .expect_err("both required params are missing");
        let msg = err.to_string();
        assert!(msg.contains("thingId"), "{msg}");
        assert!(msg.contains("x-trace-id"), "{msg}");
    }

    /// A literal path that already has a required path param's value
    /// filled in (no `{name}` placeholder left) satisfies it without any
    /// `--param` — the literal-path analog of substituting one in.
    #[test]
    fn validate_required_params_path_satisfied_by_an_already_filled_in_literal_path() {
        let ep = endpoint_fixture(
            r#"{
                "operationId": "testOp",
                "method": "PUT",
                "path": "/things/{thingId}",
                "summary": "",
                "parameters": [
                    {"name": "thingId", "in": "path", "required": true}
                ]
            }"#,
        );
        validate_required_params(&ep, "/things/abc123", &PartitionedParams::default(), &[])
            .expect("thingId's placeholder is already filled in, no --param needed");
    }

    /// A required query param already present in a literal path's own
    /// `?...` suffix satisfies it without `--param` — otherwise a caller who
    /// already fully specifies their own query string would be newly
    /// rejected by validation that didn't exist before `--param` did.
    #[test]
    fn validate_required_params_query_satisfied_by_an_existing_query_string() {
        let ep = endpoint_fixture(
            r#"{
                "operationId": "testOp",
                "method": "GET",
                "path": "/things",
                "summary": "",
                "parameters": [
                    {"name": "filter", "in": "query", "required": true}
                ]
            }"#,
        );
        validate_required_params(
            &ep,
            "/things?filter=active",
            &PartitionedParams::default(),
            &[],
        )
        .expect("filter is already present in the literal path's query string");
    }

    /// A required header satisfied by a plain `--header` flag (not routed
    /// through `--param`) counts — `headers` is the merged `--header` +
    /// `--param`-routed-header list, so either channel satisfies it.
    #[test]
    fn validate_required_params_header_satisfied_by_a_header_flag() {
        let ep = endpoint_fixture(
            r#"{
                "operationId": "testOp",
                "method": "PUT",
                "path": "/things",
                "summary": "",
                "parameters": [
                    {"name": "Idempotency-Key", "in": "header", "required": true}
                ]
            }"#,
        );
        let headers = vec![("Idempotency-Key".to_owned(), "abc".to_owned())];
        validate_required_params(&ep, "/things", &PartitionedParams::default(), &headers)
            .expect("Idempotency-Key was supplied via a plain --header flag");
    }

    /// Header names are case-insensitive (RFC 9110) — a required
    /// `Idempotency-Key` is satisfied by a differently-cased `--header`
    /// entry too, not just an exact-case match.
    #[test]
    fn validate_required_params_header_satisfied_case_insensitively() {
        let ep = endpoint_fixture(
            r#"{
                "operationId": "testOp",
                "method": "PUT",
                "path": "/things",
                "summary": "",
                "parameters": [
                    {"name": "Idempotency-Key", "in": "header", "required": true}
                ]
            }"#,
        );
        let headers = vec![("idempotency-key".to_owned(), "abc".to_owned())];
        validate_required_params(&ep, "/things", &PartitionedParams::default(), &headers)
            .expect("differently-cased header name still satisfies the requirement");
    }

    #[test]
    fn append_query_is_a_no_op_for_no_query_params() {
        assert_eq!(
            append_query("https://example.com/foo", &[]).expect("no-op"),
            "https://example.com/foo"
        );
    }

    #[test]
    fn append_query_encodes_multiple_pairs() {
        let url = append_query(
            "https://example.com/foo",
            &[
                ("a".to_owned(), "1".to_owned()),
                ("b".to_owned(), "hello world".to_owned()),
            ],
        )
        .expect("valid url");
        assert_eq!(url, "https://example.com/foo?a=1&b=hello+world");
    }
}

//! Identify Hosting execution requests before rendering or transport logging.

use hosting_client::execution_transport::{Route, route};
use reqwest::Method;
use serde_json::Value;

use super::catalog::{Domain, Endpoint, catalog, resolve_operation};

/// A redirect can forward request data from an unrelated initial URL, after
/// the engine has chosen which arguments to include in verbose metadata.
pub(crate) fn should_redact_call_arguments(
    endpoint: &str,
    method: &str,
    args: &serde_json::Map<String, Value>,
) -> bool {
    if endpoint.starts_with('/')
        || ["body", "file", "field", "param", "header"]
            .iter()
            .any(|name| match args.get(*name) {
                Some(Value::String(_)) => true,
                Some(Value::Array(values)) => !values.is_empty(),
                _ => false,
            })
    {
        return true;
    }
    let Ok(method) = method.parse::<Method>() else {
        return true;
    };
    resolve_operation(catalog(), endpoint, None).map_or(true, |matched| {
        hosting_catalog_route(&method, Some(matched)).is_some()
    })
}

pub(super) fn request_execution_route(method: &Method, path: &str) -> Option<Route> {
    // HEAD and other method overrides on execution routes still need redaction.
    route(method, path).or_else(|| route(&Method::GET, path))
}

pub(super) fn hosting_catalog_route(
    method: &Method,
    matched: Option<(&Domain, &Endpoint)>,
) -> Option<Route> {
    // A Hosting catalog path is relative to its service base. Use its
    // canonical prefix even when a local override uses a different prefix.
    matched
        .filter(|(domain, _)| domain.name == "hosting")
        .and_then(|(_, op)| {
            let path = format!("/v1/hosting{}", op.path);
            request_execution_route(method, &path)
        })
}

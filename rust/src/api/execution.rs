//! Identify Hosting execution requests before rendering or transport logging.

use hosting_client::execution_transport::{Route, route};
use reqwest::{Method, Url};

use super::catalog::{Domain, Endpoint, catalog, locate_by_path, resolve_operation};

/// Protect execution arguments before the engine can attach them to an error.
pub(crate) fn should_redact_call_arguments(endpoint: &str, method: &str) -> bool {
    let Ok(parsed_method) = method.parse::<Method>() else {
        // Invalid methods fail before routing, while the engine still has the
        // full body and parameters available for verbose error metadata.
        return true;
    };
    let resolved = if endpoint.starts_with('/') {
        // Parse as an absolute URL just as the HTTP client does. The origin
        // is only a parser anchor. It preserves the leading slash, resolves
        // dot segments, and keeps the fragment and query out of the path.
        let Ok(url) = Url::parse(&format!("https://catalog.invalid{endpoint}")) else {
            return true;
        };
        let path = url.path();
        if route(&parsed_method, path).is_some() || route(&Method::GET, path).is_some() {
            return true;
        }
        let literal = endpoint.split_once('?').map_or(endpoint, |(path, _)| path);
        locate_by_path(catalog(), literal, method).and_then(|matched| {
            if matched.is_some() || literal == path {
                Ok(matched)
            } else {
                locate_by_path(catalog(), path, method)
            }
        })
    } else {
        resolve_operation(catalog(), endpoint, None).map(Some)
    };
    // The handler reports resolution errors with the engine's argument
    // metadata still available. Protect it when there is no certain route.
    let Ok(matched) = resolved else {
        return true;
    };
    hosting_catalog_route(&parsed_method, matched).is_some()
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
            // HEAD and other method overrides on execution routes still need redaction.
            route(method, &path).or_else(|| route(&Method::GET, &path))
        })
}

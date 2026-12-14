//! Identify Hosting execution requests before rendering or transport logging.

use hosting_client::execution_transport::{Route, route};
use reqwest::{Method, Url};

use super::{
    call::CallTarget,
    catalog::{Domain, Endpoint},
};

/// Protect execution arguments before the engine can attach them to an error.
pub(crate) fn should_redact_call_arguments(
    endpoint: &str,
    method: &str,
    params: &[String],
    env: &str,
) -> bool {
    let Ok(parsed_method) = method.parse::<Method>() else {
        // Invalid methods fail before routing, while the engine still has the
        // full body and parameters available for verbose error metadata.
        return true;
    };
    // The handler reports resolution errors with the engine's argument
    // metadata still available. Protect it when there is no certain route.
    let Ok(target) = CallTarget::resolve(endpoint, method, params) else {
        return true;
    };
    if hosting_catalog_route(&parsed_method, target.catalog_match).is_some() {
        return true;
    }
    // A custom base can contribute segments of the execution route. Check
    // the same composed URL the handler sends, with normal URL resolution.
    let Ok(raw_url) = target.url(env) else {
        return true;
    };
    let Ok(url) = Url::parse(&raw_url) else {
        return true;
    };
    route(&parsed_method, url.path()).is_some() || route(&Method::GET, url.path()).is_some()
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

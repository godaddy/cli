//! Identify Hosting execution requests before rendering or transport logging.

use hosting_client::execution_transport::{Route, route, route_at_base};
use reqwest::{Method, Url};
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

#[derive(Clone, Default)]
pub(super) struct ExecutionRoutes {
    hosting_base: Option<Url>,
    catalog_route: Option<Route>,
}

impl ExecutionRoutes {
    pub(super) fn for_environment(
        env: &str,
        method: &Method,
        matched: Option<(&Domain, &Endpoint)>,
    ) -> Self {
        let hosting_base = catalog()
            .iter()
            .find(|domain| domain.name == "hosting")
            .and_then(|domain| {
                let base = crate::environments::resolve_catalog_base_url(
                    &domain.name,
                    &domain.base_url,
                    env,
                );
                Url::parse(&base).ok()
            });
        Self {
            hosting_base,
            catalog_route: hosting_catalog_route(method, matched),
        }
    }

    pub(super) fn initial_route(&self, method: &Method, url: &Url) -> Option<Route> {
        self.route(method, url).or(self.catalog_route)
    }

    pub(super) fn route(&self, method: &Method, url: &Url) -> Option<Route> {
        let classify = |method| {
            route(method, url.path()).or_else(|| {
                self.hosting_base
                    .as_ref()
                    .and_then(|base| route_at_base(method, url, base))
            })
        };
        classify(method).or_else(|| classify(&Method::GET))
    }
}

fn hosting_catalog_route(method: &Method, matched: Option<(&Domain, &Endpoint)>) -> Option<Route> {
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

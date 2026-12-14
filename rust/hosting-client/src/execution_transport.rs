//! Metadata shared by generated and generic calls to the execution routes.

use std::{cell::RefCell, future::Future};

use reqwest::{
    Method, Request, StatusCode, Url,
    header::{HeaderMap, HeaderValue},
};

pub const REQUEST_ID: &str = "x-request-id";

#[derive(Clone, Copy)]
pub enum Route {
    Runners,
    List,
    Submit,
    Detail,
    Output,
}

impl Route {
    pub const fn template(self) -> &'static str {
        match self {
            Self::Runners => "/v1/hosting/apps/{appId}/execution-runners",
            Self::List | Self::Submit => "/v1/hosting/apps/{appId}/executions",
            Self::Detail => "/v1/hosting/apps/{appId}/executions/{executionId}",
            Self::Output => "/v1/hosting/apps/{appId}/executions/{executionId}/output",
        }
    }
}

/// Classify the resolved request, regardless of how the caller selected it.
/// Match the route at the end of the path to allow a proxy's base URL prefix.
/// Decode the routing words too, in case an intermediary decodes path escapes.
pub fn route(method: &Method, path: &str) -> Option<Route> {
    route_segments(method, path).or_else(|| {
        let decoded = percent_encoding::percent_decode_str(path)
            .decode_utf8()
            .ok()?;
        route_segments(method, &decoded)
    })
}

/// Recognize execution routes below a configured Hosting service base.
pub fn route_at_base(method: &Method, url: &Url, base: &Url) -> Option<Route> {
    if url.origin() != base.origin() {
        return None;
    }
    let classify = |path: &str, prefix: &str| {
        let mut remaining = path.split('/').filter(|part| !part.is_empty());
        for part in prefix.split('/').filter(|part| !part.is_empty()) {
            if remaining.next() != Some(part) {
                return None;
            }
        }
        relative_route(method, &remaining.collect::<Vec<_>>())
    };
    classify(url.path(), base.path()).or_else(|| {
        let path = percent_encoding::percent_decode_str(url.path())
            .decode_utf8()
            .ok()?;
        let prefix = percent_encoding::percent_decode_str(base.path())
            .decode_utf8()
            .ok()?;
        classify(&path, &prefix)
    })
}

fn route_segments(method: &Method, path: &str) -> Option<Route> {
    let segments: Vec<_> = path.split('/').filter(|part| !part.is_empty()).collect();
    let prefix = segments
        .windows(2)
        .rposition(|parts| parts == ["v1", "hosting"])?;
    relative_route(method, &segments[prefix + 2..])
}

fn relative_route(method: &Method, parts: &[&str]) -> Option<Route> {
    match (method.as_str(), parts) {
        ("GET", ["apps", _, "execution-runners"]) => Some(Route::Runners),
        ("GET", ["apps", _, "executions"]) => Some(Route::List),
        ("POST", ["apps", _, "executions"]) => Some(Route::Submit),
        ("GET", ["apps", _, "executions", _]) => Some(Route::Detail),
        ("GET", ["apps", _, "executions", _, "output"]) => Some(Route::Output),
        _ => None,
    }
}

pub fn request_id(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(REQUEST_ID)
        .and_then(|id| id.to_str().ok())
        .filter(|id| {
            !id.is_empty()
                && id.len() <= 128
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        })
}

pub fn trace_headers(headers: &HeaderMap, fallback: Option<&HeaderValue>) -> HeaderMap {
    let mut safe = HeaderMap::new();
    if let Some(id) = request_id(headers)
        .and_then(|_| headers.get(REQUEST_ID))
        .or(fallback)
    {
        safe.insert(REQUEST_ID, id.clone());
    }
    safe
}

pub fn trace_request(request: &Request, template: &str) -> Request {
    let mut url = request.url().clone();
    let _ = url.set_username("");
    let _ = url.set_password(None);
    url.set_path(template);
    url.set_query(None);
    url.set_fragment(None);
    let mut safe = Request::new(request.method().clone(), url);
    *safe.headers_mut() = trace_headers(request.headers(), None);
    safe
}

pub struct ResponseMetadata {
    pub status: Option<StatusCode>,
    pub headers: HeaderMap,
    pub request_id: HeaderValue,
}

tokio::task_local! {
    static METADATA: RefCell<ResponseMetadata>;
}

/// Progenitor's payload decode errors omit the response headers. Capture them
/// in its transport hook before decoding, including when a decode fails.
pub async fn with_response_metadata<T>(
    request_id: HeaderValue,
    operation: impl Future<Output = T>,
) -> (T, ResponseMetadata) {
    let metadata = ResponseMetadata {
        status: None,
        headers: HeaderMap::new(),
        request_id,
    };
    METADATA
        .scope(RefCell::new(metadata), async {
            let result = operation.await;
            let metadata = METADATA.with(|metadata| {
                let mut metadata = metadata.borrow_mut();
                ResponseMetadata {
                    status: metadata.status.take(),
                    headers: std::mem::take(&mut metadata.headers),
                    request_id: metadata.request_id.clone(),
                }
            });
            (result, metadata)
        })
        .await
}

pub(super) fn prepare(request: &mut Request, template: &str) {
    let _ = METADATA.try_with(|metadata| {
        request
            .headers_mut()
            .insert(REQUEST_ID, metadata.borrow().request_id.clone());
    });
    generated_client_support::notify_request(&trace_request(request, template));
}

pub(super) fn execution_response_headers(
    status: StatusCode,
    headers: &HeaderMap,
    sent: Option<&HeaderValue>,
) -> HeaderMap {
    let _ = METADATA.try_with(|metadata| {
        let mut metadata = metadata.borrow_mut();
        metadata.status = Some(status);
        metadata.headers = headers.clone();
    });
    trace_headers(headers, sent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configured_base_matches_execution_paths_on_its_own_origin() {
        let base = Url::parse("https://hosting.example.test/proxy").unwrap();
        for target in [
            "https://hosting.example.test/proxy/apps/example/executions",
            "https://hosting.example.test/pr%6fxy/apps/example/%65xecutions",
        ] {
            let url = Url::parse(target).unwrap();
            assert!(matches!(
                route_at_base(&Method::POST, &url, &base),
                Some(Route::Submit)
            ));
        }
        for target in [
            "https://hosting.example.test/proxy-copy/apps/example/executions",
            "https://other.example.test/proxy/apps/example/executions",
            "https://hosting.example.test/proxy/archive/apps/example/executions",
        ] {
            let url = Url::parse(target).unwrap();
            assert!(route_at_base(&Method::POST, &url, &base).is_none());
        }
    }
}

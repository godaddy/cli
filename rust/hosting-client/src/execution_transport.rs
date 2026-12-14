//! Metadata shared by generated and generic calls to the execution routes.

use std::{cell::RefCell, future::Future};

use reqwest::{
    Method, Request, Response, StatusCode,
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
/// Decode the routing words too, in case an intermediary decodes path escapes.
pub fn route(method: &Method, path: &str) -> Option<Route> {
    route_segments(method, path).or_else(|| {
        let decoded = percent_encoding::percent_decode_str(path)
            .decode_utf8()
            .ok()?;
        route_segments(method, &decoded)
    })
}

fn route_segments(method: &Method, path: &str) -> Option<Route> {
    let segments: Vec<_> = path.split('/').filter(|part| !part.is_empty()).collect();
    match (method.as_str(), segments.as_slice()) {
        ("GET", ["v1", "hosting", "apps", _, "execution-runners"]) => Some(Route::Runners),
        ("GET", ["v1", "hosting", "apps", _, "executions"]) => Some(Route::List),
        ("POST", ["v1", "hosting", "apps", _, "executions"]) => Some(Route::Submit),
        ("GET", ["v1", "hosting", "apps", _, "executions", _]) => Some(Route::Detail),
        ("GET", ["v1", "hosting", "apps", _, "executions", _, "output"]) => Some(Route::Output),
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

pub(super) fn observe(response: &Response, sent: Option<&HeaderValue>) {
    let _ = METADATA.try_with(|metadata| {
        let mut metadata = metadata.borrow_mut();
        metadata.status = Some(response.status());
        metadata.headers = response.headers().clone();
    });
    generated_client_support::notify_response(
        response.status(),
        &trace_headers(response.headers(), sent),
        generated_client_support::WITHHELD_BODY,
    );
}

//! What the catalog client shows `--debug transport` about a response, without
//! letting that change how a response is handled.
//!
//! A success body is read anyway, so it is shown whole. An error status is
//! mapped by the status alone, so its body is read only when something is
//! listening, and then only a bounded part of it, for a bounded time: a stalled
//! or very large error body must not delay or weigh on reporting a 401 or a 5xx
//! for someone who is not debugging.

use std::time::Duration;

use cli_engine::transport::default_transport_logger;
use reqwest::Response;

/// The most of an error body that is read to be shown.
pub(super) const DIAGNOSTIC_BODY_LIMIT: usize = 64 * 1024;
/// The longest an error body is waited for.
pub(super) const DIAGNOSTIC_BODY_TIMEOUT: Duration = Duration::from_secs(2);
/// Shown in place of an error body that is not read, because nothing is showing
/// bodies.
pub(super) const WITHHELD_ERROR_BODY: &[u8] = b"<error body not read>";
/// Shown in place of a body that could not be read.
pub(super) const UNREADABLE_BODY: &[u8] = b"<response body could not be read>";

/// Whether `--debug transport` is on, which is when a body is worth reading that
/// would not be read otherwise.
pub(super) fn listening() -> bool {
    default_transport_logger().enabled()
}

/// Up to `limit` bytes of `response`'s body, waiting up to `timeout`. A body that
/// is cut off, stalls, or is longer than `limit` ends with a note saying so, so
/// that what is shown is not mistaken for the whole of it.
pub(super) async fn diagnostic_body(
    mut response: Response,
    limit: usize,
    timeout: Duration,
) -> Vec<u8> {
    let mut body = Vec::new();
    let complete = tokio::time::timeout(timeout, async {
        loop {
            match response.chunk().await {
                Ok(Some(chunk)) => {
                    body.extend_from_slice(&chunk);
                    if body.len() > limit {
                        return false;
                    }
                }
                Ok(None) => return true,
                Err(_) => return false,
            }
        }
    })
    .await
    .unwrap_or(false);
    if !complete {
        body.truncate(limit);
        body.extend_from_slice(b"\n<response body incomplete>");
    }
    body
}

#[cfg(test)]
mod tests;

//! Shared by the `template` and `widget-host` commands: the system name,
//! reading a failed API call, and rendering the service's error body.

use serde_json::Value;

pub(super) const SYSTEM: &str = "domain-connect";

/// The fix for an answer this version of gddy cannot read.
pub(super) const UPDATE_FIX: &str = "Update gddy with `gddy update apply`, then try again.";

/// The fix for a rate limit.
pub(super) const RATE_LIMIT_FIX: &str = "Too many requests. Wait a minute, then try again.";

/// A failed call, read far enough to decide what to tell the user.
pub(super) enum Failure {
    /// The service answered with a status the call does not treat as success.
    Status { status: u16, body: String },
    /// The request got no answer.
    Network(String),
    /// The answer is not in the shape this version expects.
    Unreadable(String),
}

impl Failure {
    /// Whether the service answered with this status and named the error
    /// `name` in the body. A status alone is not enough to read an answer as
    /// "not there" or "already there": anything on the way to the service can
    /// send the same status.
    pub(super) fn is(&self, status: u16, name: &str) -> bool {
        let Self::Status {
            status: actual,
            body,
        } = self
        else {
            return false;
        };
        *actual == status
            && serde_json::from_str::<Value>(body)
                .ok()
                .is_some_and(|error| error.get("name").and_then(Value::as_str) == Some(name))
    }
}

/// Reads a failed call's response, so the service's own message is not lost.
pub(super) async fn failure(error: domains_client::Error<()>) -> Failure {
    match error {
        domains_client::Error::UnexpectedResponse(response) => {
            let status = response.status().as_u16();
            let body = response.text().await.unwrap_or_default();
            Failure::Status { status, body }
        }
        domains_client::Error::CommunicationError(error) => Failure::Network(error.to_string()),
        other => Failure::Unreadable(other.to_string()),
    }
}

/// The service's error body is `{name, message, details: [{field, issue,
/// description}]}`; anything else is passed through as text.
pub(super) fn describe_error_body(body: &str) -> String {
    let Ok(Value::Object(error)) = serde_json::from_str::<Value>(body) else {
        return body.trim().to_owned();
    };
    fn text(value: Option<&Value>) -> Option<&str> {
        value.and_then(Value::as_str).filter(|s| !s.is_empty())
    }
    let mut lines = Vec::new();
    match (text(error.get("name")), text(error.get("message"))) {
        (Some(name), Some(message)) => lines.push(format!("{name}: {message}")),
        (Some(only), None) | (None, Some(only)) => lines.push(only.to_owned()),
        (None, None) => return body.trim().to_owned(),
    }
    for detail in error
        .get("details")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let parts: Vec<&str> = ["field", "issue", "description"]
            .iter()
            .filter_map(|key| text(detail.get(*key)))
            .collect();
        if !parts.is_empty() {
            lines.push(format!("  {}", parts.join(" ")));
        }
    }
    lines.join("\n")
}

/// A client that talks to a mock server, for this module's tests.
#[cfg(test)]
pub(super) fn test_client(server: &httpmock::MockServer) -> domains_client::Client {
    domains_client::client_with_builder(
        reqwest::Client::builder(),
        &server.base_url(),
        "Bearer test-token",
        "req-1",
    )
    .expect("build client")
}

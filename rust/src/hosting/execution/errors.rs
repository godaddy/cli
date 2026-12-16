use std::time::Duration;

use hosting_client::execution_transport::request_id;
use reqwest::{StatusCode, header::HeaderMap};
use serde_json::Value;

use crate::error::GddyError;

pub(super) const ENABLE_PILOT_ACCESS: &str = "Ask your pilot coordinator to enable WordPress commands for the account that owns this site. Run gddy guide hosting-wordpress for setup instructions.";

#[derive(Debug)]
pub(crate) struct ExecutionError {
    pub(super) status: Option<StatusCode>,
    pub(super) delay: Option<Duration>,
    issues: Vec<&'static str>,
    request_id: String,
    malformed: bool,
}

// The structured issue field is the only part of the error body we use.
// Keep arbitrary server text out of diagnostics, even in that field.
pub(super) fn safe_issue(issue: &str) -> Option<&'static str> {
    [
        "APP_NOT_FOUND",
        "COMMAND_NON_ZERO_EXIT",
        "EXECUTION_CONCURRENCY_LIMIT",
        "EXECUTION_NOT_FOUND",
        "EXECUTIONS_NOT_ENABLED",
        "EXPIRED",
        "FORBIDDEN",
        "IDEMPOTENCY_IN_PROGRESS",
        "IDEMPOTENCY_KEY_MISMATCH",
        "INTERNAL_ERROR",
        "INVALID_REQUEST",
        "NOT_APPLICABLE",
        "OUTPUT_EXPIRED",
        "OUTPUT_NOT_AVAILABLE",
        "POLICY_REJECTED",
        "RATE_LIMITED",
        "TIMEOUT",
        "TRANSPORT_FAILURE",
        "UPSTREAM_UNAVAILABLE",
        "VALIDATION_ERROR",
    ]
    .into_iter()
    .find(|code| *code == issue)
}

impl ExecutionError {
    pub(crate) fn new(
        status: Option<StatusCode>,
        headers: &HeaderMap,
        sent_id: &str,
        body: Option<&[u8]>,
        malformed: bool,
    ) -> Self {
        let issues = body
            .and_then(|body| serde_json::from_slice::<Value>(body).ok())
            .and_then(|value| {
                value
                    .get("details")
                    .and_then(Value::as_array)
                    .map(|details| {
                        details
                            .iter()
                            .filter_map(|detail| safe_issue(detail.get("issue")?.as_str()?))
                            .take(8)
                            .collect()
                    })
            })
            .unwrap_or_default();
        let delay = retry_delay(headers, status == Some(StatusCode::TOO_MANY_REQUESTS));
        Self {
            status,
            delay,
            issues,
            malformed,
            request_id: request_id(headers).unwrap_or(sent_id).to_owned(),
        }
    }

    pub(super) fn has_issue(&self, issue: &str) -> bool {
        self.issues.contains(&issue)
    }

    pub(super) fn account_disabled(&self) -> bool {
        self.status == Some(StatusCode::FORBIDDEN) && self.has_issue("EXECUTIONS_NOT_ENABLED")
    }

    pub(super) fn named_cli(&self) -> GddyError {
        if self.account_disabled() {
            return GddyError::new(
                "COMMAND_UNAVAILABLE",
                format!(
                    "Live WordPress commands are disabled for this account. {}",
                    self.reason()
                ),
            )
            .with_fix(ENABLE_PILOT_ACCESS)
            .with_system("hosting")
            .with_request_id(&self.request_id);
        }
        self.cli("hosting")
    }

    fn reason(&self) -> String {
        let reason = match self.status {
            Some(status) if self.malformed => format!("Unexpected response (HTTP {status})"),
            Some(status) => format!("HTTP {status}"),
            None => "Connection to the service failed".to_owned(),
        };
        let issues = if self.issues.is_empty() {
            String::new()
        } else {
            format!(" ({})", self.issues.join(", "))
        };
        format!("{reason}{issues}.")
    }

    pub(super) fn summary(&self) -> String {
        format!("{} Request ID: {}.", self.reason(), self.request_id)
    }

    pub(crate) fn cli(&self, system: &str) -> GddyError {
        match self.status {
            Some(status) if !status.is_success() => {
                GddyError::from_status(status.as_u16(), self.reason(), system)
            }
            Some(_) => GddyError::unexpected(self.reason()).with_system(system),
            None => GddyError::network(self.reason()).with_system(system),
        }
        .with_request_id(&self.request_id)
    }
}

pub(super) fn retry_delay(headers: &HeaderMap, rate_limited: bool) -> Option<Duration> {
    let header = |name| headers.get(name)?.to_str().ok();
    if let Some(value) = header("retry-after") {
        if let Ok(seconds) = value.parse() {
            return Some(Duration::from_secs(seconds));
        }
        if let Ok(date) = chrono::DateTime::parse_from_rfc2822(value) {
            return Some(
                (date.to_utc() - chrono::Utc::now())
                    .to_std()
                    .unwrap_or_default(),
            );
        }
    }
    // The Hosting API defines RateLimit-Reset as a delay in seconds.
    if rate_limited {
        return header("ratelimit-reset")?
            .parse()
            .ok()
            .map(Duration::from_secs);
    }
    None
}

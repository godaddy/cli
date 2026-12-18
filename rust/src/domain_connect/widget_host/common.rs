//! Shared pieces of the `widget-host` commands: checking a hostname before it
//! is sent, calling the API, and reporting what happened to each hostname.

use std::borrow::Cow;
use std::collections::HashSet;
use std::fmt;

use cli_engine::{DetailedError, NextAction, TableColumn};
use domains_client::types::{DomainConnectWidgetHost, DomainConnectWidgetHostRequest};
use serde_json::{Value, json};

pub(super) use super::super::common::SYSTEM;
use super::super::common::{Failure, RATE_LIMIT_FIX, UPDATE_FIX, describe_error_body, failure};
use crate::error::{GddyError, codes};
use crate::idn::DomainForm;
use crate::next_action::next_action;

/// Where the widget's terms and conditions are published. The guide carries
/// the same link, and a test keeps the two alike.
pub(super) const TERMS_URL: &str = "https://domainconnect.godaddy.com/widget/onboard";

/// The most parts a hostname can have, counting a leading `*`.
const MAX_LABELS: usize = 10;
const MAX_LENGTH: usize = 253;

const HOSTNAME_EXAMPLE: &str =
    "Use a name like shop.example.com, or a wildcard like '*.example.com'.";

/// A hostname the service refused or could not process.
const FAILED: &str = "failed";
/// A hostname that comes after the one that stopped the run.
const NOT_TRIED: &str = "not tried";

/// The service's names for the two answers that are not failures.
const NOT_FOUND: &str = "NOT_FOUND";
const CONFLICT: &str = "CONFLICT";
/// Its names for a hostname it refuses and for an account at its limit.
const INVALID_INPUT: &str = "INVALID_INPUT";
const UNPROCESSABLE_ENTITY: &str = "UNPROCESSABLE_ENTITY";

/// Clap value parser for a hostname: a name like shop.example.com, or a
/// wildcard like *.example.com. Returns the form the service stores
/// (lowercase, punycode, no trailing dot), so a hostname typed in any form is
/// the one the list shows. Whether the name is under a domain that can be
/// registered is left to the service, which is the only one that knows.
pub(super) fn parse_hostname(raw: &str) -> Result<String, String> {
    let typed = raw.trim();
    if typed.contains(['/', ':', '@', '?', '#', '[', ']', '\\', ' ', '\t']) {
        return Err(format!(
            "{typed:?} must be a hostname on its own, without https://, a port, a path or a \
             user name. {HOSTNAME_EXAMPLE}"
        ));
    }
    let name = typed.strip_suffix('.').unwrap_or(typed);
    let (wildcard, base) = match name.strip_prefix("*.") {
        Some(base) => (true, base),
        None => (false, name),
    };
    if base.contains('*') {
        return Err(format!(
            "{typed:?} has a * in the wrong place. A wildcard is a * in place of the first part \
             of the name only, for example '*.example.com'."
        ));
    }
    if base.parse::<std::net::IpAddr>().is_ok() {
        return Err(format!("{typed:?} is an IP address. {HOSTNAME_EXAMPLE}"));
    }
    // A percent sign is checked here, since the check below would decode it.
    let base = (!base.contains('%'))
        .then(|| crate::domain::common::validate_domain_name(base).ok())
        .flatten()
        .ok_or_else(|| format!("{typed:?} is not a hostname. {HOSTNAME_EXAMPLE}"))?;
    let hostname = if wildcard { format!("*.{base}") } else { base };
    if hostname.len() > MAX_LENGTH {
        return Err(format!(
            "{typed:?} is too long. A hostname can have at most {MAX_LENGTH} characters."
        ));
    }
    if hostname.split('.').count() > MAX_LABELS {
        return Err(format!(
            "{typed:?} has too many parts. A hostname can have at most {MAX_LABELS} parts \
             separated by dots, counting a leading *."
        ));
    }
    Ok(hostname)
}

/// The hostnames in the order given, each once.
pub(super) fn unique(hostnames: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    hostnames
        .into_iter()
        .filter(|hostname| seen.insert(hostname.clone()))
        .collect()
}

pub(super) fn list_action() -> NextAction {
    next_action(
        "domain-connect widget-host list",
        "See every hostname you registered",
    )
}

/// Why a call failed.
#[derive(Debug)]
pub(super) struct Problem {
    error: GddyError,
    /// The cause is the account or the service, not this hostname, so the
    /// hostnames after it would fail the same way.
    stops: bool,
}

impl Problem {
    pub(super) fn into_cli_error(self) -> cli_engine::CliCoreError {
        self.error.into_cli_error()
    }
}

/// Which call failed. The same status means different things to each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    List,
    Find,
    Register,
    Remove,
}

/// What to tell the user about a failed call. Only the service's own answer
/// is read as being about the hostname or the limit: the same status from
/// anywhere else on the way says nothing about either.
fn problem(failure: Failure, call: Call) -> Problem {
    let refused = call != Call::List && failure.is(400, INVALID_INPUT);
    let at_limit = call == Call::Register && failure.is(422, UNPROCESSABLE_ENTITY);
    let (status, body) = match failure {
        Failure::Status { status, body } => (status, body),
        Failure::Network(message) => return stopping(GddyError::network(message)),
        Failure::Unreadable(detail) => {
            return stopping(
                GddyError::unexpected(format!(
                    "The Domain Connect service returned a response this version of gddy \
                     cannot read: {detail}"
                ))
                .with_fix(UPDATE_FIX),
            );
        }
    };
    if refused {
        // The one failure that is about the hostname itself, so the
        // hostnames after it are still tried.
        return Problem {
            error: GddyError::validation(refusal_reason(&body))
                .with_fix(format!(
                    "{HOSTNAME_EXAMPLE} The name must be under a domain that can be registered, \
                     so a public suffix, for example co.uk, isn't accepted."
                ))
                .with_system(SYSTEM),
            stops: false,
        };
    }
    if at_limit {
        return stopping(
            GddyError::new(
                codes::CONFLICT,
                "Your account has reached its limit of registered hostnames.",
            )
            .with_fix(
                "Remove a hostname you no longer need with `gddy domain-connect widget-host \
                 delete`, then try again. A wildcard, for example '*.example.com', covers \
                 every subdomain with one entry.",
            )
            .with_next_action(list_action()),
        );
    }
    let error = GddyError::from_http(status, describe_error_body(&body), SYSTEM);
    stopping(match status {
        403 => error.with_fix(
            "Your account is not allowed to manage the hostnames for the Domain Connect \
             widget. Run `gddy auth login` to sign in again, then retry.",
        ),
        404 => error.with_fix(
            "gddy could not reach the Domain Connect service. Check the selected environment \
             with `gddy env get`, or update gddy with `gddy update apply`, then try again.",
        ),
        429 => error.with_fix(RATE_LIMIT_FIX),
        _ => error,
    })
}

fn stopping(error: GddyError) -> Problem {
    Problem {
        error: error.with_system(SYSTEM),
        stops: true,
    }
}

/// Why the service refused a hostname: what it says about the field, or its
/// whole error when it says nothing about one.
fn refusal_reason(body: &str) -> String {
    let descriptions: Vec<String> = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|error| error.get("details").and_then(Value::as_array).cloned())
        .into_iter()
        .flatten()
        .filter_map(|detail| {
            detail
                .get("description")
                .and_then(Value::as_str)
                .filter(|description| !description.is_empty())
                .map(str::to_owned)
        })
        .collect();
    if descriptions.is_empty() {
        describe_error_body(body)
    } else {
        descriptions.join("; ")
    }
}

/// `GET /v2/domains/domain-connect-widget-hosts`. The list is complete; the
/// service does not page it.
pub(super) async fn list(
    client: &domains_client::Client,
) -> cli_engine::Result<Vec<DomainConnectWidgetHost>> {
    match client.list_widget_hosts_domain_connect().send().await {
        Ok(response) => Ok(response.into_inner().items),
        Err(error) => Err(problem(failure(error).await, Call::List).into_cli_error()),
    }
}

/// `GET /v2/domains/domain-connect-widget-hosts/{hostname}`: whether the
/// account registered this hostname. The service checks the name the way it
/// does for a registration, so a name it would refuse is refused here too.
pub(super) async fn find(client: &domains_client::Client, hostname: &str) -> Result<bool, Problem> {
    match client
        .get_widget_host_domain_connect()
        .hostname(hostname)
        .send()
        .await
    {
        Ok(_) => Ok(true),
        Err(error) => match failure(error).await {
            not_there if not_there.is(404, NOT_FOUND) => Ok(false),
            other => Err(problem(other, Call::Find)),
        },
    }
}

/// `POST /v2/domains/domain-connect-widget-hosts`. `Ok(false)` means the
/// account already had the hostname, which changes nothing.
pub(super) async fn register(
    client: &domains_client::Client,
    hostname: &str,
) -> Result<bool, Problem> {
    let body = DomainConnectWidgetHostRequest {
        hostname: hostname.to_owned(),
    };
    match client
        .create_widget_host_domain_connect()
        .body(body)
        .send()
        .await
    {
        Ok(_) => Ok(true),
        Err(error) => match failure(error).await {
            already_there if already_there.is(409, CONFLICT) => Ok(false),
            other => Err(problem(other, Call::Register)),
        },
    }
}

/// `DELETE /v2/domains/domain-connect-widget-hosts/{hostname}`. `Ok(false)`
/// means the account had not registered the hostname, which changes nothing.
pub(super) async fn remove(
    client: &domains_client::Client,
    hostname: &str,
) -> Result<bool, Problem> {
    match client
        .delete_widget_host_domain_connect()
        .hostname(hostname)
        .send()
        .await
    {
        Ok(_) => Ok(true),
        Err(error) => match failure(error).await {
            not_there if not_there.is(404, NOT_FOUND) => Ok(false),
            other => Err(problem(other, Call::Remove)),
        },
    }
}

#[derive(Debug)]
struct Row {
    hostname: String,
    status: &'static str,
    reason: Option<String>,
}

/// What happened to each hostname of one run, in the order given.
#[derive(Debug)]
pub(super) struct Report {
    form: DomainForm,
    rows: Vec<Row>,
    /// The problem the error is about: the one that stopped the run, or the
    /// first one when none did.
    cause: Option<Problem>,
}

impl Report {
    pub(super) fn new(form: DomainForm) -> Self {
        Self {
            form,
            rows: Vec::new(),
            cause: None,
        }
    }

    /// Records what a call did to one hostname, and says whether to go on to
    /// the next. A failure that is about one hostname does not stop the
    /// others. One that is about the account or the service does, since the
    /// hostnames after it would fail the same way.
    pub(super) fn record(&mut self, hostname: &str, result: Result<&'static str, Problem>) -> bool {
        let hostname = self.form.render(hostname);
        match result {
            Ok(status) => {
                self.rows.push(Row {
                    hostname,
                    status,
                    reason: None,
                });
                true
            }
            Err(problem) => {
                self.rows.push(Row {
                    hostname,
                    status: FAILED,
                    reason: Some(problem.error.to_string()),
                });
                let go_on = !problem.stops;
                if problem.stops || self.cause.is_none() {
                    self.cause = Some(problem);
                }
                go_on
            }
        }
    }

    pub(super) fn any(&self, status: &str) -> bool {
        self.rows.iter().any(|row| row.status == status)
    }

    /// The rows of a run in which every hostname went through, or an error
    /// that says what happened to each one. `hostnames` is every hostname of
    /// the run, so the ones after a stop are reported as not tried. `done`
    /// names the change, like "registered".
    pub(super) fn conclude(
        mut self,
        hostnames: &[String],
        done: &str,
        dry_run: bool,
    ) -> cli_engine::Result<Vec<Value>> {
        for hostname in hostnames.iter().skip(self.rows.len()) {
            self.rows.push(Row {
                hostname: self.form.render(hostname),
                status: NOT_TRIED,
                reason: None,
            });
        }
        match self.cause {
            None => Ok(self
                .rows
                .iter()
                .map(|row| json!({ "hostname": row.hostname, "status": row.status }))
                .collect()),
            Some(cause) => Err(cli_engine::CliCoreError::with_detailed_error(Incomplete {
                message: incomplete_message(&self.rows, done, dry_run),
                // With one hostname the message already says it all.
                again: (!dry_run && self.rows.len() > 1).then(|| {
                    format!(
                        "A hostname marked {FAILED} or {NOT_TRIED} was not {done}. Run the \
                         command again for it."
                    )
                }),
                cause: cause.error,
            })),
        }
    }
}

fn incomplete_message(rows: &[Row], done: &str, dry_run: bool) -> String {
    if let [row] = rows {
        let verb = if dry_run { "can't be" } else { "was not" };
        let reason = row.reason.as_deref().unwrap_or(row.status);
        return format!("{} {verb} {done}: {reason}", row.hostname);
    }
    let verb = if dry_run { "can be" } else { "was" };
    let mut message = format!("Not every hostname {verb} {done}:");
    for row in rows {
        message.push_str(&format!("\n  {}: {}", row.hostname, row.status));
        if let Some(reason) = &row.reason {
            message.push_str(&format!("\n    {}", reason.replace('\n', "\n    ")));
        }
    }
    message
}

/// A run in which a hostname failed. The message says what happened to every
/// hostname, since the ones before the failure did go through; the code, the
/// fix and the next actions are the ones of the problem behind it. Nothing is
/// kept for a hostname that failed, so the fix also says to run the command
/// again for it.
#[derive(Debug)]
struct Incomplete {
    message: String,
    again: Option<String>,
    cause: GddyError,
}

impl fmt::Display for Incomplete {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for Incomplete {}

impl DetailedError for Incomplete {
    fn error_code(&self) -> Cow<'static, str> {
        self.cause.error_code()
    }

    fn error_system(&self) -> Option<Cow<'static, str>> {
        Some(Cow::Borrowed(SYSTEM))
    }

    fn error_request_id(&self) -> Option<Cow<'static, str>> {
        None
    }

    fn error_fix(&self) -> Option<Cow<'static, str>> {
        match (self.cause.error_fix(), &self.again) {
            (Some(fix), Some(again)) => Some(Cow::Owned(format!("{fix} {again}"))),
            (None, Some(again)) => Some(Cow::Owned(again.clone())),
            (fix, None) => fix,
        }
    }

    fn error_next_actions(&self) -> Vec<NextAction> {
        self.cause.error_next_actions()
    }
}

/// The view of `add` and `delete`: one row for each hostname, then what to
/// know about the change.
pub(super) fn result_columns() -> Vec<TableColumn> {
    vec![
        TableColumn::new("hostnames", "Hostnames").nested(vec![
            TableColumn::new("hostname", "Hostname")
                .essential(true)
                .no_truncate(true),
            TableColumn::new("status", "Status").essential(true),
        ]),
        TableColumn::new("message", "Message").hide_when_empty(true),
        TableColumn::new("termsUrl", "Terms and conditions")
            .hide_when_empty(true)
            .no_truncate(true),
    ]
}

#[cfg(test)]
#[path = "common_tests.rs"]
mod tests;

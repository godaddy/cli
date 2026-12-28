//! Shared helpers for the `appointments` command group.

use std::path::Path;

use appointments_client::types::{Booking, ServiceSnapshotApprovalMode};
use cli_engine::{
    CliCoreError, CommandContext, CommandResult, CursorContinuation, NextAction, NextActionParam,
    Result,
};
use serde::Deserialize;
use serde_json::Value;

use crate::appointments::client::{AppointmentsClient, ClientError};
use crate::appointments::context::{self, TenantIdInput};
use crate::error::GddyError;
use crate::next_action::{next_action, required_value};

/// `--tenant-id`, shared by commands that operate inside a tenant.
#[derive(Debug, Clone, clap::Args)]
pub(crate) struct TenantIdArg {
    /// Tenant these commands act on. The default is the tenant from
    /// `gddy appointments tenant use`, or from `GDDY_APPOINTMENTS_TENANT_ID`
    /// (or `GDDY_APPOINTMENTS_TENANT_ID_<ENV>`).
    #[arg(long = "tenant-id", value_name = "TENANT_ID")]
    pub(crate) tenant_id: Option<String>,
}

/// Optional idempotency key for write commands. When omitted, a new UUID is
/// generated for each invocation.
#[derive(Debug, Clone, clap::Args)]
pub(crate) struct IdempotencyKeyArg {
    /// Idempotency key for a safe retry. Each run uses a new key when you omit this.
    /// To retry the same change, pass the key from the first attempt.
    /// On an update or delete, also pass the same `--if-match` from that attempt.
    #[arg(long = "idempotency-key", value_name = "KEY")]
    pub(crate) idempotency_key: Option<String>,
}

impl IdempotencyKeyArg {
    pub(crate) fn resolve(&self) -> String {
        self.idempotency_key
            .clone()
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string())
    }
}

/// Optional `If-Match` for conditional mutations. When omitted, the CLI
/// fetches the entity and uses its current version.
#[derive(Debug, Clone, clap::Args)]
pub(crate) struct IfMatchArg {
    /// Entity version from a prior get (include surrounding quotes, for example `"7"`).
    /// When omitted, the CLI fetches the current version for you.
    #[arg(long = "if-match", value_name = "ETAG")]
    pub(crate) if_match: Option<String>,
}

/// Optional `If-Match` for booking status transitions.
#[derive(Debug, Clone, clap::Args)]
pub(crate) struct OptionalIfMatchArg {
    /// Entity version from a prior get (include surrounding quotes, for example `"7"`).
    /// Approve and decline fetch the current version when you omit this.
    #[arg(long = "if-match", value_name = "ETAG")]
    pub(crate) if_match: Option<String>,
}

pub(crate) async fn resolve_tenant_if_match(
    client: &AppointmentsClient,
    tenant_id: &str,
    given: Option<&str>,
) -> Result<String> {
    if let Some(value) = given {
        return Ok(value.to_owned());
    }
    Ok(client
        .get_tenant(tenant_id)
        .await
        .map_err(client_err)?
        .etag
        .to_string())
}

pub(crate) async fn resolve_booking_if_match(
    client: &AppointmentsClient,
    tenant_id: &str,
    booking_id: &str,
    given: Option<&str>,
) -> Result<String> {
    if let Some(value) = given {
        return Ok(value.to_owned());
    }
    Ok(client
        .get_booking(tenant_id, booking_id)
        .await
        .map_err(client_err)?
        .etag
        .to_string())
}

pub(crate) async fn resolve_schedule_if_match(
    client: &AppointmentsClient,
    tenant_id: &str,
    schedule_id: &str,
    given: Option<&str>,
) -> Result<String> {
    if let Some(value) = given {
        return Ok(value.to_owned());
    }
    Ok(client
        .get_schedule(tenant_id, schedule_id)
        .await
        .map_err(client_err)?
        .etag
        .to_string())
}

pub(crate) async fn resolve_override_if_match(
    client: &AppointmentsClient,
    tenant_id: &str,
    schedule_id: &str,
    override_id: &str,
    given: Option<&str>,
) -> Result<String> {
    if let Some(value) = given {
        return Ok(value.to_owned());
    }
    Ok(client
        .get_schedule_override(tenant_id, schedule_id, override_id)
        .await
        .map_err(client_err)?
        .etag
        .to_string())
}

pub(crate) async fn resolve_resource_if_match(
    client: &AppointmentsClient,
    tenant_id: &str,
    resource_id: &str,
    given: Option<&str>,
) -> Result<String> {
    if let Some(value) = given {
        return Ok(value.to_owned());
    }
    Ok(client
        .get_resource(tenant_id, resource_id)
        .await
        .map_err(client_err)?
        .etag
        .to_string())
}

pub(crate) async fn resolve_service_if_match(
    client: &AppointmentsClient,
    tenant_id: &str,
    service_id: &str,
    given: Option<&str>,
) -> Result<String> {
    if let Some(value) = given {
        return Ok(value.to_owned());
    }
    Ok(client
        .get_service(tenant_id, service_id)
        .await
        .map_err(client_err)?
        .etag
        .to_string())
}

/// Optional totals for list operations that support `totalRequired`.
#[derive(Debug, Clone, clap::Args)]
pub(crate) struct TotalArg {
    /// Include total item and page counts when the operation supports them.
    #[arg(long = "total")]
    pub(crate) total: bool,
}

pub(crate) const CURSOR_DEFAULT_LIMIT: i64 = 50;
pub(crate) const CURSOR_MAX_LIMIT: i64 = 100;

/// Maps the engine cursor `--limit` into the appointments `pageSize` query.
pub(crate) fn cursor_page_size(limit: i64) -> Result<u32> {
    u32::try_from(limit).map_err(|_| {
        CliCoreError::message(format!(
            "page size {limit} is out of range; use --limit between 1 and {CURSOR_MAX_LIMIT}"
        ))
    })
}

/// Extracts `pageToken` from `links[rel=next].href` in a paged response.
pub(crate) fn next_page_token(page: &Value) -> Option<String> {
    let links = page.get("links")?.as_array()?;
    for link in links {
        if link.get("rel").and_then(|v| v.as_str()) == Some("next") {
            let href = link.get("href").and_then(|v| v.as_str())?;
            return extract_query_param(href, "pageToken");
        }
    }
    None
}

fn extract_query_param(url: &str, param: &str) -> Option<String> {
    let query = url.split_once('?')?.1.replace('+', "%2B");
    url::form_urlencoded::parse(query.as_bytes())
        .find(|(k, _)| k == param)
        .map(|(_, v)| v.into_owned())
}

/// Turns an appointments page object into a cursor-paginated item array result.
pub(crate) fn paged_items_result(page: Value, include_total: bool) -> Result<CommandResult> {
    let items = page
        .get("items")
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    if !items.is_array() {
        return Err(CliCoreError::message(
            "appointments list response was missing an items array",
        ));
    }
    let continuation = match next_page_token(&page) {
        Some(token) => CursorContinuation::more(token),
        None => CursorContinuation::done(),
    };
    let continuation = if include_total {
        match page.get("totalItems").and_then(|v| v.as_i64()) {
            Some(total) => continuation.with_total(total),
            None => continuation,
        }
    } else {
        continuation
    };
    Ok(CommandResult::new(items).with_cursor(continuation))
}

/// Keeps a slots page intact (items, service revision, selections, and links)
/// and attaches the cursor from `links[rel=next]`.
pub(crate) fn paged_slots_result(page: Value) -> Result<CommandResult> {
    let continuation = match next_page_token(&page) {
        Some(token) => CursorContinuation::more(token),
        None => CursorContinuation::done(),
    };
    Ok(CommandResult::new(page).with_cursor(continuation))
}

/// Conditional retries must reuse the version from the first attempt.
///
/// An auto-fetched version would differ from the first request, so the same
/// idempotency key would no longer describe the same call.
pub(crate) fn require_if_match_for_idempotent_retry(
    if_match: Option<&str>,
    idempotency_key: Option<&str>,
) -> Result<()> {
    if idempotency_key.is_some() && if_match.is_none() {
        return Err(GddyError::validation(
            "pass --if-match from the first attempt when you retry with --idempotency-key",
        )
        .with_fix(
            "Reuse the original request's --if-match value, including the quotes, \
             with the same --idempotency-key; do not use the mutation response's new version.",
        )
        .into_cli_error());
    }
    Ok(())
}

/// Maps HTTP 412 to a retry hint and leaves every other client error unchanged.
pub(crate) fn map_version_conflict(
    error: ClientError,
    get_command: impl AsRef<str>,
) -> CliCoreError {
    match &error {
        ClientError::Http { status, .. } if *status == 412 => {
            client_err_with_fix(error, stale_version_fix(get_command))
        }
        _ => client_err(error),
    }
}

pub(crate) async fn make_client(
    ctx: &CommandContext,
    scopes: &[&str],
) -> Result<AppointmentsClient> {
    crate::http::ensure_generated_client_transport_observer_registered();
    let required: Vec<String> = scopes.iter().map(|s| (*s).to_owned()).collect();
    let token = ctx.credential_with_scopes(&required).await?.token;
    let base_url = crate::environments::resolve(&ctx.middleware.env)?.api_url;
    AppointmentsClient::new(base_url, token).map_err(|e| GddyError::from(e).into_cli_error())
}

pub(crate) fn resolve_tenant_id(env: &str, explicit: Option<&str>) -> Result<String> {
    require_tenant(context::lookup(env, explicit, TenantIdInput::Flag)?, env)
        .map(|tenant| tenant.tenant_id)
}

fn require_tenant(
    resolved: Option<context::ResolvedTenant>,
    env: &str,
) -> Result<context::ResolvedTenant> {
    resolved.ok_or_else(|| {
        GddyError::config(
            "no appointments tenant selected: pass --tenant-id, set \
             GDDY_APPOINTMENTS_TENANT_ID, or run `gddy appointments tenant use <tenant-id>` \
             to save one for this environment",
        )
        .with_fix(format!(
            "List tenants with: gddy appointments tenant list. Then pass --tenant-id or run: \
             gddy appointments tenant use <tenant-id> (active environment: {env})"
        ))
        .into_cli_error()
    })
}

pub(crate) fn client_err(e: ClientError) -> CliCoreError {
    match e {
        ClientError::Http { status, body } => {
            GddyError::from_http(status, format_api_error_body(&body), "appointments")
                .into_cli_error()
        }
        ClientError::Network(_)
        | ClientError::Request(_)
        | ClientError::Response(_)
        | ClientError::InvalidRequest(_)
        | ClientError::Build(_) => GddyError::from(e).into_cli_error(),
    }
}

pub(crate) fn client_err_with_fix(e: ClientError, fix: impl Into<String>) -> CliCoreError {
    match e {
        ClientError::Http { status, body } => {
            GddyError::from_http(status, format_api_error_body(&body), "appointments")
                .with_fix(fix)
                .into_cli_error()
        }
        ClientError::Network(_)
        | ClientError::Request(_)
        | ClientError::Response(_)
        | ClientError::InvalidRequest(_)
        | ClientError::Build(_) => GddyError::from(e).into_cli_error(),
    }
}

/// Recovery hint for HTTP 412 after a stale `--if-match`.
pub(crate) fn stale_version_fix(get_command: impl AsRef<str>) -> String {
    format!(
        "Something else changed this resource. Retrieve its current version with: {}. \
         Review the changes, then retry with that version as --if-match and a new \
         --idempotency-key (or omit --idempotency-key and --if-match so the CLI \
         refreshes the version for you).",
        get_command.as_ref()
    )
}

/// Appends the resolved `--tenant-id` so recovery commands hit the same tenant.
pub(crate) fn with_tenant_id(command: impl AsRef<str>, tenant_id: &str) -> String {
    format!("{} --tenant-id {tenant_id}", command.as_ref())
}

/// Reads JSON from a file path, or stdin when `path` is `-`.
pub(crate) fn read_json_input(path: &str) -> Result<Value> {
    let text = read_text_input(path)?;
    serde_json::from_str(&text).map_err(|error| {
        GddyError::validation(format!("invalid JSON in {path}: {error}"))
            .with_fix(
                "Provide valid JSON. For --patch-file, use an RFC 6902 JSON Patch array. \
                 For --input, run the matching example command for a starter request, \
                 or add --request-schema to that example command for the field list.",
            )
            .into_cli_error()
    })
}

pub(crate) fn read_text_input(path: &str) -> Result<String> {
    if path == "-" {
        use std::io::Read as _;
        let mut buf = String::new();
        std::io::stdin()
            .read_to_string(&mut buf)
            .map_err(|error| CliCoreError::message(format!("failed to read stdin: {error}")))?;
        return Ok(buf);
    }
    std::fs::read_to_string(Path::new(path)).map_err(|error| {
        GddyError::validation(format!("cannot read {path}: {error}"))
            .with_fix("Pass a readable file path, or `-` to read from stdin.")
            .into_cli_error()
    })
}

/// Prefills `--tenant-id` on a follow-up only when the caller passed it.
/// Otherwise the follow-up reuses the saved/env tenant the same way the
/// original command did.
pub(crate) fn follow_up(
    command: impl Into<String>,
    description: impl Into<String>,
    tenant_flag: Option<&str>,
) -> NextAction {
    let command = command.into();
    match tenant_flag {
        Some(tenant_id) => next_action(format!("{command} --tenant-id <tenant-id>"), description)
            .with_param("tenant-id", required_value(tenant_id)),
        None => next_action(command, description),
    }
}

/// Suggests the next booking lifecycle command that is valid for `booking`.
pub(crate) fn booking_follow_ups(booking: &Booking, tenant_flag: Option<&str>) -> Vec<NextAction> {
    let booking_id = booking.id.to_string();
    let mut actions = Vec::new();
    match booking.status.as_str() {
        "RESERVED" => match booking.service_snapshot.approval_mode {
            ServiceSnapshotApprovalMode::Automatic => {
                actions.push(
                    follow_up(
                        "appointments booking confirm --booking-id <booking-id>",
                        "Confirm this automatic reservation",
                        tenant_flag,
                    )
                    .with_param("booking-id", NextActionParam::value(booking_id)),
                );
            }
            ServiceSnapshotApprovalMode::Manual => {
                actions.push(
                    follow_up(
                        "appointments booking submit --booking-id <booking-id>",
                        "Submit this reservation for approval",
                        tenant_flag,
                    )
                    .with_param("booking-id", NextActionParam::value(booking_id)),
                );
            }
        },
        "PENDING_APPROVAL" => {
            actions.push(
                follow_up(
                    "appointments booking approve --booking-id <booking-id>",
                    "Approve this pending booking",
                    tenant_flag,
                )
                .with_param("booking-id", NextActionParam::value(booking_id)),
            );
        }
        _ => {}
    }
    actions
}

/// Builds a JSON Patch document that replaces `/status` (and optionally
/// `/participants`) for booking status transitions.
pub(crate) fn booking_status_patch(status: &str, participants: Option<Value>) -> Result<Value> {
    let mut ops = vec![serde_json::json!({
        "op": "replace",
        "path": "/status",
        "value": status,
    })];
    if let Some(participants) = participants {
        ops.push(serde_json::json!({
            "op": "replace",
            "path": "/participants",
            "value": participants,
        }));
    }
    Ok(Value::Array(ops))
}

#[derive(Debug, Deserialize)]
struct ApiErrorBody {
    message: Option<String>,
    code: Option<String>,
    #[serde(default)]
    details: Option<Value>,
}

fn format_api_error_body(body: &str) -> String {
    let Ok(parsed) = serde_json::from_str::<ApiErrorBody>(body) else {
        return body.to_owned();
    };
    let message = parsed
        .message
        .or(parsed.code)
        .unwrap_or_else(|| body.to_owned());
    match parsed.details {
        Some(details) if !details.is_null() => format!("{message} ({details})"),
        _ => message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idempotency_key_defaults_to_uuid() {
        let key = IdempotencyKeyArg {
            idempotency_key: None,
        }
        .resolve();
        assert!(uuid::Uuid::parse_str(&key).is_ok(), "{key}");
    }

    #[test]
    fn idempotency_key_keeps_explicit_value() {
        let key = IdempotencyKeyArg {
            idempotency_key: Some("retry-key-1".to_owned()),
        }
        .resolve();
        assert_eq!(key, "retry-key-1");
    }

    #[test]
    fn booking_status_patch_includes_optional_participants() {
        let patch = booking_status_patch(
            "CONFIRMED",
            Some(serde_json::json!([{ "contact": { "email": "a@b.com" } }])),
        )
        .expect("patch");
        assert_eq!(patch.as_array().expect("array").len(), 2);
        assert_eq!(patch[0]["path"], "/status");
        assert_eq!(patch[0]["value"], "CONFIRMED");
        assert_eq!(patch[1]["path"], "/participants");
    }

    #[test]
    fn format_api_error_body_uses_message() {
        let rendered = format_api_error_body(r#"{"code":"NOT_FOUND","message":"missing"}"#);
        assert_eq!(rendered, "missing");
    }

    #[test]
    fn follow_up_omits_tenant_when_not_passed() {
        let action = follow_up(
            "appointments service get --service-id <service-id>",
            "Inspect the service",
            None,
        );
        assert_eq!(
            action.command,
            "gddy appointments service get --service-id <service-id>"
        );
        assert!(!action.params.contains_key("tenant-id"));
    }

    #[test]
    fn follow_up_repeats_tenant_when_passed() {
        let action = follow_up(
            "appointments service get --service-id <service-id>",
            "Inspect the service",
            Some("6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b"),
        );
        assert_eq!(
            action.command,
            "gddy appointments service get --service-id <service-id> --tenant-id <tenant-id>"
        );
        let tenant = &action.params["tenant-id"];
        assert_eq!(
            tenant.value.as_deref(),
            Some("6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b")
        );
        assert!(tenant.required);
    }

    #[test]
    fn next_page_token_extracts_from_links() {
        let page = serde_json::json!({
            "items": [],
            "links": [
                { "rel": "self", "href": "/v2/appointments/tenants?pageSize=50" },
                { "rel": "next", "href": "/v2/appointments/tenants?pageSize=50&pageToken=tok-2" }
            ]
        });
        assert_eq!(next_page_token(&page).as_deref(), Some("tok-2"));
    }

    #[test]
    fn next_page_token_decodes_once() {
        let page = serde_json::json!({
            "links": [
                { "rel": "next", "href": "/v2/appointments/tenants?pageToken=a%2Bb%3D" }
            ]
        });
        assert_eq!(next_page_token(&page).as_deref(), Some("a+b="));
    }

    #[test]
    fn next_page_token_none_without_next() {
        let page = serde_json::json!({
            "items": [],
            "links": [{ "rel": "self", "href": "/v2/appointments/tenants" }]
        });
        assert!(next_page_token(&page).is_none());
    }

    #[test]
    fn paged_slots_result_keeps_page_fields_and_cursor() {
        let page = serde_json::json!({
            "serviceId": "7c3d2b01-5e4f-406b-ad9c-2b3c4d5e6f70",
            "serviceRevision": "\"1\"",
            "resourceSelections": [],
            "items": [{ "startTime": "2027-01-12T16:00:00Z", "endTime": "2027-01-12T16:30:00Z" }],
            "links": [
                { "rel": "self", "href": "/slots" },
                { "rel": "next", "href": "/slots?pageToken=tok-2" }
            ]
        });
        let result = paged_slots_result(page).expect("slots page");
        assert_eq!(result.data["serviceRevision"], "\"1\"");
        assert!(result.data["resourceSelections"].is_array());
        assert!(result.data["items"].is_array());
        assert!(result.data["links"].is_array());
        let cursor = result.metadata.cursor.expect("cursor");
        assert_eq!(cursor.continue_from.as_deref(), Some("tok-2"));
    }

    #[test]
    fn paged_slots_result_is_done_without_a_next_link() {
        let page = serde_json::json!({
            "serviceId": "7c3d2b01-5e4f-406b-ad9c-2b3c4d5e6f70",
            "serviceRevision": "\"1\"",
            "resourceSelections": [],
            "items": [],
            "links": [{ "rel": "self", "href": "/slots" }]
        });
        let result = paged_slots_result(page).expect("slots page");
        let cursor = result.metadata.cursor.expect("cursor");
        assert!(cursor.continue_from.is_none());
    }

    #[test]
    fn explicit_idempotency_key_without_if_match_is_rejected() {
        let err = require_if_match_for_idempotent_retry(None, Some("retry-key-1"))
            .expect_err("missing if-match");
        let envelope = cli_engine::build_error_envelope(&err, "appointments");
        assert_eq!(
            envelope.error.as_ref().map(|error| error.code.as_str()),
            Some(crate::error::codes::VALIDATION_ERROR)
        );
        let message = envelope
            .error
            .as_ref()
            .map(|error| error.message.as_str())
            .unwrap_or_default();
        assert!(message.contains("--if-match"), "{message}");
        assert!(
            envelope
                .fix
                .as_deref()
                .is_some_and(|fix| fix.contains("--idempotency-key")),
            "{:?}",
            envelope.fix
        );
    }

    #[test]
    fn idempotent_retry_allows_a_matching_if_match() {
        require_if_match_for_idempotent_retry(Some("\"7\""), Some("retry-key-1"))
            .expect("both values");
        require_if_match_for_idempotent_retry(None, None).expect("neither value");
        require_if_match_for_idempotent_retry(Some("\"7\""), None).expect("version only");
    }

    #[test]
    fn idempotent_retry_fix_points_at_original_request_if_match() {
        let err = require_if_match_for_idempotent_retry(None, Some("retry-key-1"))
            .expect_err("missing if-match");
        let envelope = cli_engine::build_error_envelope(&err, "appointments");
        let fix = envelope.fix.as_deref().unwrap_or_default();
        assert!(fix.contains("original request"), "{fix}");
        assert!(!fix.contains("first response"), "{fix}");
    }

    #[test]
    fn stale_version_fix_asks_for_current_get_and_new_key() {
        let fix = stale_version_fix("gddy appointments booking get --booking-id b1");
        assert!(fix.contains("booking get --booking-id b1"), "{fix}");
        assert!(fix.contains("new"), "{fix}");
        assert!(fix.contains("--idempotency-key"), "{fix}");
        assert!(
            !fix.contains("refreshes the version automatically"),
            "{fix}"
        );
    }
}

//! Shared helpers for the `appointments` command group.

use std::path::Path;

use appointments_client::types::{Booking, ServiceSnapshotApprovalMode};
use cli_engine::{CliCoreError, CommandContext, NextAction, NextActionParam, Result};
use serde::Deserialize;
use serde_json::Value;

use crate::appointments::client::{AppointmentsClient, ClientError};
use crate::appointments::context::{self, TenantIdInput};
use crate::error::GddyError;
use crate::next_action::{next_action, required_value};

/// `--tenant-id`, shared by commands that operate inside a tenant.
#[derive(Debug, Clone, clap::Args)]
pub(crate) struct TenantIdArg {
    /// Tenant to operate on. Defaults to the tenant selected with
    /// `gddy appointments tenant use`, or GDDY_APPOINTMENTS_TENANT_ID /
    /// GDDY_APPOINTMENTS_TENANT_ID_<ENV>.
    #[arg(long = "tenant-id", value_name = "TENANT_ID")]
    pub(crate) tenant_id: Option<String>,
}

/// Optional idempotency key for write commands. When omitted, a new UUID is
/// generated for each invocation.
#[derive(Debug, Clone, clap::Args)]
pub(crate) struct IdempotencyKeyArg {
    /// Idempotency key for safe retries. Defaults to a new UUID.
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

/// Required `If-Match` ETag for conditional mutations.
#[derive(Debug, Clone, clap::Args)]
pub(crate) struct IfMatchArg {
    /// Current entity ETag (include surrounding quotes, e.g. `"7"`).
    #[arg(long = "if-match", value_name = "ETAG")]
    pub(crate) if_match: String,
}

/// Optional `If-Match` for booking status transitions that allow it.
#[derive(Debug, Clone, clap::Args)]
pub(crate) struct OptionalIfMatchArg {
    /// Current entity ETag when required by the transition (include quotes).
    #[arg(long = "if-match", value_name = "ETAG")]
    pub(crate) if_match: Option<String>,
}

#[derive(Debug, Clone, clap::Args)]
pub(crate) struct PageArgs {
    /// Page size (1–100). Defaults to the API default (50).
    #[arg(long = "page-size", value_name = "N")]
    pub(crate) page_size: Option<u32>,
    /// Opaque page token from a previous response's `links[rel=next]`.
    #[arg(long = "page-token", value_name = "TOKEN")]
    pub(crate) page_token: Option<String>,
    /// Request `totalItems` / `totalPages` when the operation supports them.
    #[arg(long = "total")]
    pub(crate) total: bool,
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
            "no tenant selected: pass --tenant-id, set GDDY_APPOINTMENTS_TENANT_ID, or run \
             `gddy appointments tenant use <tenant-id>` to persist one for this environment",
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
        | ClientError::Build(_) => GddyError::from(e).into_cli_error(),
    }
}

/// Reads JSON from a file path, or stdin when `path` is `-`.
pub(crate) fn read_json_input(path: &str) -> Result<Value> {
    let text = read_text_input(path)?;
    serde_json::from_str(&text).map_err(|error| {
        GddyError::validation(format!("invalid JSON in {path}: {error}"))
            .with_fix("Provide a JSON object matching the Appointments API request body.")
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
                    "appointments booking approve --booking-id <booking-id> --if-match <if-match>",
                    "Approve this pending booking",
                    tenant_flag,
                )
                .with_param("booking-id", NextActionParam::value(booking_id))
                .with_param("if-match", NextActionParam::value(booking.etag.to_string())),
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
}

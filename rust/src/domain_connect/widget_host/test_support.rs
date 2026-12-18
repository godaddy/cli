//! Shared by the tests of the `widget-host` commands: the service's paths
//! and error bodies, and reading an error the way a caller sees it.

use serde_json::{Value, json};

use super::common::SYSTEM;

pub(super) const HOSTS: &str = "/v2/domains/domain-connect-widget-hosts";

/// The path of one hostname. A `*` is sent as typed.
pub(super) fn host_path(hostname: &str) -> String {
    format!("{HOSTS}/{hostname}")
}

/// The service's error body.
pub(super) fn error_body(name: &str, message: &str) -> Value {
    json!({
        "name": name,
        "correlationId": "550e8400-e29b-41d4-a716-446655440000",
        "message": message,
    })
}

/// The body the service sends for a hostname it refuses.
pub(super) fn refused_body(location: &str, description: &str) -> Value {
    let mut body = error_body("INVALID_INPUT", "The provided request is invalid.");
    body["details"] = json!([{
        "field": if location == "body" { "/hostname" } else { "hostname" },
        "issue": "INVALID_VALUE",
        "location": location,
        "description": description,
    }]);
    body
}

pub(super) fn envelope(err: &cli_engine::CliCoreError) -> cli_engine::Envelope {
    cli_engine::build_error_envelope(err, SYSTEM)
}

pub(super) fn code_of(err: &cli_engine::CliCoreError) -> String {
    envelope(err)
        .error
        .map(|error| error.code)
        .unwrap_or_default()
}

pub(super) fn fix_of(err: &cli_engine::CliCoreError) -> String {
    envelope(err).fix.unwrap_or_default()
}

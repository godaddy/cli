//! Request bodies and JSON Patch documents built from appointments flags.

use appointments_client::types;
use cli_engine::Result;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::appointments::common::read_json_input;
use crate::error::GddyError;

/// Rejects an empty resource kind. The API treats type as an open label.
pub(crate) fn resource_type(value: &str) -> std::result::Result<String, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err("pass a resource kind, for example STAFF, ROOM, or EQUIPMENT".to_owned());
    }
    Ok(trimmed.to_owned())
}

pub(crate) fn from_input<T: DeserializeOwned>(path: &str, kind: &str) -> Result<T> {
    let value = read_json_input(path)?;
    parse_request(value, kind)
}

pub(crate) fn required_flag<'a>(value: Option<&'a str>, flag: &str) -> Result<&'a str> {
    value.ok_or_else(|| {
        GddyError::validation(format!("pass {flag} or --input"))
            .with_fix(format!(
                "Pass {flag}, or pass --input with a JSON file from the matching example command."
            ))
            .into_cli_error()
    })
}

pub(crate) fn create_resource_request(
    name: &str,
    resource_type: &str,
    capacity: Option<u32>,
    allocation_mode: Option<&str>,
    status: Option<&str>,
) -> Result<types::CreateResourceRequest> {
    parse_request(
        json!({
            "name": name,
            "type": resource_type,
            "capacity": capacity.unwrap_or(1),
            "allocationMode": allocation_mode.unwrap_or("SHARED"),
            "status": status.unwrap_or("ACTIVE"),
        }),
        "resource",
    )
}

pub(crate) fn create_service_request(
    name: Option<&str>,
    duration: &str,
    approval_mode: Option<&str>,
    status: Option<&str>,
    resource_ids: &[String],
) -> Result<types::CreateServiceRequest> {
    if resource_ids.is_empty() {
        return Err(
            GddyError::validation("pass --resource-id at least once, or pass --input")
                .with_fix("Copy a resource id from: gddy appointments resource list")
                .into_cli_error(),
        );
    }
    let mut body = json!({
        "duration": duration,
        "approvalMode": approval_mode.unwrap_or("AUTOMATIC"),
        "status": status.unwrap_or("ACTIVE"),
        "resourceRequirements": [{
            "resourceIds": resource_ids,
            "minQuantity": 1,
            "capacityUnits": 1,
        }],
    });
    if let Some(name) = name {
        body["name"] = json!(name);
    }
    parse_request(body, "service")
}

pub(crate) fn create_schedule_request(
    owner_id: &str,
    start_time: &str,
    duration: &str,
    recurrence: &str,
) -> Result<types::CreateScheduleRequest> {
    parse_request(
        json!({
            "owner": { "type": "TENANT", "id": owner_id },
            "recurrenceRules": [{
                "startTime": start_time,
                "duration": duration,
                "recurrence": recurrence,
            }],
        }),
        "schedule",
    )
}

pub(crate) fn create_override_request(
    override_type: &str,
    start_time: &str,
    end_time: &str,
) -> Result<types::CreateScheduleOverrideRequest> {
    parse_request(
        json!({
            "type": override_type,
            "startTime": start_time,
            "endTime": end_time,
        }),
        "schedule override",
    )
}

pub(crate) fn slots_request(
    service_id: &str,
    start_time: &str,
    end_time: &str,
) -> Result<types::FindAvailableSlotsRequest> {
    parse_request(
        json!({
            "serviceId": service_id,
            "startTime": start_time,
            "endTime": end_time,
        }),
        "slots query",
    )
}

pub(crate) fn reserve_request(
    service_id: &str,
    start_time: &str,
    participant_names: &[String],
    expected_service_revision: Option<&str>,
) -> Result<types::ReserveBookingRequest> {
    let participants: Vec<Value> = participant_names
        .iter()
        .map(|name| json!({ "name": name }))
        .collect();
    let mut body = json!({
        "serviceId": service_id,
        "startTime": start_time,
        "participants": participants,
    });
    if let Some(revision) = expected_service_revision {
        body["expectedServiceRevision"] = json!(revision);
    }
    parse_request(body, "reservation")
}

/// JSON Patch `replace` operations for the flags the caller set.
pub(crate) fn replace_ops(changes: &[(&str, Option<Value>)]) -> Value {
    Value::Array(
        changes
            .iter()
            .filter_map(|(path, value)| {
                value.clone().map(|value| {
                    json!({
                        "op": "replace",
                        "path": path,
                        "value": value,
                    })
                })
            })
            .collect(),
    )
}

pub(crate) fn require_changes(patch: &Value, flags: &str) -> Result<()> {
    if patch.as_array().is_none_or(Vec::is_empty) {
        return Err(GddyError::validation(format!(
            "pass at least one change: {flags}, or --patch-file"
        ))
        .with_fix(format!(
            "Set one of {flags}. Or pass --patch-file with the changes and no field flags."
        ))
        .into_cli_error());
    }
    Ok(())
}

fn parse_request<T: DeserializeOwned>(value: Value, kind: &str) -> Result<T> {
    serde_json::from_value(value).map_err(|error| {
        GddyError::validation(format!("invalid {kind}: {error}"))
            .with_fix(
                "Check the flag values. For a full request, pass --input and run the matching example command for a starter.",
            )
            .into_cli_error()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resource_flags_default_capacity_mode_and_status() {
        let body =
            create_resource_request("Alex Rivera", "STAFF", None, None, None).expect("resource");
        let value = serde_json::to_value(&body).expect("json");
        assert_eq!(value["name"], "Alex Rivera");
        assert_eq!(value["type"], "STAFF");
        assert_eq!(value["capacity"], 1);
        assert_eq!(value["allocationMode"], "SHARED");
        assert_eq!(value["status"], "ACTIVE");
    }

    #[test]
    fn resource_type_rejects_blank_and_keeps_custom_labels() {
        assert!(resource_type("  ").is_err());
        assert_eq!(resource_type("  ROOM ").expect("type"), "ROOM");
        assert_eq!(resource_type("WORKSPACE").expect("type"), "WORKSPACE");
    }

    #[test]
    fn service_flags_build_one_requirement() {
        let ids = vec!["6b2c1a90-4d3e-4f5a-9c8b-1a2b3c4d5e6f".to_owned()];
        let body = create_service_request(Some("Consult"), "PT30M", Some("MANUAL"), None, &ids)
            .expect("service");
        let value = serde_json::to_value(&body).expect("json");
        assert_eq!(value["name"], "Consult");
        assert_eq!(value["duration"], "PT30M");
        assert_eq!(value["approvalMode"], "MANUAL");
        assert_eq!(value["status"], "ACTIVE");
        assert_eq!(value["resourceRequirements"][0]["minQuantity"], 1);
        assert_eq!(value["resourceRequirements"][0]["capacityUnits"], 1);
        assert_eq!(
            value["resourceRequirements"][0]["resourceIds"][0],
            "6b2c1a90-4d3e-4f5a-9c8b-1a2b3c4d5e6f"
        );
    }

    #[test]
    fn schedule_flags_use_a_tenant_owner() {
        let body = create_schedule_request(
            "57d5e0f1-ef48-4a87-aa1f-e083fe936801",
            "2027-01-04T15:00:00Z",
            "PT8H",
            "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR",
        )
        .expect("schedule");
        let value = serde_json::to_value(&body).expect("json");
        assert_eq!(value["owner"]["type"], "TENANT");
        assert_eq!(value["owner"]["id"], "57d5e0f1-ef48-4a87-aa1f-e083fe936801");
        assert_eq!(value["recurrenceRules"][0]["duration"], "PT8H");
    }

    #[test]
    fn override_and_booking_flags_build_requests() {
        let item = create_override_request(
            "UNAVAILABLE",
            "2027-07-04T00:00:00Z",
            "2027-07-05T00:00:00Z",
        )
        .expect("override");
        let value = serde_json::to_value(&item).expect("json");
        assert_eq!(value["type"], "UNAVAILABLE");

        let slots = slots_request(
            "7c3d2b01-5e4f-406b-ad9c-2b3c4d5e6f70",
            "2027-01-12T15:00:00Z",
            "2027-01-16T23:00:00Z",
        )
        .expect("slots");
        let slots = serde_json::to_value(&slots).expect("json");
        assert_eq!(slots["serviceId"], "7c3d2b01-5e4f-406b-ad9c-2b3c4d5e6f70");

        let booking = reserve_request(
            "7c3d2b01-5e4f-406b-ad9c-2b3c4d5e6f70",
            "2027-01-12T16:00:00Z",
            &["Jordan Lee".to_owned()],
            Some("\"1\""),
        )
        .expect("reserve");
        let booking = serde_json::to_value(&booking).expect("json");
        assert_eq!(booking["participants"][0]["name"], "Jordan Lee");
        assert_eq!(booking["expectedServiceRevision"], "\"1\"");
    }

    #[test]
    fn replace_ops_skips_unset_fields() {
        let patch = replace_ops(&[
            ("/name", Some(json!("Alex"))),
            ("/status", None),
            ("/capacity", Some(json!(2))),
        ]);
        assert_eq!(patch.as_array().expect("array").len(), 2);
        assert_eq!(patch[0]["path"], "/name");
        assert_eq!(patch[1]["value"], 2);
        require_changes(&patch, "--name").expect("has changes");
        let empty = replace_ops(&[("/name", None)]);
        let err = require_changes(&empty, "--name").expect_err("empty");
        let envelope = cli_engine::build_error_envelope(&err, "appointments");
        assert_eq!(
            envelope.error.as_ref().map(|error| error.code.as_str()),
            Some(crate::error::codes::VALIDATION_ERROR)
        );
    }
}

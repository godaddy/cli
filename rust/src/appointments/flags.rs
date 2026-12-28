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

/// Quantities for the single resource requirement built from service create flags.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ServiceRequirementQuantities {
    pub min_quantity: Option<u32>,
    pub max_quantity: Option<u32>,
    pub capacity_units: Option<u32>,
}

pub(crate) fn create_service_request(
    name: Option<&str>,
    duration: &str,
    approval_mode: Option<&str>,
    status: Option<&str>,
    resource_ids: &[String],
    quantities: ServiceRequirementQuantities,
) -> Result<types::CreateServiceRequest> {
    if resource_ids.is_empty() {
        return Err(
            GddyError::validation("pass --resource-id at least once, or pass --input")
                .with_fix("Copy a resource id from: gddy appointments resource list")
                .into_cli_error(),
        );
    }
    let mut requirement = json!({
        "resourceIds": resource_ids,
        "minQuantity": quantities.min_quantity.unwrap_or(1),
        "capacityUnits": quantities.capacity_units.unwrap_or(1),
    });
    if let Some(max_quantity) = quantities.max_quantity {
        requirement["maxQuantity"] = json!(max_quantity);
    }
    let mut body = json!({
        "duration": duration,
        "approvalMode": approval_mode.unwrap_or("AUTOMATIC"),
        "status": status.unwrap_or("ACTIVE"),
        "resourceRequirements": [requirement],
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

pub(crate) fn reschedule_request(start_time: &str) -> Result<types::RescheduleBookingRequest> {
    parse_request(json!({ "startTime": start_time }), "reschedule request")
}

pub(crate) fn reassign_request(
    requirement_id: &str,
    quantity: Option<u32>,
    resource_ids: &[String],
) -> Result<types::ReassignBookingRequest> {
    let quantity = quantity.unwrap_or(if resource_ids.is_empty() {
        1
    } else {
        resource_ids.len() as u32
    });
    if !resource_ids.is_empty() && resource_ids.len() as u32 != quantity {
        return Err(GddyError::validation(format!(
            "--resource-id was passed {} time(s) but --quantity is {quantity}",
            resource_ids.len()
        ))
        .with_fix(
            "Pass one --resource-id per unit in --quantity. Or omit --quantity and the CLI uses the number of --resource-id values.",
        )
        .into_cli_error());
    }
    let mut selection = json!({
        "requirementId": requirement_id,
        "quantity": quantity,
    });
    if !resource_ids.is_empty() {
        selection["resourceIds"] = json!(resource_ids);
    }
    parse_request(
        json!({ "resourceSelections": [selection] }),
        "reassign request",
    )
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
        let body = create_service_request(
            Some("Consult"),
            "PT30M",
            Some("MANUAL"),
            None,
            &ids,
            ServiceRequirementQuantities::default(),
        )
        .expect("service");
        let value = serde_json::to_value(&body).expect("json");
        assert_eq!(value["name"], "Consult");
        assert_eq!(value["duration"], "PT30M");
        assert_eq!(value["approvalMode"], "MANUAL");
        assert_eq!(value["status"], "ACTIVE");
        assert_eq!(value["resourceRequirements"][0]["minQuantity"], 1);
        assert_eq!(value["resourceRequirements"][0]["capacityUnits"], 1);
        assert!(
            value["resourceRequirements"][0]
                .get("maxQuantity")
                .is_none()
        );
        assert_eq!(
            value["resourceRequirements"][0]["resourceIds"][0],
            "6b2c1a90-4d3e-4f5a-9c8b-1a2b3c4d5e6f"
        );
    }

    #[test]
    fn service_flags_set_quantity_and_capacity_units() {
        let ids = vec![
            "6b2c1a90-4d3e-4f5a-9c8b-1a2b3c4d5e6f".to_owned(),
            "7c3d2b01-5e4f-406b-ad9c-2b3c4d5e6f70".to_owned(),
        ];
        let body = create_service_request(
            None,
            "PT1H",
            None,
            None,
            &ids,
            ServiceRequirementQuantities {
                min_quantity: Some(2),
                max_quantity: Some(2),
                capacity_units: Some(3),
            },
        )
        .expect("service");
        let value = serde_json::to_value(&body).expect("json");
        let requirement = &value["resourceRequirements"][0];
        assert_eq!(requirement["minQuantity"], 2);
        assert_eq!(requirement["maxQuantity"], 2);
        assert_eq!(requirement["capacityUnits"], 3);
        assert_eq!(requirement["resourceIds"].as_array().expect("ids").len(), 2);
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
    fn reschedule_and_reassign_flags_build_requests() {
        let move_to = reschedule_request("2027-01-13T17:00:00Z").expect("reschedule");
        let move_to = serde_json::to_value(&move_to).expect("json");
        assert_eq!(move_to["startTime"], "2027-01-13T17:00:00Z");

        let ids = vec!["6b2c1a90-4d3e-4f5a-9c8b-1a2b3c4d5e6f".to_owned()];
        let reassign =
            reassign_request("8d4e3c12-6f50-417c-be0d-3c4d5e6f7081", None, &ids).expect("reassign");
        let reassign = serde_json::to_value(&reassign).expect("json");
        let selection = &reassign["resourceSelections"][0];
        assert_eq!(
            selection["requirementId"],
            "8d4e3c12-6f50-417c-be0d-3c4d5e6f7081"
        );
        assert_eq!(selection["quantity"], 1);
        assert_eq!(
            selection["resourceIds"][0],
            "6b2c1a90-4d3e-4f5a-9c8b-1a2b3c4d5e6f"
        );

        let auto = reassign_request("8d4e3c12-6f50-417c-be0d-3c4d5e6f7081", Some(2), &[])
            .expect("auto pick");
        let auto = serde_json::to_value(&auto).expect("json");
        assert_eq!(auto["resourceSelections"][0]["quantity"], 2);
        assert!(auto["resourceSelections"][0].get("resourceIds").is_none());

        let err = reassign_request("8d4e3c12-6f50-417c-be0d-3c4d5e6f7081", Some(2), &ids)
            .expect_err("mismatch");
        let envelope = cli_engine::build_error_envelope(&err, "appointments");
        assert_eq!(
            envelope.error.as_ref().map(|error| error.code.as_str()),
            Some(crate::error::codes::VALIDATION_ERROR)
        );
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

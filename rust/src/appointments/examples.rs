//! Starter JSON bodies and request schemas for appointments `--input` files.

use std::path::PathBuf;

use appointments_client::types;
use clap::ValueEnum;
use cli_engine::{
    CliCoreError, CommandResult, CommandSpec, Result, RuntimeCommandSpec, Tier, json_schema_for,
};
use serde_json::Value;

/// Which request body an `example` command documents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum ExampleKind {
    Schedule,
    Resource,
    Service,
    Override,
    Slots,
    Reserve,
    Reschedule,
    Reassign,
    Participants,
}

impl ExampleKind {
    fn sample_json(self) -> &'static str {
        match self {
            Self::Schedule => SCHEDULE_CREATE,
            Self::Resource => RESOURCE_CREATE,
            Self::Service => SERVICE_CREATE,
            Self::Override => OVERRIDE_CREATE,
            Self::Slots => SLOTS,
            Self::Reserve => RESERVE,
            Self::Reschedule => RESCHEDULE,
            Self::Reassign => REASSIGN,
            Self::Participants => PARTICIPANTS,
        }
    }

    fn schema(self) -> Value {
        match self {
            Self::Schedule => json_schema_for::<types::CreateScheduleRequest>(),
            Self::Resource => json_schema_for::<types::CreateResourceRequest>(),
            Self::Service => json_schema_for::<types::CreateServiceRequest>(),
            Self::Override => json_schema_for::<types::CreateScheduleOverrideRequest>(),
            Self::Slots => json_schema_for::<types::FindAvailableSlotsRequest>(),
            Self::Reserve => json_schema_for::<types::ReserveBookingRequest>(),
            Self::Reschedule => json_schema_for::<types::RescheduleBookingRequest>(),
            Self::Reassign => json_schema_for::<types::ReassignBookingRequest>(),
            Self::Participants => json_schema_for::<types::UpdateBookingParticipantsRequest>(),
        }
    }

    #[cfg(test)]
    fn parse_sample<T: serde::de::DeserializeOwned>(self) -> Result<T> {
        serde_json::from_str(self.sample_json()).map_err(|e| {
            CliCoreError::message(format!("appointments example for {self:?} is invalid: {e}"))
        })
    }
}

#[derive(Debug, Clone, clap::Args)]
struct ExampleArgs {
    /// Write the example (or schema) to this file instead of printing it.
    /// (Named `--file` so it doesn't clash with the global `--output` format flag.)
    #[arg(long = "file", value_name = "FILE")]
    file: Option<PathBuf>,
    /// Overwrite `--file` if the path already exists.
    #[arg(long = "force")]
    force: bool,
    /// Print the JSON Schema for this request instead of a filled example.
    /// (Named `--request-schema` so it doesn't clash with the global `--schema` flag.)
    #[arg(long = "request-schema")]
    request_schema: bool,
}

/// `gddy appointments <group> example` for a fixed request body.
pub(crate) fn example_command(kind: ExampleKind, summary: &'static str) -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<ExampleArgs, _, _, _>(
        CommandSpec::from_args::<ExampleArgs>("example", summary)
            .with_system("appointments")
            .with_tier(Tier::Read)
            .no_auth(true)
            .mutates(true)
            .handles_dry_run(true),
        move |ctx, args: ExampleArgs| async move { run_example(kind, &ctx, args).await },
    )
}

#[derive(Debug, Clone, clap::Args)]
struct BookingExampleArgs {
    /// Which booking request to show.
    #[arg(long = "for", value_enum)]
    for_kind: BookingExampleFor,
    #[command(flatten)]
    common: ExampleArgs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum BookingExampleFor {
    Slots,
    Reserve,
    Reschedule,
    Reassign,
    Participants,
}

impl From<BookingExampleFor> for ExampleKind {
    fn from(value: BookingExampleFor) -> Self {
        match value {
            BookingExampleFor::Slots => Self::Slots,
            BookingExampleFor::Reserve => Self::Reserve,
            BookingExampleFor::Reschedule => Self::Reschedule,
            BookingExampleFor::Reassign => Self::Reassign,
            BookingExampleFor::Participants => Self::Participants,
        }
    }
}

/// `gddy appointments booking example --for <kind>`.
pub(crate) fn booking_example_command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<BookingExampleArgs, _, _, _>(
        CommandSpec::from_args::<BookingExampleArgs>(
            "example",
            "Print a starter JSON file for booking slots or reserve",
        )
        .with_long(
            "Write or print a starter JSON file for booking commands that take \
             `--input`. Use `--for slots` or `--for reserve` for the common flow, \
             and `--request-schema` when you want the field list instead of a filled example.",
        )
        .with_system("appointments")
        .with_tier(Tier::Read)
        .no_auth(true)
        .mutates(true)
        .handles_dry_run(true),
        |ctx, args: BookingExampleArgs| async move {
            run_example(ExampleKind::from(args.for_kind), &ctx, args.common).await
        },
    )
}

async fn run_example(
    kind: ExampleKind,
    ctx: &cli_engine::CommandContext,
    args: ExampleArgs,
) -> Result<CommandResult> {
    let payload = if args.request_schema {
        kind.schema()
    } else {
        serde_json::from_str(kind.sample_json()).map_err(|e| {
            CliCoreError::message(format!("appointments example JSON is invalid: {e}"))
        })?
    };
    let text = serde_json::to_string_pretty(&payload)
        .map_err(|e| CliCoreError::message(format!("failed to format example JSON: {e}")))?;

    match args.file.as_deref() {
        None => Ok(CommandResult::new(payload)),
        Some(path) => {
            let existed = path.exists();
            if existed && !args.force {
                return Err(CliCoreError::message(format!(
                    "{} already exists; pass --force to overwrite",
                    path.display()
                )));
            }
            if ctx.dry_run() {
                return Ok(CommandResult::new(serde_json::json!({
                    "path": path.display().to_string(),
                    "action": if existed { "would overwrite" } else { "would create" },
                }))
                .with_dry_run());
            }
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent).map_err(|e| {
                    CliCoreError::message(format!(
                        "cannot create directory {}: {e}",
                        parent.display()
                    ))
                })?;
            }
            cli_engine::fs::write_string_atomic(path, &text)?;
            Ok(CommandResult::new(serde_json::json!({
                "path": path.display().to_string(),
                "action": if existed { "overwritten" } else { "created" },
            })))
        }
    }
}

const SCHEDULE_CREATE: &str = r#"{
  "owner": {
    "type": "TENANT",
    "id": "57d5e0f1-ef48-4a87-aa1f-e083fe936801"
  },
  "recurrenceRules": [
    {
      "startTime": "2026-01-05T15:00:00Z",
      "duration": "PT8H",
      "recurrence": "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR"
    }
  ]
}"#;

const RESOURCE_CREATE: &str = r#"{
  "type": "STAFF",
  "name": "Alex Rivera",
  "capacity": 1,
  "allocationMode": "EXCLUSIVE",
  "status": "ACTIVE"
}"#;

const SERVICE_CREATE: &str = r#"{
  "name": "30-minute consultation",
  "duration": "PT30M",
  "approvalMode": "AUTOMATIC",
  "status": "ACTIVE",
  "resourceRequirements": [
    {
      "resourceIds": ["6b2c1a90-4d3e-4f5a-9c8b-1a2b3c4d5e6f"],
      "minQuantity": 1,
      "capacityUnits": 1
    }
  ]
}"#;

const OVERRIDE_CREATE: &str = r#"{
  "type": "UNAVAILABLE",
  "startTime": "2026-07-04T00:00:00Z",
  "endTime": "2026-07-05T00:00:00Z"
}"#;

const SLOTS: &str = r#"{
  "serviceId": "7c3d2b01-5e4f-406b-ad9c-2b3c4d5e6f70",
  "startTime": "2026-01-12T15:00:00Z",
  "endTime": "2026-01-16T23:00:00Z"
}"#;

const RESERVE: &str = r#"{
  "serviceId": "7c3d2b01-5e4f-406b-ad9c-2b3c4d5e6f70",
  "startTime": "2026-01-12T16:00:00Z",
  "participants": [
    { "name": "Jordan Lee" }
  ]
}"#;

const RESCHEDULE: &str = r#"{
  "startTime": "2026-01-13T17:00:00Z"
}"#;

const REASSIGN: &str = r#"{
  "resourceSelections": [
    {
      "requirementId": "8d4e3c12-6f50-417c-be0d-3c4d5e6f7081",
      "quantity": 1,
      "resourceIds": ["6b2c1a90-4d3e-4f5a-9c8b-1a2b3c4d5e6f"]
    }
  ]
}"#;

const PARTICIPANTS: &str = r#"{
  "participants": [
    { "name": "Jordan Lee" }
  ]
}"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_deserialize_into_request_types() {
        ExampleKind::Schedule
            .parse_sample::<types::CreateScheduleRequest>()
            .expect("schedule");
        ExampleKind::Resource
            .parse_sample::<types::CreateResourceRequest>()
            .expect("resource");
        ExampleKind::Service
            .parse_sample::<types::CreateServiceRequest>()
            .expect("service");
        ExampleKind::Override
            .parse_sample::<types::CreateScheduleOverrideRequest>()
            .expect("override");
        ExampleKind::Slots
            .parse_sample::<types::FindAvailableSlotsRequest>()
            .expect("slots");
        ExampleKind::Reserve
            .parse_sample::<types::ReserveBookingRequest>()
            .expect("reserve");
        ExampleKind::Reschedule
            .parse_sample::<types::RescheduleBookingRequest>()
            .expect("reschedule");
        ExampleKind::Reassign
            .parse_sample::<types::ReassignBookingRequest>()
            .expect("reassign");
        ExampleKind::Participants
            .parse_sample::<types::UpdateBookingParticipantsRequest>()
            .expect("participants");
    }

    #[test]
    fn schemas_are_objects() {
        for kind in [
            ExampleKind::Schedule,
            ExampleKind::Resource,
            ExampleKind::Service,
            ExampleKind::Override,
            ExampleKind::Slots,
            ExampleKind::Reserve,
            ExampleKind::Reschedule,
            ExampleKind::Reassign,
            ExampleKind::Participants,
        ] {
            let schema = kind.schema();
            assert!(
                schema.is_object(),
                "{kind:?} schema should be an object: {schema}"
            );
        }
    }

    #[test]
    fn placeholder_ids_are_documented() {
        assert!(SCHEDULE_CREATE.contains("57d5e0f1-ef48-4a87-aa1f-e083fe936801"));
        assert!(SERVICE_CREATE.contains("6b2c1a90-4d3e-4f5a-9c8b-1a2b3c4d5e6f"));
        assert!(SLOTS.contains("7c3d2b01-5e4f-406b-ad9c-2b3c4d5e6f70"));
        assert!(REASSIGN.contains("8d4e3c12-6f50-417c-be0d-3c4d5e6f7081"));
    }
}

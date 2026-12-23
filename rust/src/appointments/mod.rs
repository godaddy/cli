//! `gddy appointments` — manage tenants, bookings, and schedule config on the Appointments API.

mod booking;
mod client;
mod common;
mod context;
mod resource;
mod schedule;
mod service;
mod tenant;

use cli_engine::{GroupSpec, Module, RuntimeGroupSpec, Stage};

pub fn module() -> Module {
    Module::new("Appointments", |_ctx| {
        RuntimeGroupSpec::new(
            GroupSpec::new(
                "appointments",
                "Manage appointments tenants, bookings, and schedule config",
            )
            .with_long(
                "Work with the GoDaddy Appointments API.\n\
                    \n\
                    Start with `gddy appointments tenant list`, then \
                    `gddy appointments tenant use <tenant-id>` so later commands \
                    can omit `--tenant-id`. Create bookings with \
                    `gddy appointments booking reserve --input <file.json>`.\n\
                    \n\
                    Configure availability with `schedule`, `resource`, and `service`.\n\
                    \n\
                    Go to `gddy guide appointments` for the reserve → confirm/approve flow.",
            ),
        )
        .with_group(tenant::group())
        .with_group(booking::group())
        .with_group(schedule::group())
        .with_group(resource::group())
        .with_group(service::group())
    })
    .with_feature_flag("appointments", Stage::Beta)
    .with_guides_from_markdown([(
        "appointments.md",
        include_bytes!("guides/appointments.md").as_slice(),
    )])
}

#[cfg(test)]
mod tests {
    use cli_engine::{Cli, CliConfig, Stage};

    #[tokio::test]
    async fn appointments_commands_require_auth() {
        const AUTH_FAILURE_EXIT: i32 = 2;
        let cases: [&[&str]; 6] = [
            &["gddy", "appointments", "tenant", "list", "--output", "json"],
            &[
                "gddy",
                "appointments",
                "tenant",
                "get",
                "--tenant-id",
                "6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b",
                "--output",
                "json",
            ],
            &[
                "gddy",
                "appointments",
                "booking",
                "list",
                "--tenant-id",
                "6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b",
                "--output",
                "json",
            ],
            &[
                "gddy",
                "appointments",
                "schedule",
                "list",
                "--tenant-id",
                "6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b",
                "--output",
                "json",
            ],
            &[
                "gddy",
                "appointments",
                "resource",
                "list",
                "--tenant-id",
                "6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b",
                "--output",
                "json",
            ],
            &[
                "gddy",
                "appointments",
                "service",
                "list",
                "--tenant-id",
                "6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b",
                "--output",
                "json",
            ],
        ];

        for args in cases {
            let cli = Cli::new(
                CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                    .with_min_stage(Stage::Beta)
                    .with_default_auth_provider("godaddy")
                    .with_module(super::module()),
            );
            let output = cli.run(args.iter().copied()).await;
            assert_eq!(
                output.exit_code, AUTH_FAILURE_EXIT,
                "args {args:?} -> {output:?}"
            );
            let json: serde_json::Value =
                serde_json::from_str(&output.rendered).expect("valid json output");
            let message = json["error"]["message"].as_str().unwrap_or_default();
            assert!(message.contains("provider"), "args {args:?} -> {message:?}");
        }
    }
}

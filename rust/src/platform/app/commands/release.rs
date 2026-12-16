//! `gddy platform app release` — tag a new versioned release.

use std::path::PathBuf;

use cli_engine::{CommandResult, CommandSpec, NextActionParam, RuntimeCommandSpec, Tier};
use serde_json::json;

use super::schemas::ApplicationRelease;
use crate::next_action::next_action;
use crate::scopes::{APP_REGISTRY_READ, APP_REGISTRY_WRITE};

mod native_extension;
mod prepare;
#[cfg(test)]
mod tests;

#[derive(Debug, Clone, clap::Args)]
struct ReleaseArgs {
    /// Application ID from `gddy platform app info --name <name>`.
    #[arg(long = "application-id", value_name = "ID")]
    application_id: String,

    /// Semver release version, for example 1.2.3.
    #[arg(long, value_name = "VERSION")]
    version: String,

    /// Release description.
    #[arg(long, value_name = "TEXT")]
    description: Option<String>,

    /// Read the release from this manifest, for example ./godaddy.toml.
    #[arg(long, short = 'c', value_name = "PATH")]
    config: Option<PathBuf>,
}

fn manifest_path(args: &ReleaseArgs, environment: &str) -> cli_engine::Result<PathBuf> {
    let path = args
        .config
        .clone()
        .unwrap_or_else(|| crate::config::config_path(Some(environment)));
    if path.is_absolute() {
        return Ok(path);
    }
    std::env::current_dir()
        .map(|directory| directory.join(path))
        .map_err(|error| {
            crate::error::GddyError::config(format!(
                "could not resolve the manifest's directory: {error}"
            ))
            .into_cli_error()
        })
}

fn preview(prepared: &prepare::PreparedRelease) -> cli_engine::Result<CommandResult> {
    let mut bindings = json!({
        "applicationId": "--application-id",
        "version": "--version",
    });
    if prepared.input.description.is_some() {
        bindings["description"] = json!("--description");
    }
    Ok(CommandResult::new(json!({
        // Retain the engine's former generic preview fields for callers.
        "command": "platform:app:release",
        "action": "dry-run: would execute",
        "planVersion": 1,
        "operation": "createRelease",
        "manifestPath": prepared.manifest_path,
        "version": prepared.input.version,
        "input": prepared.input,
        "bindings": bindings,
        "validation": { "local": "passed", "remote": "notChecked" },
        "warnings": prepared.warnings,
    }))
    .with_dry_run())
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<ReleaseArgs, _, _, _>(
        CommandSpec::from_args::<ReleaseArgs>("release", "Create a new application release")
            .with_long(
                "Tag a new versioned release for a GoDaddy developer-platform \
                application. The version must follow semver (like 1.2.3). A \
                release is required before running `gddy platform app deploy`. \
                Use `gddy platform app info --name <name>` to retrieve the \
                application ID.\n\
                \n\
                Pass --config ./godaddy.toml to select a manifest explicitly. \
                Referenced presentation files are relative to that manifest. \
                Otherwise, use godaddy.toml for prod or godaddy.<env>.toml for \
                the selected environment.\n\
                \n\
                Pass --dry-run --output json to preview the exact release \
                content without signing in or creating a release. \
                The preview validates local content; it does not check whether \
                the application exists or whether you can release it.",
            )
            .with_system("applications")
            .with_tier(Tier::Mutate)
            .handles_dry_run(true)
            // Planning needs no credential. The submitting path still resolves
            // the declared scopes through make_client before sending anything.
            .auth_optional()
            .with_scopes(&[APP_REGISTRY_READ, APP_REGISTRY_WRITE])
            .with_output_schema::<ApplicationRelease>(),
        |ctx, args: ReleaseArgs| async move {
            let path = manifest_path(&args, &ctx.middleware.env)?;
            let prepared = prepare::prepare_release(
                &path,
                args.config.is_some(),
                args.application_id,
                args.version,
                args.description,
                &ctx.middleware.flag_policy,
            )?;
            if ctx.dry_run() {
                return preview(&prepared);
            }

            let client = super::make_client(&ctx).await?;
            let release = client
                .create_release(prepared.input)
                .await
                .map_err(super::client_err)?
                .ok_or_else(|| {
                    crate::error::GddyError::unexpected("createRelease returned no data".to_owned())
                        .into_cli_error()
                })?;
            let data = serde_json::to_value(release).map_err(|error| {
                crate::error::GddyError::unexpected(format!("failed to encode release: {error}"))
                    .into_cli_error()
            })?;
            // Release is keyed by --application-id, not the manifest's name.
            let name_param = NextActionParam::required();
            Ok(CommandResult::new(data).with_next_actions(vec![
                next_action(
                    "platform app deploy --name <name>",
                    "Deploy the released application",
                )
                .with_param("name", name_param.clone()),
                next_action(
                    "platform app info --name <name>",
                    "Inspect application and latest release",
                )
                .with_param("name", name_param),
            ]))
        },
    )
}

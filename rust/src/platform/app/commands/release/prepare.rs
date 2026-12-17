//! Prepare the same release input for preview and submission.

use std::path::{Path, PathBuf};

use cli_engine::FlagPolicy;
use platform_app_client::create_release::{
    ApplicationActionCreateInput, ApplicationSettingCreateInput,
    ApplicationSubscriptionCreateInput, ApplicationUiExtensionCreateInput, FeatureDependencyInput,
    FeatureDependencyState, MutationCreateReleaseInput,
};
use serde_json::{Value, json};

use super::native_extension;
use crate::config::settings_form::{
    SettingPresentation, presentation_from_json, validate_presentation,
};

pub(super) struct PreparedRelease {
    pub manifest_path: PathBuf,
    pub input: MutationCreateReleaseInput,
    pub warnings: Vec<String>,
}

/// Resolve and validate local inputs before either previewing or submitting.
pub(super) fn prepare_release(
    config_path: &Path,
    require_manifest: bool,
    application_id: String,
    version: String,
    description: Option<String>,
    flag_policy: &FlagPolicy,
) -> cli_engine::Result<PreparedRelease> {
    let manifest_dir = config_path.parent().unwrap_or_else(|| Path::new(""));
    let config = load_manifest(config_path)?;
    let mut warnings = Vec::new();
    if config.is_none() {
        if require_manifest {
            return Err(crate::error::GddyError::config(format!(
                "manifest {} was not found",
                config_path.display()
            ))
            .with_fix("Pass --config with the path to an existing godaddy.toml manifest.")
            .into_cli_error());
        }
        let warning = format!(
            "no manifest found at {}; releasing with empty actions, subscriptions, uiExtensions, and settings",
            config_path.display()
        );
        tracing::warn!(path = %config_path.display(), "{warning}");
        warnings.push(warning);
    }

    let (actions, subscriptions, ui_extensions, settings, feature_dependencies, native_extension) =
        match config {
            Some(config) => {
                let actions = config
                    .actions
                    .iter()
                    .map(|action| ApplicationActionCreateInput {
                        name: action.name.clone(),
                        url: action.url.clone(),
                    })
                    .collect();
                let subscriptions = config
                    .subscriptions
                    .as_ref()
                    .map(|subscriptions| {
                        subscriptions
                            .webhook
                            .iter()
                            .map(|webhook| ApplicationSubscriptionCreateInput {
                                name: webhook.name.clone(),
                                events: webhook.events.clone(),
                                url: webhook.url.clone(),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let ui_extensions = build_ui_extensions(&config)?;
                let settings = build_settings(&config, manifest_dir)?;
                let feature_dependencies = build_feature_dependencies(&config);
                let native_extension =
                    native_extension::native_extension_draft_if_visible(&config, flag_policy);
                (
                    actions,
                    subscriptions,
                    ui_extensions,
                    settings,
                    feature_dependencies,
                    native_extension,
                )
            }
            None => (
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
                None,
            ),
        };

    let mut input = MutationCreateReleaseInput {
        application_id,
        version,
        description,
        actions: Some(actions),
        subscriptions: Some(subscriptions),
        settings: Some(settings),
        application_dependencies: None,
        feature_dependencies: Some(feature_dependencies),
        mcp_servers: None,
        native_extensions: None,
        scopes: None,
        ui_extensions: None,
    };
    native_extension::apply_native_extensions(
        &mut input,
        &ui_extensions,
        native_extension.as_ref(),
    )?;
    input.ui_extensions = Some(ui_extensions);

    Ok(PreparedRelease {
        manifest_path: config_path.to_owned(),
        input,
        warnings,
    })
}

/// Build one `uiExtensions` release entry, enforcing the API's one-target-per-
/// extension limit. `target` is omitted when the extension has no targets.
fn ui_extension_entry(
    name: &str,
    handle: &str,
    source: &str,
    kind: &str,
    targets: &[crate::config::ExtensionTarget],
) -> cli_engine::Result<ApplicationUiExtensionCreateInput> {
    if targets.len() > 1 {
        return Err(cli_engine::CliCoreError::message(format!(
            "UI extension '{name}' has {} targets, but only one target is supported per extension during release",
            targets.len()
        )));
    }
    Ok(ApplicationUiExtensionCreateInput {
        name: Some(name.to_owned()),
        handle: Some(handle.to_owned()),
        source: Some(source.to_owned()),
        type_: kind.to_owned(),
        target: targets.first().map(|t| t.target.clone()),
    })
}

/// Resolves a setting's presentation from `presentation` or `presentationFile`.
fn resolve_presentation(
    setting: &crate::config::SettingConfig,
    manifest_dir: &Path,
) -> cli_engine::Result<SettingPresentation> {
    match (&setting.presentation, &setting.presentation_file) {
        (Some(_), Some(_)) => Err(crate::error::GddyError::validation(format!(
            "setting '{}' has both presentation and presentationFile — provide only one",
            setting.slug
        ))
        .into_cli_error()),
        (Some(p), None) => Ok(p.clone()),
        (None, Some(file)) => {
            let path = manifest_dir.join(file);
            let content = std::fs::read_to_string(&path).map_err(|e| {
                crate::error::GddyError::validation(format!(
                    "setting '{}' presentationFile {} could not be read: {e}",
                    setting.slug,
                    path.display()
                ))
                .into_cli_error()
            })?;
            presentation_from_json(&content).map_err(|e| {
                crate::error::GddyError::validation(format!(
                    "setting '{}' presentationFile {} is invalid: {e}",
                    setting.slug,
                    path.display()
                ))
                .into_cli_error()
            })
        }
        (None, None) => Err(crate::error::GddyError::validation(format!(
            "setting '{}' has no presentation — add a [settings.presentation] block or a presentationFile before releasing",
            setting.slug
        ))
        .into_cli_error()),
    }
}

/// Build one `settings` release entry from a placement-only `[[settings]]`
/// block plus its presentation (inline or file-sourced).
fn setting_entry(
    setting: &crate::config::SettingConfig,
    manifest_dir: &Path,
) -> cli_engine::Result<ApplicationSettingCreateInput> {
    let presentation = resolve_presentation(setting, manifest_dir)?;
    let mut errors = Vec::new();
    validate_presentation(
        &presentation,
        &setting.capabilities,
        &mut errors,
        "presentation",
    );
    if !errors.is_empty() {
        return Err(crate::error::GddyError::validation(format!(
            "setting '{}' presentation is invalid: {}",
            setting.slug,
            errors.join("; ")
        ))
        .into_cli_error());
    }
    let mut presentation_json = serde_json::to_value(&presentation)
        .map_err(|e| cli_engine::CliCoreError::message(e.to_string()))?;
    if let Value::Object(map) = &mut presentation_json {
        match &presentation {
            SettingPresentation::Form(_) => {
                map.insert("type".to_owned(), json!("form"));
                map.insert("schemaVersion".to_owned(), json!("settings-form-v1"));
            }
            SettingPresentation::Link(_) => {
                map.insert("type".to_owned(), json!("link"));
                map.insert("schemaVersion".to_owned(), json!("settings-link-v1"));
            }
        }
    }

    Ok(ApplicationSettingCreateInput {
        group_slug: setting.group.clone(),
        app_setting_slug: setting.slug.clone(),
        entry_path: setting.entry_path.clone(),
        presentation: presentation_json,
        title: setting.title.clone(),
        title_key: None,
        description: setting.description.clone(),
        description_key: None,
        icon_name: setting.icon.as_ref().map(|icon| icon.name.clone()),
        icon_library: setting.icon.as_ref().map(|icon| icon.library.clone()),
        order: setting.order,
        capabilities: (!setting.capabilities.is_empty()).then(|| setting.capabilities.clone()),
        metadata: setting.metadata.clone(),
    })
}

/// Map godaddy.toml `[[settings]]` placements to the release `settings` input.
fn build_settings(
    config: &crate::config::Config,
    manifest_dir: &Path,
) -> cli_engine::Result<Vec<ApplicationSettingCreateInput>> {
    config
        .settings
        .iter()
        .map(|s| setting_entry(s, manifest_dir))
        .collect()
}

/// Map godaddy.toml `[[dependencies]]` feature entries to the release
/// `featureDependencies` input.
fn build_feature_dependencies(config: &crate::config::Config) -> Vec<FeatureDependencyInput> {
    use crate::config::FeatureDependencyState as State;
    config
        .dependencies
        .iter()
        .flat_map(|d| &d.feature)
        .map(|f| FeatureDependencyInput {
            name: f.name.clone(),
            state: match f.state {
                State::Required => FeatureDependencyState::REQUIRED,
                State::Excluded => FeatureDependencyState::EXCLUDED,
                State::Enabled => FeatureDependencyState::ENABLED,
                State::Disabled => FeatureDependencyState::DISABLED,
            },
        })
        .collect()
}

/// Missing manifest returns `Ok(None)`; a manifest that exists but fails to
/// read, parse, or validate is an error rather than a silent empty fallback.
fn load_manifest(path: &Path) -> cli_engine::Result<Option<crate::config::Config>> {
    match crate::config::read_config(path) {
        Ok(config) => Ok(Some(config)),
        Err(crate::config::ConfigError::NotFound { .. }) => Ok(None),
        Err(e) => Err(crate::error::GddyError::config(format!(
            "failed to load {}: {e}",
            path.display()
        ))
        .into_cli_error()),
    }
}

/// Map godaddy.toml extensions (embed / checkout / blocks) to the release
/// `uiExtensions` input. Mirrors the TS release mapping (single target each).
fn build_ui_extensions(
    config: &crate::config::Config,
) -> cli_engine::Result<Vec<ApplicationUiExtensionCreateInput>> {
    let mut out = Vec::new();
    let Some(exts) = &config.extensions else {
        return Ok(out);
    };
    for e in &exts.embed {
        out.push(ui_extension_entry(
            &e.name, &e.handle, &e.source, "embed", &e.targets,
        )?);
    }
    for e in &exts.checkout {
        out.push(ui_extension_entry(
            &e.name, &e.handle, &e.source, "checkout", &e.targets,
        )?);
    }
    if let Some(b) = &exts.blocks {
        // Blocks carries no name/handle/targets in config; use the same fixed
        // identifiers the TS release path uses.
        out.push(ApplicationUiExtensionCreateInput {
            name: Some("Blocks".to_owned()),
            handle: Some("blocks".to_owned()),
            source: Some(b.source.clone()),
            type_: "blocks".to_owned(),
            target: None,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests;

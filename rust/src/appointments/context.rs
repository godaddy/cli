//! Persisted tenant selection for `gddy appointments`.
//!
//! Modeled on [`crate::commerce::store::context`]: a small TOML file under the
//! gddy config directory, keyed by environment, with atomic writes and a sibling
//! lock file. Resolution order for a tenant id:
//!
//! 1. `--tenant-id` (or a positional argument, depending on the caller),
//! 2. `GDDY_APPOINTMENTS_TENANT_ID_<ENV>`,
//! 3. `GDDY_APPOINTMENTS_TENANT_ID`,
//! 4. the selection persisted for the active environment.

use std::{collections::BTreeMap, path::Path};

use cli_engine::{CliCoreError, Result, fs::config_base_dir};
use serde::{Deserialize, Serialize};

use crate::{environments, error::GddyError};

/// Environment variable that selects a tenant for any environment.
pub(crate) const TENANT_ID_ENV_VAR: &str = "GDDY_APPOINTMENTS_TENANT_ID";

const TENANT_FILE_NAME: &str = "appointments.toml";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TenantEntry {
    pub(crate) tenant_id: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TenantRegistry {
    #[serde(default)]
    tenants: BTreeMap<String, TenantEntry>,
}

impl TenantRegistry {
    fn load(path: &Path) -> Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(contents) => toml::from_str(&contents).map_err(|error| unreadable(path, &error)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(unreadable(path, &error)),
        }
    }

    fn save(&self, path: &Path) -> Result<()> {
        let contents = toml::to_string_pretty(self).map_err(|error| {
            CliCoreError::message(format!("failed to serialize the tenant selection: {error}"))
        })?;
        cli_engine::fs::write_string_atomic(path, &contents)
    }
}

struct RegistryLock {
    _file: std::fs::File,
}

impl RegistryLock {
    fn acquire(registry: &Path) -> Result<Self> {
        let lock_path = registry.with_file_name(format!("{TENANT_FILE_NAME}.lock"));
        let failed = |action: &str, error: std::io::Error| {
            CliCoreError::message(format!(
                "failed to {action} {}: {error}",
                lock_path.display()
            ))
        };
        if let Some(parent) = lock_path.parent() {
            create_private_dirs(parent)
                .map_err(|error| failed("create the directory for", error))?;
        }
        let mut options = std::fs::OpenOptions::new();
        options.create(true).write(true).truncate(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        let file = options
            .open(&lock_path)
            .map_err(|error| failed("open", error))?;
        file.lock().map_err(|error| failed("lock", error))?;
        Ok(Self { _file: file })
    }
}

fn create_private_dirs(dir: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder.create(dir)
}

fn unreadable(path: &Path, error: &dyn std::fmt::Display) -> CliCoreError {
    GddyError::config(format!(
        "cannot read the saved tenant selection {}: {error}",
        path.display()
    ))
    .with_fix(
        "Fix or delete that file, then select a tenant again with: gddy appointments tenant use <tenant-id>",
    )
    .into_cli_error()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TenantIdInput {
    Flag,
    Argument,
}

impl TenantIdInput {
    fn origin(self) -> &'static str {
        match self {
            Self::Flag => "--tenant-id",
            Self::Argument => "<TENANT_ID>",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TenantIdSource {
    Flag,
    EnvVarForEnv,
    EnvVar,
    File,
}

impl TenantIdSource {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Flag => "flag",
            Self::EnvVarForEnv => "env-per-env",
            Self::EnvVar => "env",
            Self::File => "file",
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ResolvedTenant {
    pub(crate) tenant_id: String,
    pub(crate) source: TenantIdSource,
    /// Full persisted record when the id came from the saved selection.
    #[allow(dead_code)]
    pub(crate) entry: Option<TenantEntry>,
}

fn env_var_for(env: &str) -> String {
    format!("{TENANT_ID_ENV_VAR}_{}", environments::env_prefix(env))
}

pub(crate) fn registry_path() -> Option<std::path::PathBuf> {
    config_base_dir().map(|dir| dir.join("gddy").join(TENANT_FILE_NAME))
}

fn parse_tenant_id(value: &str, origin: &str) -> Result<String> {
    uuid::Uuid::parse_str(value.trim())
        .map(|id| id.hyphenated().to_string())
        .map_err(|_| {
            GddyError::validation(format!("{origin} is not a tenant id: {value:?}"))
                .with_fix(
                    "A tenant id is a UUID such as 6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b. \
                     List yours with: gddy appointments tenant list",
                )
                .into_cli_error()
        })
}

pub(crate) fn lookup(
    env: &str,
    explicit: Option<&str>,
    input: TenantIdInput,
) -> Result<Option<ResolvedTenant>> {
    resolve_with(
        env,
        explicit,
        input,
        |name| std::env::var_os(name),
        || match registry_path() {
            Some(path) => TenantRegistry::load(&path),
            None => Ok(TenantRegistry::default()),
        },
    )
}

fn resolve_with(
    env: &str,
    explicit: Option<&str>,
    input: TenantIdInput,
    get_env: impl Fn(&str) -> Option<std::ffi::OsString>,
    registry: impl FnOnce() -> Result<TenantRegistry>,
) -> Result<Option<ResolvedTenant>> {
    if let Some(value) = explicit {
        return Ok(Some(ResolvedTenant {
            tenant_id: parse_tenant_id(value, input.origin())?,
            source: TenantIdSource::Flag,
            entry: None,
        }));
    }

    let per_env = env_var_for(env);
    for (name, source) in [
        (per_env.as_str(), TenantIdSource::EnvVarForEnv),
        (TENANT_ID_ENV_VAR, TenantIdSource::EnvVar),
    ] {
        let value = get_env(name).map(|value| value.to_string_lossy().into_owned());
        if let Some(value) = value.filter(|value| !value.trim().is_empty()) {
            return Ok(Some(ResolvedTenant {
                tenant_id: parse_tenant_id(&value, name)?,
                source,
                entry: None,
            }));
        }
    }

    let Some(entry) = registry()?.tenants.remove(env) else {
        return Ok(None);
    };
    let origin = format!("the saved tenant for the {env} environment");
    Ok(Some(ResolvedTenant {
        tenant_id: parse_tenant_id(&entry.tenant_id, &origin)?,
        source: TenantIdSource::File,
        entry: Some(entry),
    }))
}

pub(crate) fn saved_tenant(env: &str) -> Result<Option<TenantEntry>> {
    match registry_path() {
        Some(path) => Ok(TenantRegistry::load(&path)?.tenants.remove(env)),
        None => Ok(None),
    }
}

pub(crate) fn save_tenant(env: &str, entry: TenantEntry) -> Result<()> {
    save_tenant_at(&required_registry_path()?, env, entry)
}

pub(crate) fn clear_tenant(env: &str) -> Result<Option<TenantEntry>> {
    match registry_path() {
        Some(path) => clear_tenant_at(&path, env),
        None => Ok(None),
    }
}

pub(crate) fn check_can_save() -> Result<()> {
    let path = required_registry_path()?;
    TenantRegistry::load(&path)?;
    check_lock_is_openable(&path)
}

/// Fails if the lock file next to `registry` cannot be opened for writing.
/// A missing lock file is fine (the real save creates it). Nothing is created,
/// truncated, or locked here — matching `commerce::store::context::check_can_save`.
fn check_lock_is_openable(registry: &Path) -> Result<()> {
    let lock_path = registry.with_file_name(format!("{TENANT_FILE_NAME}.lock"));
    match std::fs::OpenOptions::new().write(true).open(&lock_path) {
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(CliCoreError::message(format!(
            "failed to open {}: {error}",
            lock_path.display()
        ))),
    }
}

fn required_registry_path() -> Result<std::path::PathBuf> {
    registry_path().ok_or_else(|| {
        GddyError::config("cannot find a config directory for the tenant selection")
            .with_fix("Set XDG_CONFIG_HOME, or ensure your home directory is available.")
            .into_cli_error()
    })
}

fn save_tenant_at(path: &Path, env: &str, entry: TenantEntry) -> Result<()> {
    let _lock = RegistryLock::acquire(path)?;
    let mut registry = TenantRegistry::load(path)?;
    registry.tenants.insert(env.to_owned(), entry);
    registry.save(path)
}

fn clear_tenant_at(path: &Path, env: &str) -> Result<Option<TenantEntry>> {
    let _lock = RegistryLock::acquire(path)?;
    let mut registry = TenantRegistry::load(path)?;
    let removed = registry.tenants.remove(env);
    registry.save(path)?;
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_prefers_explicit_flag_over_env() {
        let resolved = resolve_with(
            "prod",
            Some("6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b"),
            TenantIdInput::Flag,
            |_| {
                Some(std::ffi::OsString::from(
                    "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
                ))
            },
            || Ok(TenantRegistry::default()),
        )
        .expect("resolve")
        .expect("some tenant");
        assert_eq!(resolved.tenant_id, "6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b");
        assert_eq!(resolved.source, TenantIdSource::Flag);
    }

    #[test]
    fn resolve_rejects_non_uuid() {
        let err = resolve_with(
            "prod",
            Some("not-a-uuid"),
            TenantIdInput::Flag,
            |_| None,
            || Ok(TenantRegistry::default()),
        )
        .expect_err("invalid id");
        let envelope = cli_engine::build_error_envelope(&err, "appointments");
        assert!(
            envelope
                .error
                .as_ref()
                .is_some_and(|e| e.message.contains("not a tenant id")),
            "{envelope:?}"
        );
    }

    #[test]
    fn resolve_uses_persisted_selection_last() {
        let mut registry = TenantRegistry::default();
        registry.tenants.insert(
            "prod".to_owned(),
            TenantEntry {
                tenant_id: "6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b".to_owned(),
            },
        );
        let resolved = resolve_with(
            "prod",
            None,
            TenantIdInput::Flag,
            |_| None,
            || Ok(registry.clone()),
        )
        .expect("resolve")
        .expect("some tenant");
        assert_eq!(resolved.source, TenantIdSource::File);
        assert_eq!(resolved.tenant_id, "6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b");
    }
}

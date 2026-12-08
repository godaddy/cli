//! `gddy platform app init` — register a new application and write godaddy.toml.

use cli_engine::{
    CommandResult, CommandSpec, NextActionParam, RuntimeCommandSpec, TableColumn, Tier,
};
use platform_app_client::create_application::MutationCreateApplicationInput;
use serde_json::json;

use super::distribution_type::DistributionTypeArg;
use super::schemas::ApplicationInit;
use crate::next_action::{next_action, required_value};
use crate::platform::app::onboarding::ensure_ready_for_app_init;
use crate::scopes::{APP_REGISTRY_READ, APP_REGISTRY_WRITE};

#[derive(Debug, Clone, clap::Args)]
struct InitArgs {
    /// Application name (used as label if --label isn't set).
    #[arg(long, short = 'n', value_name = "NAME")]
    name: Option<String>,

    /// Display label (defaults to name).
    #[arg(long, value_name = "LABEL")]
    label: Option<String>,

    /// Application description.
    #[arg(long, value_name = "TEXT")]
    description: Option<String>,

    /// Application URL (must be public HTTP or HTTPS).
    #[arg(long, value_name = "URL")]
    url: Option<String>,

    /// Proxy URL (must be public HTTP or HTTPS).
    #[arg(long, value_name = "URL")]
    proxy_url: Option<String>,

    /// Comma-separated authorization scopes.
    #[arg(long, value_name = "SCOPES")]
    scopes: Option<String>,

    /// Who can install the application: `public` (anyone, through the
    /// marketplace) or `private` (your organization only). Omit to use the
    /// default for new applications.
    #[arg(long, value_name = "TYPE", value_enum, ignore_case = true)]
    distribution_type: Option<DistributionTypeArg>,

    /// Read defaults from this config file.
    #[arg(long, short = 'c', value_name = "PATH")]
    config: Option<String>,

    /// Accept GoDaddy Developer agreements without a prompt when onboarding
    /// is still pending (required for non-TTY).
    #[arg(long)]
    accept_agreements: bool,

    /// [DEPRECATED: use `gddy platform app import <name>`] Fetch an
    /// already-registered application's remote config and its latest
    /// release's webhook subscriptions into godaddy.toml, instead of
    /// creating a new application. --description, --url, --proxy-url, and
    /// --scopes override the corresponding fetched value if also provided,
    /// matching v0.2.14's --from-existing (--label is accepted for
    /// compatibility but, as in v0.2.14, isn't applied here).
    #[arg(long, value_name = "NAME", conflicts_with_all = ["accept_agreements", "name", "config", "distribution_type"])]
    from_existing: Option<String>,

    /// With --from-existing, skip the confirmation/abort when the local
    /// godaddy.toml has webhook subscriptions not present in the
    /// application's latest published release.
    #[arg(long, requires = "from_existing")]
    force: bool,
}

fn validate_resolved_redirect_uris(
    redirect_uris: Option<&[String]>,
    app_url: &str,
) -> cli_engine::Result<()> {
    crate::config::validate_redirect_uris_for_url(redirect_uris, app_url).map_err(|message| {
        crate::error::GddyError::validation(format!("Invalid application configuration: {message}"))
            .into_cli_error()
    })
}

/// Resolved application fields that `init` always sends.
struct CreateFields {
    name: String,
    label: String,
    description: String,
    url: String,
    proxy_url: String,
    organization_id: String,
    scopes: Vec<String>,
    redirect_uris: Option<Vec<String>>,
}

/// An unset distribution type is left out of the request (see
/// `OmitNoneInInputs` in `platform-app-client/build.rs`) so the registry
/// default applies.
fn create_input(
    fields: CreateFields,
    distribution_type: Option<DistributionTypeArg>,
) -> MutationCreateApplicationInput {
    MutationCreateApplicationInput {
        name: fields.name,
        label: fields.label,
        description: Some(fields.description),
        url: Some(fields.url),
        proxy_url: Some(fields.proxy_url),
        organization_id: Some(fields.organization_id),
        authorization_scopes: Some(fields.scopes),
        redirect_uris: fields.redirect_uris,
        distribution_type: distribution_type.map(Into::into),
    }
}

/// `filesWritten` is a small path-by-kind object (`config`/`env`), so it
/// renders as an indented property bag instead of a raw JSON dump.
fn init_view_columns() -> Vec<TableColumn> {
    vec![
        TableColumn::new("id", "ID"),
        TableColumn::new("name", "Name"),
        TableColumn::new("status", "Status"),
        TableColumn::new("distributionType", "Distribution Type"),
        TableColumn::new("clientId", "Client ID"),
        TableColumn::new("orgId", "Org ID"),
        TableColumn::new("url", "URL").no_truncate(true),
        TableColumn::new("proxyUrl", "Proxy URL").no_truncate(true),
        TableColumn::new("authorizationScopes", "Authorization Scopes"),
        TableColumn::new("oauthGrantTypes", "OAuth Grant Types"),
        TableColumn::new("filesWritten", "Files Written").nested(vec![
            TableColumn::new("config", "Config").no_truncate(true),
            TableColumn::new("env", "Env").no_truncate(true),
        ]),
    ]
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<InitArgs, _, _, _>(
        CommandSpec::from_args::<InitArgs>("init", "Create and initialize a new application")
            .with_long(
                "Register a new GoDaddy developer-platform application and write a \
                godaddy.toml manifest to the current directory. The manifest captures the \
                application name, URL, authorization scopes, and any actions or extensions \
                added later. Run `gddy platform app validate <name>` to confirm the remote \
                application is healthy, then `gddy platform app release` to create a versioned \
                release.",
            )
            .with_system("applications")
            .with_tier(Tier::Mutate)
            .with_scopes(&[APP_REGISTRY_READ, APP_REGISTRY_WRITE])
            .with_output_schema::<ApplicationInit>()
            .with_view(init_view_columns()),
        |ctx, args: InitArgs| async move {
            if let Some(name) = args.from_existing {
                tracing::warn!(
                    "`init --from-existing` is deprecated and will be removed in a future \
                     release; use `gddy platform app import {name}` instead."
                );
                let overrides = super::import::ImportOverrides {
                    description: args.description,
                    url: args.url,
                    proxy_url: args.proxy_url,
                    scopes: args.scopes,
                };
                return super::import::run(&ctx, name, args.force, overrides).await;
            }

            let env = ctx.middleware.env.clone();
            let config_path = crate::config::config_path(Some(&env));

            let accept_agreements = args.accept_agreements;

            // Seed defaults only from an explicit --config; a bad/missing --config is fatal.
            let existing = match args.config.as_deref() {
                Some(path) => Some(
                    crate::config::read_config(std::path::Path::new(path)).map_err(|e| {
                        crate::error::GddyError::config(format!("invalid config: {e}"))
                            .into_cli_error()
                    })?,
                ),
                None => None,
            };

            // Resolve each field: CLI flag, else the existing config's value, else a default.
            let name = args
                .name
                .or_else(|| existing.as_ref().map(|c| c.name.clone()))
                .unwrap_or_default();
            let description = args
                .description
                .or_else(|| existing.as_ref().and_then(|c| c.description.clone()))
                .unwrap_or_default();
            let url = args
                .url
                .or_else(|| existing.as_ref().map(|c| c.url.clone()))
                .unwrap_or_default();
            let proxy_url = args
                .proxy_url
                .or_else(|| existing.as_ref().map(|c| c.proxy_url.clone()))
                .unwrap_or_default();
            let scopes: Vec<String> = args
                .scopes
                .map(|s| {
                    s.split(',')
                        .map(|p| p.trim())
                        .filter(|p| !p.is_empty())
                        .map(str::to_owned)
                        .collect()
                })
                .or_else(|| existing.as_ref().map(|c| c.authorization_scopes.clone()))
                .unwrap_or_default();
            let redirect_uris = existing
                .as_ref()
                .and_then(|config| config.redirect_uris.clone());
            let label = args.label.unwrap_or_else(|| name.clone());

            for (message, empty) in [
                ("Application name is required", name.is_empty()),
                (
                    "Application description is required",
                    description.is_empty(),
                ),
                ("Application URL is required", url.is_empty()),
                ("Proxy URL is required", proxy_url.is_empty()),
                ("Authorization scopes are required", scopes.is_empty()),
            ] {
                if empty {
                    return Err(cli_engine::CliCoreError::message(message));
                }
            }

            // Reject names that cannot be written to a valid godaddy.toml.
            if !crate::config::is_valid_app_name(&name) {
                return Err(crate::error::GddyError::validation(format!(
                    "Application name must be 3-255 lowercase letters, digits, or hyphens \
                     (got {name:?})"
                ))
                .into_cli_error());
            }

            for (field, u) in [("url", &url), ("proxyUrl", &proxy_url)] {
                if !crate::platform::app::public_url::is_public_routable_url(u) {
                    return Err(crate::error::GddyError::validation(format!(
                        "Invalid application configuration: {field} must be a publicly-resolvable \
                         http(s) URL (localhost, loopback, and private IPs are not allowed)"
                    ))
                    .into_cli_error());
                }
            }

            validate_resolved_redirect_uris(redirect_uris.as_deref(), &url)?;

            let credential = ctx.credential().await?;
            let onboarding =
                ensure_ready_for_app_init(&credential.token, &env, accept_agreements).await?;

            let client = super::make_client(&ctx).await?;
            let app = client
                .create_application(create_input(
                    CreateFields {
                        name: name.clone(),
                        label: label.clone(),
                        description: description.clone(),
                        url: url.clone(),
                        proxy_url: proxy_url.clone(),
                        organization_id: onboarding.org_id.clone(),
                        scopes: scopes.clone(),
                        redirect_uris: redirect_uris.clone(),
                    },
                    args.distribution_type,
                ))
                .await
                .map_err(super::client_err)?
                .ok_or_else(|| {
                    crate::error::GddyError::unexpected(
                        "createApplication returned no data".to_owned(),
                    )
                    .into_cli_error()
                })?;
            // Credentials/secrets the API returns (all selected by create_application).
            let client_id = app.client_id.clone().unwrap_or_default();
            let client_secret = app.client_secret.clone().unwrap_or_default();
            let secret = app.secret.clone().unwrap_or_default();
            let public_key = app.public_key.clone().unwrap_or_default();

            // Best-effort local writes: app create already succeeded. Only paths that
            // actually write are included in filesWritten.
            let config = crate::config::Config {
                name: name.clone(),
                client_id: client_id.clone(),
                description: Some(description.clone()),
                version: "0.0.0".to_owned(),
                url: url.clone(),
                proxy_url: proxy_url.clone(),
                authorization_scopes: scopes.clone(),
                redirect_uris: redirect_uris.clone(),
                actions: vec![],
                subscriptions: Some(crate::config::SubscriptionsConfig { webhook: vec![] }),
                dependencies: vec![],
                extensions: None,
                settings: vec![],
                native_extension: None,
            };
            let cwd = match std::env::current_dir() {
                Ok(dir) => dir,
                Err(e) => {
                    tracing::debug!(
                        error = %e,
                        "current_dir failed; filesWritten paths will be relative"
                    );
                    std::path::PathBuf::new()
                }
            };

            let mut files_written = serde_json::Map::new();
            if let Err(e) = crate::config::write_config(&config_path, &config) {
                tracing::warn!(error = %e, path = %config_path.display(), "failed to write config; continuing");
            } else {
                files_written.insert(
                    "config".to_owned(),
                    json!(cwd.join(&config_path).display().to_string()),
                );
            }

            let env_file_path = crate::config::env_path(Some(&env));
            if let Err(e) = crate::config::write_env_file(
                Some(&env),
                &secret,
                &public_key,
                &client_id,
                &client_secret,
            ) {
                tracing::warn!(error = %e, path = %env_file_path.display(), "failed to write env file; continuing");
            } else {
                files_written.insert(
                    "env".to_owned(),
                    json!(cwd.join(&env_file_path).display().to_string()),
                );
            }

            let app_id = app.id.clone();
            let result = json!({
                "id": app_id,
                "name": name,
                "status": app.status,
                "distributionType": app.distribution_type,
                "clientId": client_id,
                "orgId": onboarding.org_id,
                "url": url,
                "proxyUrl": proxy_url,
                "authorizationScopes": scopes,
                "oauthGrantTypes": ["authorization_code", "client_credentials"],
                "filesWritten": files_written,
                "redirectUris": app.redirect_uris,
            });
            Ok(CommandResult::new(result).with_next_actions(vec![
                next_action(
                    "platform app add action --name <name> --url <url>",
                    "Add first action",
                ),
                next_action(
                    "platform app add subscription --name <name> --events <events> --url <url>",
                    "Add webhook subscription",
                ),
                next_action(
                    "platform app validate <name>",
                    "Validate the remote application state",
                )
                .with_param("name", required_value(&name)),
                next_action(
                    "platform app release --application-id <application-id> --version <version>",
                    "Create the first release",
                )
                .with_param("application-id", required_value(&app_id))
                .with_param("version", NextActionParam::required()),
            ]))
        },
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        CreateFields, DistributionTypeArg, create_input, init_view_columns,
        validate_resolved_redirect_uris,
    };

    fn init_clap_command() -> clap::Command {
        super::command().spec.clap_command()
    }

    fn fields() -> CreateFields {
        CreateFields {
            name: "my-app".to_owned(),
            label: "My App".to_owned(),
            description: "desc".to_owned(),
            url: "https://app.example.com".to_owned(),
            proxy_url: "https://api.example.com".to_owned(),
            organization_id: "org-1".to_owned(),
            scopes: vec!["commerce.orders:read".to_owned()],
            redirect_uris: None,
        }
    }

    #[test]
    fn init_accepts_public_and_private_distribution_types() {
        for value in ["public", "private", "PUBLIC"] {
            init_clap_command()
                .try_get_matches_from(["init", "--name", "my-app", "--distribution-type", value])
                .expect("public and private must be accepted");
        }
    }

    #[test]
    fn init_rejects_custom_and_unknown_distribution_types() {
        for value in ["custom", "unlisted"] {
            let err = init_clap_command()
                .try_get_matches_from(["init", "--name", "my-app", "--distribution-type", value])
                .expect_err("value must be rejected at parse time");
            assert_eq!(err.kind(), clap::error::ErrorKind::InvalidValue, "{err}");
        }
    }

    #[test]
    fn distribution_type_conflicts_with_from_existing() {
        let err = init_clap_command()
            .try_get_matches_from([
                "init",
                "--from-existing",
                "my-app",
                "--distribution-type",
                "public",
            ])
            .expect_err("--from-existing creates nothing, so the flag has no effect");
        assert_eq!(
            err.kind(),
            clap::error::ErrorKind::ArgumentConflict,
            "{err}"
        );
    }

    #[test]
    fn create_input_omits_distribution_type_unless_given() {
        let wire = serde_json::to_value(create_input(fields(), None)).expect("serialize");
        assert!(
            wire.get("distributionType").is_none(),
            "registry default must apply: {wire}"
        );
        assert_eq!(wire["name"], "my-app");
        assert_eq!(wire["organizationId"], "org-1");

        let wire = serde_json::to_value(create_input(fields(), Some(DistributionTypeArg::Private)))
            .expect("serialize");
        assert_eq!(wire["distributionType"], "PRIVATE");
    }

    #[test]
    fn resolved_url_override_is_validated_before_create() {
        let redirects = vec!["https://new.example.com/api/godaddy/callback".to_owned()];
        let error =
            validate_resolved_redirect_uris(Some(&redirects), "https://new.example.com/app")
                .expect_err("resolved URL must be used for redirect validation");
        assert!(
            error
                .to_string()
                .contains("duplicates an automatically registered redirect URI"),
            "{error}"
        );
    }

    /// Proves `init_view_columns()` renders a `filesWritten` shaped like what
    /// the `init` handler actually builds (`config`/`env` paths, confirmed by
    /// inspection) as a nested property bag — a column/field name mismatch
    /// would silently drop the write summary from human output and print a
    /// raw JSON blob instead. Renders hand-built fixture data through the
    /// view rather than calling the handler, which would need a live
    /// app-registry API call.
    #[test]
    fn init_result_renders_files_written_as_a_nested_property_bag() {
        let result = json!({
            "id": "app-1",
            "name": "demo",
            "status": "ACTIVE",
            "filesWritten": {
                "config": "/home/user/project/godaddy.toml",
                "env": "/home/user/project/.env",
            },
        });
        let rendered = cli_engine::preview_human_view(result, &init_view_columns());
        assert!(rendered.contains("Files Written:"), "{rendered}");
        assert!(rendered.contains("godaddy.toml"), "{rendered}");
        assert!(rendered.contains(".env"), "{rendered}");
    }
}

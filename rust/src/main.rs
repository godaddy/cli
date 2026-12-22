mod api;
mod auth;
mod commerce;
mod config;
mod db;
mod dns;
mod domain;
mod domain_connect;
mod email;
mod env;
mod environments;
mod error;
mod hosting;
mod http;
mod idn;
mod malware;
mod next_action;
mod output_schema;
mod pat;
mod payment_methods;
mod platform;
mod prefs;
mod scopes;
mod shopping;
#[cfg(feature = "dev-portal-spec")]
mod spec_cmd;
mod summary;
mod truncation;
mod update;

use std::{io::Write as _, process::ExitCode, sync::Arc};

use cli_engine::{BuildInfo, Cli, CliConfig, Module};

use crate::next_action::next_action;

/// The full set of `gddy` command modules, shared between `main`'s
/// [`CliConfig`] wiring and anything that needs to walk the real command
/// tree standalone (e.g. `auth scope`'s live scope→command correlation via
/// [`cli_engine::build_module_group`]), so both draw from exactly one list.
pub(crate) fn all_modules() -> Vec<Module> {
    vec![
        api::module(),
        commerce::module(),
        db::module(),
        dns::module(),
        domain::module(),
        domain_connect::module(),
        email::module(),
        env::module(),
        hosting::module(),
        malware::module(),
        pat::module(),
        payment_methods::module(),
        platform::module(),
        shopping::module(),
        update::module(),
    ]
}

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();

    let cli = Cli::new(build_config());

    execute_without_stdout_lock(&cli).await
}

/// The CLI's full configuration, shared by `main` and the tests that exercise
/// production wiring such as the `pre_run` hook.
fn build_config() -> CliConfig {
    let auth_provider = Arc::new(auth::GoDaddyAuthProvider::new());

    let config =
        CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
            .with_long(
                "gddy is the command-line interface to the GoDaddy developer platform.\n\
                 \n\
                 What you can do:\n  \
                 • domain: list your domains, check availability, get suggestions, and register new ones\n  \
                 • dns: view and edit a domain's DNS records\n  \
                 • api: explore and call GoDaddy REST API endpoints directly\n  \
                 • payment-method: manage the payment methods used for purchases\n\
                 \n\
                 Most commands need authentication; run `gddy auth login` first, or use a PAT, stored with `gddy pat add` or set in `GDDY_PAT`, for non-interactive workflows (or just run a\n\
                 command and follow the prompt). Use `--env` to target an environment and\n\
                 `gddy tree` to see every command. New here? Try `gddy domain available <name>`.",
            )
            .with_build(
                BuildInfo::new(env!("CARGO_PKG_VERSION"))
                    .with_commit(env!("GDDY_BUILD_COMMIT"))
                    .with_date(env!("GDDY_BUILD_DATE")),
            )
            .with_client_attribution(cli_engine::transport::AttributionConfig::new())
            .with_config_schema::<prefs::Prefs>()
            .with_default_auth_provider("godaddy")
            .with_auth_provider(auth_provider)
            .with_auth_extra_commands([scopes::auth_scopes_command()])
            // gddy registers a single provider, so `provider` is not useful to
            // display by default, and the granted scope list is long enough to
            // truncate in `auth status` human output. Both stay available via
            // `--fields provider,scopes`; `auth login` still shows the scopes
            // it just granted.
            .with_auth_status_default_fields("identity,expires_at,env,expired,refreshable")
            .with_auth_login_default_fields("identity,expires_at,env,refreshable,scopes")
            .with_min_stage(cli_engine::Stage::Ga)
            .with_environments(Arc::clone(environments::instance()))
            .with_root_next_actions(Arc::new(|| {
                vec![
                    next_action("auth status", "Check authentication status"),
                    next_action("env get", "Get the current active environment"),
                    next_action("tree", "Display the full command tree"),
                ]
            }))
            .with_pre_run(Arc::new(|mw, path, args| {
                if path == "auth:login" {
                    scopes::validate_login_args(args)?;
                }
                hosting::execution::protect_argument_metadata(mw, path, args);
                update::maybe_spawn_background_refresh();
                Ok(())
            }))
            .with_on_shutdown(Arc::new(|| {
                if !hosting::execution::output::acceptance_write_pending() {
                    update::maybe_print_update_notice();
                }
            }))
            .with_modules(all_modules());

    #[cfg(feature = "dev-portal-spec")]
    let config = config.with_command(spec_cmd::spec_command());

    config
}

/// Execute without holding stdout's global lock for the entire command.
///
/// Streaming commands write their progress directly through Tokio's stdout.
/// `Cli::execute` keeps a `StdoutLock` alive until the command has returned,
/// which prevents that writer from acquiring stdout and leaves the command
/// waiting for its own stream to drain. The output adapter acquires stdio
/// locks only while writing, so streaming progress can drain independently.
async fn execute_without_stdout_lock(cli: &Cli) -> ExitCode {
    match hosting::execution::output::execute(cli).await {
        Ok(code) => code,
        Err(err) => {
            drop(writeln!(std::io::stderr(), "{err}"));
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use cli_engine::{Cli, CliConfig, Stage, environments::EnvTable};

    use crate::environments::test_support::{ENV_LOCK, EnvGuard};

    /// Runs `gddy auth login <args>` with the production configuration against
    /// an isolated config directory holding a stored PAT for `ote`, and returns
    /// the rendered output and what the PAT file holds afterwards.
    ///
    /// Unix only: `dirs::config_dir()` honors `XDG_CONFIG_HOME` on Linux and
    /// resolves under `$HOME` on macOS, but on Windows it asks the system for the
    /// roaming application-data folder, which no environment variable redirects.
    /// The helper asserts the isolation worked, so it can't run there.
    ///
    /// Only invalid input is run through here: a valid login would open a
    /// browser, and the point is that these runs stop before anything starts.
    #[cfg(unix)]
    async fn login_with_seeded_pat(args: &[&str]) -> (i32, String, String) {
        let _lock = ENV_LOCK.lock().await;
        let dir = tempfile::tempdir().expect("tempdir");
        let _xdg = EnvGuard::set("XDG_CONFIG_HOME", &dir.path().display().to_string());
        let _home = EnvGuard::set("HOME", &dir.path().display().to_string());
        // The path production reads, not a guessed one: `dirs::config_dir()`
        // honors `XDG_CONFIG_HOME` on Linux but resolves under `$HOME` on macOS
        // and Windows, so a hard-coded path would seed a file the login never
        // looks at and the test would pass even without the hook.
        let pat_file = crate::pat::registry_path().expect("a config directory resolves");
        assert!(
            pat_file.starts_with(dir.path()),
            "the PAT registry must resolve inside the isolated directory: {pat_file:?}"
        );
        std::fs::create_dir_all(pat_file.parent().expect("parent")).expect("mkdir");
        std::fs::write(
            &pat_file,
            "[tokens.ote]\ntoken = \"gd_pat_abc123_1234abcd\"\nname = \"CI\"\n",
        )
        .expect("seed PAT");
        let seeded = std::fs::read_to_string(&pat_file).expect("read seed");

        let cli = Cli::new(super::build_config());
        let mut argv = vec!["gddy", "auth", "login", "--env", "ote", "--output", "json"];
        argv.extend_from_slice(args);
        let output = cli.run(argv).await;

        let after = std::fs::read_to_string(&pat_file).unwrap_or_default();
        assert_eq!(after, seeded, "the stored PAT must be untouched: {args:?}");
        (output.exit_code, output.rendered, after)
    }

    /// A typo in either scope flag is reported while the stored credentials are
    /// still intact. The login clears them (a stored PAT included) before it asks
    /// for scopes, so this runs through the production `pre_run` hook rather than
    /// calling the validator directly, and would fail if the hook stopped
    /// protecting them.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_scope_typo_is_refused_before_login_clears_a_stored_pat() {
        for flag in ["--scope", "--only-scopes"] {
            let (code, rendered, _) = login_with_seeded_pat(&[flag, "shoping.*"]).await;
            assert_ne!(code, 0, "{flag}: {rendered}");
            assert!(rendered.contains("VALIDATION_ERROR"), "{flag}: {rendered}");
            assert!(rendered.contains("shoping.*"), "{flag}: {rendered}");
            assert!(rendered.contains("gddy auth scope"), "{flag}: {rendered}");
        }
    }

    /// A typo hidden among valid entries is still caught, and the valid ones are
    /// not blamed.
    #[cfg(unix)]
    #[tokio::test]
    async fn only_the_bad_entries_are_reported() {
        let (_, rendered, _) = login_with_seeded_pat(&["--only-scopes", "read,nope"]).await;
        assert!(rendered.contains("nope"), "{rendered}");
        assert!(
            !rendered.contains("unsupported OAuth scope(s) requested: read"),
            "{rendered}"
        );
    }

    #[tokio::test]
    async fn hosting_email_and_shopping_are_visible_at_the_default_min_stage() {
        let cli = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_min_stage(Stage::Ga)
                .with_modules(super::all_modules()),
        );
        let output = cli.run(["gddy", "hosting", "--help"]).await;
        assert_eq!(
            output.exit_code, 0,
            "hosting should be visible at the Ga default: {}",
            output.rendered
        );

        let output = cli.run(["gddy", "email", "--help"]).await;
        assert_eq!(
            output.exit_code, 0,
            "email should be visible at the Ga default: {}",
            output.rendered
        );

        let output = cli.run(["gddy", "shopping", "--help"]).await;
        assert_eq!(
            output.exit_code, 0,
            "shopping should be visible at the Ga default: {}",
            output.rendered
        );
    }

    /// The `hosting vps` commands and their guide are visible at the Ga
    /// default with no override.
    #[tokio::test]
    async fn vps_is_visible_at_the_default_min_stage() {
        let cli = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_min_stage(Stage::Ga)
                .with_modules(super::all_modules()),
        );
        for command in ["list", "get", "start", "stop", "restart"] {
            let output = cli.run(["gddy", "hosting", "vps", command, "--help"]).await;
            assert_eq!(
                output.exit_code, 0,
                "hosting vps {command} should be visible at the Ga default: {}",
                output.rendered
            );
        }
        let output = cli.run(["gddy", "guide", "--output", "json"]).await;
        assert!(
            output.rendered.contains("hosting-vps"),
            "the VPS guide should be listed at the Ga default: {}",
            output.rendered
        );
    }

    /// `hosting account get` is visible at the Ga default with no override.
    #[tokio::test]
    async fn hosting_account_is_visible_at_the_default_min_stage() {
        let cli = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_min_stage(Stage::Ga)
                .with_modules(super::all_modules()),
        );
        let output = cli
            .run(["gddy", "hosting", "account", "get", "--help"])
            .await;
        assert_eq!(
            output.exit_code, 0,
            "hosting account get should be visible at the Ga default: {}",
            output.rendered
        );
    }

    /// Managed WordPress (app type, publish/unpublish, guide) is visible at
    /// the Ga default with no override.
    #[tokio::test]
    async fn managed_wordpress_is_visible_at_the_default_min_stage() {
        let cli = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_min_stage(Stage::Ga)
                .with_modules(super::all_modules()),
        );
        let output = cli
            .run(["gddy", "hosting", "app", "create", "--help"])
            .await;
        assert!(
            output.rendered.contains("possible values: NODEJS, MHWP"),
            "MHWP should be an app type at the Ga default: {}",
            output.rendered
        );

        for command in ["publish", "unpublish"] {
            let output = cli.run(["gddy", "hosting", "app", command, "--help"]).await;
            assert!(
                output.exit_code == 0 && output.rendered.contains("placeholder page"),
                "hosting app {command} should be visible at the Ga default: {}",
                output.rendered
            );
        }
        let output = cli.run(["gddy", "hosting", "app", "--help"]).await;
        for summary in ["Take an app live", "Take a WordPress site offline"] {
            assert!(
                output.rendered.contains(summary),
                "hosting app --help should list {summary:?}: {}",
                output.rendered
            );
        }

        let output = cli.run(["gddy", "guide", "--output", "json"]).await;
        assert!(
            output.rendered.contains("hosting-wordpress"),
            "the WordPress guide should be listed at the Ga default: {}",
            output.rendered
        );
    }

    #[tokio::test]
    async fn platform_namespace_is_visible_at_the_default_min_stage() {
        let cli = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_min_stage(Stage::Ga)
                .with_modules(super::all_modules()),
        );
        let output = cli.run(["gddy", "platform", "--help"]).await;
        assert_eq!(
            output.exit_code, 0,
            "platform should be visible at the Ga default: {}",
            output.rendered
        );
    }

    #[tokio::test]
    async fn an_environment_min_stage_override_reveals_experimental_modules() {
        let environments = Arc::new(
            cli_engine::environments::Environments::new("dev")
                .with_environment("dev", EnvTable::new().with("min_stage", "experimental")),
        );
        let cli = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_min_stage(Stage::Ga)
                .with_environments(environments)
                .with_startup_args(Vec::<&str>::new())
                .with_modules(super::all_modules()),
        );
        let output = cli.run(["gddy", "db", "--help"]).await;
        assert_eq!(
            output.exit_code, 0,
            "db should be revealed under an Experimental-min_stage environment: {}",
            output.rendered
        );
    }

    #[tokio::test]
    async fn platform_guides_are_discoverable() {
        let cli = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_min_stage(Stage::Ga)
                .with_modules(super::all_modules()),
        );

        let list = cli.run(["gddy", "guide"]).await;
        assert_eq!(list.exit_code, 0, "{}", list.rendered);
        for topic in ["platform-overview", "platform-settings"] {
            assert!(
                list.rendered.contains(topic),
                "guide list should include {topic:?}: {}",
                list.rendered
            );
        }

        let settings = cli.run(["gddy", "guide", "platform-settings"]).await;
        assert_eq!(settings.exit_code, 0, "{}", settings.rendered);
        assert!(
            settings.rendered.contains("settings-form-v1"),
            "{}",
            settings.rendered
        );
    }

    #[tokio::test]
    async fn platform_namespace_exposes_the_gpa_command_tree() {
        let cli = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_min_stage(Stage::Ga)
                .with_modules(super::all_modules()),
        );

        let tree = cli.run(["gddy", "tree", "--output", "json"]).await;
        assert_eq!(tree.exit_code, 0, "{}", tree.rendered);
        for path in [
            "platform",
            "platform app",
            "platform action",
            "platform webhook",
        ] {
            assert!(
                tree.rendered.contains(path),
                "tree should publish {path:?}: {}",
                tree.rendered
            );
        }

        for (command, child) in [
            (["gddy", "platform", "app", "--help"].as_slice(), "init"),
            (
                ["gddy", "platform", "actions", "--help"].as_slice(),
                "describe",
            ),
            (
                ["gddy", "platform", "webhook", "--help"].as_slice(),
                "event",
            ),
            (
                ["gddy", "platform", "application", "--help"].as_slice(),
                "init",
            ),
        ] {
            let output = cli.run(command).await;
            assert_eq!(output.exit_code, 0, "{}", output.rendered);
            assert!(
                output.rendered.contains(child),
                "help should list {child:?}: {}",
                output.rendered
            );
        }

        for legacy_root in ["application", "actions", "webhook"] {
            let output = cli.run(["gddy", legacy_root, "--help"]).await;
            assert_ne!(
                output.exit_code, 0,
                "legacy root {legacy_root:?} should not be registered: {}",
                output.rendered
            );
        }
    }

    /// Smoke test for the bare-invocation discovery envelope (DEVEX-721):
    /// running `gddy` with no subcommand must exit 0 and print a JSON
    /// envelope carrying at least a version and some root-level next actions.
    #[tokio::test]
    async fn root_invocation_returns_a_json_discovery_envelope_with_next_actions() {
        let cli = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_min_stage(Stage::Ga)
                .with_root_next_actions(Arc::new(|| {
                    vec![crate::next_action::next_action(
                        "env get",
                        "Get the current active environment",
                    )]
                }))
                .with_modules(super::all_modules()),
        );

        let output = cli.run(["gddy"]).await;
        assert_eq!(output.exit_code, 0, "{}", output.rendered);

        let parse_err_msg = format!("root output should be JSON: {}", output.rendered);
        let payload: serde_json::Value =
            serde_json::from_str(&output.rendered).expect(&parse_err_msg);
        assert!(
            payload["data"]["version"].is_string(),
            "root envelope should carry a version: {payload}"
        );
        assert!(
            payload["next_actions"]
                .as_array()
                .is_some_and(|actions| !actions.is_empty()),
            "root envelope should surface next actions: {payload}"
        );
    }

    /// Registry-completeness smoke test (DEVEX-721): every top-level command
    /// or group published by `tree` must carry a non-empty name/path/description,
    /// so a bad `CommandSpec` (empty description, blank path) is caught in CI
    /// rather than surfacing as a broken `gddy tree`/`--help` at runtime.
    #[tokio::test]
    async fn command_tree_publishes_every_top_level_node_with_name_path_and_description() {
        let cli = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_min_stage(Stage::Ga)
                .with_modules(super::all_modules()),
        );

        let output = cli.run(["gddy", "tree", "--output", "json"]).await;
        assert_eq!(output.exit_code, 0, "{}", output.rendered);

        let parse_err_msg = format!("tree output should be JSON: {}", output.rendered);
        let payload: serde_json::Value =
            serde_json::from_str(&output.rendered).expect(&parse_err_msg);
        let children_err_msg = format!("tree should publish children: {payload}");
        let children = payload["data"]["children"]
            .as_array()
            .expect(&children_err_msg);
        assert!(!children.is_empty(), "tree should publish top-level nodes");

        let names: Vec<&str> = children
            .iter()
            .filter_map(|node| node["name"].as_str())
            .collect();
        for expected in [
            "api",
            "domain",
            "dns",
            "env",
            "pat",
            "payment-method",
            "tree",
        ] {
            assert!(
                names.contains(&expected),
                "tree should publish {expected:?} among top-level nodes: {names:?}"
            );
        }

        for node in children {
            for field in ["name", "path", "description"] {
                assert!(
                    node[field].as_str().is_some_and(|s| !s.is_empty()),
                    "every top-level node should have a non-empty {field:?}: {node}"
                );
            }
        }
    }

    /// The `db` group is `Stage::Experimental`: hidden at the GA default, and
    /// once revealed it publishes `db tunnel` with its full flag set. Guards the
    /// `main.rs` wiring and that `TunnelArgs` parses into the command spec.
    #[tokio::test]
    async fn db_tunnel_is_gated_and_exposes_its_flags_when_revealed() {
        let hidden = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_min_stage(Stage::Ga)
                .with_modules(super::all_modules()),
        );
        let output = hidden.run(["gddy", "db", "--help"]).await;
        assert_ne!(
            output.exit_code, 0,
            "db should stay hidden at the Ga default: {}",
            output.rendered
        );

        let revealed = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_min_stage(Stage::Experimental)
                .with_modules(super::all_modules()),
        );
        let output = revealed.run(["gddy", "db", "tunnel", "--help"]).await;
        assert_eq!(output.exit_code, 0, "{}", output.rendered);
        for flag in [
            "--app-id",
            "--port",
            "--listen-host",
            "--allow-non-loopback",
        ] {
            assert!(
                output.rendered.contains(flag),
                "db tunnel help should list {flag:?}: {}",
                output.rendered
            );
        }
        for gone in ["--agent-url", "--jwt"] {
            assert!(
                !output.rendered.contains(gone),
                "db tunnel help should no longer list the local/testing flag {gone:?}: {}",
                output.rendered
            );
        }
    }

    #[tokio::test]
    async fn native_extension_is_hidden_at_ga_and_visible_at_experimental() {
        let hidden = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_min_stage(Stage::Ga)
                .with_module(super::platform::module()),
        );
        let output = hidden
            .run([
                "gddy",
                "platform",
                "app",
                "add",
                "native-extension",
                "--help",
            ])
            .await;
        assert_ne!(
            output.exit_code, 0,
            "native-extension should stay hidden at the Ga default: {}",
            output.rendered
        );

        let add_help = hidden
            .run(["gddy", "platform", "app", "add", "--help"])
            .await;
        assert_eq!(add_help.exit_code, 0, "{}", add_help.rendered);
        assert!(
            !add_help.rendered.contains("native-extension"),
            "add help should not list native-extension at Ga: {}",
            add_help.rendered
        );

        let release_help = hidden
            .run(["gddy", "platform", "app", "release", "--help"])
            .await;
        assert_eq!(release_help.exit_code, 0, "{}", release_help.rendered);

        let revealed = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_min_stage(Stage::Experimental)
                .with_module(super::platform::module()),
        );
        let output = revealed
            .run([
                "gddy",
                "platform",
                "app",
                "add",
                "native-extension",
                "--help",
            ])
            .await;
        assert_eq!(output.exit_code, 0, "{}", output.rendered);
        assert!(
            output.rendered.contains("--support-contact"),
            "missing --support-contact: {}",
            output.rendered
        );
        assert!(
            output.rendered.contains("--android-package-name"),
            "missing --android-package-name: {}",
            output.rendered
        );
    }

    #[tokio::test]
    async fn platform_app_add_help_omits_native_extension_copy_at_ga() {
        let cli = Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_min_stage(Stage::Ga)
                .with_module(super::platform::module()),
        );
        let output = cli.run(["gddy", "platform", "app", "add", "--help"]).await;
        assert_eq!(output.exit_code, 0, "{}", output.rendered);
        assert!(
            !output.rendered.contains("native extension"),
            "add help still names a native extension: {}",
            output.rendered
        );
        assert!(
            !output.rendered.contains("DevX Core"),
            "add help still names DevX Core: {}",
            output.rendered
        );
    }

    // `--env` actually re-routing command execution to the targeted
    // environment (DEVEX-721's `cli-smoke` env-override parity item) is
    // already covered end-to-end per-command — see
    // `api_explorer::operation::tests::operation_get_full_path_is_hostless_in_a_non_prod_env`
    // — since `env get`/`env info` intentionally read the *persisted*
    // `.gdenv` environment rather than the per-invocation `--env` override
    // (see the doc comment on `env set` above), so a generic root-level test
    // here would exercise the wrong command.
}

//! `gddy auth scope` — list every OAuth scope the CLI can request, and which
//! commands need it.
//!
//! Lets an agent (or a curious user) see what the login grant covers and which
//! commands will prompt for more. Nearly every scope is a login default; the
//! non-default ones are the sensitive actions (spending money, taking a site
//! offline, deleting a resource, raw data access), which deliberately prompt
//! the first time the command that needs them runs. An agent that cannot
//! handle a browser prompt mid-run should plan for those specific commands
//! rather than pre-grant the whole set.

use std::collections::BTreeMap;

use cli_engine::{CliCoreError, CommandResult, CommandSpec, RuntimeCommandSpec, Tier};
use serde_json::json;

use crate::output_schema::output_schema;
use crate::scopes::{SCOPE_REGISTRY, command_path_aliases, command_scopes};

output_schema!(ScopeEntry {
    "scope": "string";
    "description": "string";
    "default": "bool";
    "commands": "[]string";
});

/// A [`SCOPE_REGISTRY`] row joined with the commands that declare it live via
/// `.with_scopes`, from [`command_scopes`].
struct ScopeEntryData {
    scope: &'static str,
    description: &'static str,
    default: bool,
    commands: Vec<String>,
}

impl ScopeEntryData {
    fn to_json(&self) -> serde_json::Value {
        json!({
            "scope": self.scope,
            "description": self.description,
            "default": self.default,
            "commands": self.commands,
        })
    }
}

/// Joins [`SCOPE_REGISTRY`] with the live scope→command correlation (from
/// [`command_scopes`], passed in by the caller so a single invocation walks
/// the command tree only once), sorted by [`SCOPE_REGISTRY`]'s declaration
/// order for stable output.
fn build_entries(command_scopes: &[(String, Vec<String>)]) -> Vec<ScopeEntryData> {
    let mut commands_by_scope: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (path, scopes) in command_scopes {
        for scope in scopes {
            commands_by_scope
                .entry(scope.clone())
                .or_default()
                .push(path.clone());
        }
    }
    SCOPE_REGISTRY
        .iter()
        .map(|info| ScopeEntryData {
            scope: info.scope,
            description: info.description,
            default: info.default,
            commands: commands_by_scope
                .get(info.scope)
                .cloned()
                .unwrap_or_default(),
        })
        .collect()
}

#[derive(Debug, Clone, clap::Args)]
#[group(multiple = false)]
struct ScopesArgs {
    /// Only show scopes required by this command (like "domain purchase").
    #[arg(long, value_name = "PATH")]
    command: Option<String>,

    /// Only show scopes requested at login by default.
    #[arg(long = "defaults-only")]
    defaults_only: bool,

    /// Only show the sensitive scopes that prompt the first time a command needs them.
    #[arg(long = "non-default")]
    non_default: bool,
}

/// Guidance for agents choosing scopes: stay on the defaults, and warn before a
/// user-requested broad grant. The same text is in the
/// authentication guide (`src/pat/guides/auth.md`); a test keeps the two equal.
pub(crate) const AGENT_SCOPE_CONSENT_INSTRUCTIONS: &str = "AI assistants: plain `gddy auth login` grants the default scopes, which \
    cover nearly every command, and a command that needs a sensitive scope asks \
    for it when it runs. Prefer that. Don't add `--only-scopes`, `all` or a \
    broad shortcut on your own initiative: a login narrowed with `--only-scopes` \
    asks the user for consent again each time a command needs something more, \
    so use it only when the user asks for a restricted session. If the user asks \
    for `all`, or for a shortcut that includes sensitive scopes (for example \
    `shopping.*`, `domains.*`, `hosting.*` or an action such as `execute`), tell \
    them it can spend money, change nameservers, delete an app or open database \
    access, and confirm before you run it. When you already know the whole task \
    needs a particular sensitive scope, you can request just that scope with \
    `--scope` so the user sees one consent screen instead of two: find it with \
    `gddy auth scope --command \"<command>\"` and tell the user why first.";

/// Long help for `gddy auth scope`, including the shortcuts that
/// `gddy auth login` accepts. The consent note for agents is added only when
/// `show_agent_note` is set: a person at a terminal doesn't need to be told to
/// confirm with themselves, and the note is long.
fn long_help(show_agent_note: bool) -> String {
    let help = "List every OAuth scope the CLI can request, its description, whether \
        it's requested at login by default, and which commands need it.\n\
        \n\
        Almost everything is granted at login by default. The non-default scopes \
        are the sensitive ones (purchases, nameserver changes, deleting an app, \
        database access); the first command that needs one opens a consent \
        screen for it on purpose. Run `gddy auth scope --non-default` to see \
        which commands those are.\n\
        \n\
        To customize the grants for your login, pass scope names or shortcuts \
        to `gddy auth login --scope` (adds to the defaults) or `--only-scopes` \
        (replaces them). The shortcuts include `default`, `all`, action names \
        (`read` matches scopes ending in `:read`), and patterns (`shopping.*` \
        matches scopes starting with `shopping.`). Put quotes around patterns so \
        your shell doesn't try to expand them. For example, `gddy auth login --only-scopes read` \
        grants every read-only scope.";
    if show_agent_note {
        format!("{help}\n\n{AGENT_SCOPE_CONSENT_INSTRUCTIONS}")
    } else {
        help.to_owned()
    }
}

pub(crate) fn auth_scopes_command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<ScopesArgs, _, _, _>(
        CommandSpec::from_args::<ScopesArgs>("scope", "List requestable OAuth scopes")
            .with_alias("scopes")
            .with_long(long_help(!cli_engine::detect_interactive()))
            .with_system("auth")
            .with_tier(Tier::Read)
            .with_output_schema::<ScopeEntry>()
            .with_default_fields("scope,description,commands,default")
            .no_auth(true),
        |_ctx, args: ScopesArgs| async move {
            let scopes_by_command = command_scopes();
            let entries = build_entries(&scopes_by_command);
            let filtered = if let Some(path) = args.command.filter(|s| !s.is_empty()) {
                let canonical_path = command_path_aliases().get(&path).cloned().unwrap_or(path);
                if !scopes_by_command.iter().any(|(p, _)| p == &canonical_path) {
                    return Err(CliCoreError::message(format!(
                        "unknown command {canonical_path:?}; run `gddy tree` to see available commands"
                    )));
                }
                entries
                    .into_iter()
                    .filter(|e| e.commands.iter().any(|c| c == &canonical_path))
                    .collect::<Vec<_>>()
            } else if args.defaults_only {
                entries.into_iter().filter(|e| e.default).collect()
            } else if args.non_default {
                entries.into_iter().filter(|e| !e.default).collect()
            } else {
                entries
            };
            let rendered: Vec<_> = filtered.iter().map(ScopeEntryData::to_json).collect();
            Ok(CommandResult::new(json!(rendered)))
        },
    )
}

#[cfg(test)]
mod tests {
    use cli_engine::{Cli, CliConfig};

    use super::{AGENT_SCOPE_CONSENT_INSTRUCTIONS, auth_scopes_command, long_help};

    fn cli() -> Cli {
        Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                // `auth` is only mounted when a default provider is configured
                // (cli-engine's `ensure_auth_command`); no provider needs to
                // actually be registered since `scopes` is `no_auth(true)`.
                .with_default_auth_provider("godaddy")
                .with_modules(crate::all_modules())
                .with_auth_extra_commands([auth_scopes_command()]),
        )
    }

    /// The consent note for agents is written twice, in the help and in the
    /// guide, and must stay identical so an agent gets the same instruction
    /// whichever one it reads.
    #[test]
    fn agent_consent_note_matches_the_authentication_guide() {
        let guide = include_str!("../pat/guides/auth.md");
        assert!(
            guide.contains(AGENT_SCOPE_CONSENT_INSTRUCTIONS),
            "the guide's AI assistants note drifted from AGENT_SCOPE_CONSENT_INSTRUCTIONS"
        );
    }

    #[test]
    fn long_help_explains_the_shortcuts() {
        for show_agent_note in [false, true] {
            let long = long_help(show_agent_note);
            for expected in [
                "--only-scopes",
                "--scope",
                "`default`",
                "`all`",
                "`read`",
                "`shopping.*`",
            ] {
                assert!(long.contains(expected), "missing {expected:?} in:\n{long}");
            }
            assert!(!long.contains('{'), "unfilled placeholder in:\n{long}");
        }
    }

    /// A person at a terminal doesn't need the agent note, so it is added only
    /// for non-interactive runs.
    #[test]
    fn long_help_carries_the_consent_note_only_when_asked() {
        assert!(long_help(true).contains(AGENT_SCOPE_CONSENT_INSTRUCTIONS));
        assert!(!long_help(false).contains("AI assistants:"));
    }

    /// `auth scope` is pure static/derived data: it must run with no auth
    /// provider registered at all, just like `auth status`.
    #[tokio::test]
    async fn auth_scopes_runs_without_auth() {
        let output = cli()
            .run(["gddy", "auth", "scope", "--output", "json"])
            .await;
        assert_eq!(output.exit_code, 0, "rendered output: {}", output.rendered);
    }

    /// The old plural name must keep working as a hidden alias.
    #[tokio::test]
    async fn auth_scopes_plural_alias_still_resolves() {
        let output = cli()
            .run(["gddy", "auth", "scopes", "--output", "json"])
            .await;
        assert_eq!(output.exit_code, 0, "rendered output: {}", output.rendered);
    }

    /// Every scope in the CLI's registry is listed, and `domain purchase`'s
    /// entry matches its two live `.with_scopes` declarations
    /// (`domains.domain:read`, `domains.domain:create`) — the exact example
    /// called out in the DEVEX-886/891 plan.
    #[tokio::test]
    async fn auth_scopes_lists_every_scope_with_live_commands() {
        let output = cli()
            .run(["gddy", "auth", "scopes", "--output", "json"])
            .await;
        assert_eq!(output.exit_code, 0, "rendered output: {}", output.rendered);
        let json: serde_json::Value =
            serde_json::from_str(&output.rendered).expect("valid json output");
        let entries = json["data"].as_array().expect("data array");
        assert_eq!(entries.len(), crate::scopes::SCOPE_REGISTRY.len());

        let create = entries
            .iter()
            .find(|e| e["scope"] == "domains.domain:create")
            .expect("domains.domain:create entry present");
        let commands: Vec<&str> = create["commands"]
            .as_array()
            .expect("commands array")
            .iter()
            .map(|c| c.as_str().expect("command is a string"))
            .collect();
        assert!(commands.contains(&"domain purchase"));
    }

    /// `--command` is a reverse lookup: given a command path, return exactly
    /// the scopes it declares.
    #[tokio::test]
    async fn auth_scopes_command_filter_is_a_reverse_lookup() {
        let output = cli()
            .run([
                "gddy",
                "auth",
                "scopes",
                "--command",
                "domain purchase",
                "--output",
                "json",
            ])
            .await;
        assert_eq!(output.exit_code, 0, "rendered output: {}", output.rendered);
        let json: serde_json::Value =
            serde_json::from_str(&output.rendered).expect("valid json output");
        let scopes: std::collections::BTreeSet<&str> = json["data"]
            .as_array()
            .expect("data array")
            .iter()
            .map(|e| e["scope"].as_str().expect("scope is a string"))
            .collect();
        assert_eq!(
            scopes,
            std::collections::BTreeSet::from(["domains.domain:read", "domains.domain:create"])
        );
    }

    /// `--command` must also recognize a path spelled with an old plural
    /// alias (`domain agreements`, not the canonical `domain agreement`) —
    /// the same compatibility guarantee the parser itself gives that alias.
    #[tokio::test]
    async fn auth_scopes_command_filter_normalizes_an_aliased_path() {
        let aliased = cli()
            .run([
                "gddy",
                "auth",
                "scopes",
                "--command",
                "domain agreements",
                "--output",
                "json",
            ])
            .await;
        let canonical = cli()
            .run([
                "gddy",
                "auth",
                "scopes",
                "--command",
                "domain agreement",
                "--output",
                "json",
            ])
            .await;
        assert_eq!(
            aliased.exit_code, 0,
            "rendered output: {}",
            aliased.rendered
        );
        assert_eq!(aliased.rendered, canonical.rendered);
    }

    /// An unknown `--command` path is a user error, not a silently empty list.
    #[tokio::test]
    async fn auth_scopes_command_filter_rejects_unknown_path() {
        let output = cli()
            .run([
                "gddy",
                "auth",
                "scopes",
                "--command",
                "does not exist",
                "--output",
                "json",
            ])
            .await;
        assert_ne!(output.exit_code, 0, "rendered output: {}", output.rendered);
    }

    /// `--defaults-only` and `--non-default` partition the full set.
    #[tokio::test]
    async fn auth_scopes_defaults_only_and_non_default_partition_the_registry() {
        let defaults = cli()
            .run([
                "gddy",
                "auth",
                "scopes",
                "--defaults-only",
                "--output",
                "json",
            ])
            .await;
        let non_default = cli()
            .run([
                "gddy",
                "auth",
                "scopes",
                "--non-default",
                "--output",
                "json",
            ])
            .await;
        assert_eq!(defaults.exit_code, 0, "{}", defaults.rendered);
        assert_eq!(non_default.exit_code, 0, "{}", non_default.rendered);

        let defaults_json: serde_json::Value =
            serde_json::from_str(&defaults.rendered).expect("valid json");
        let non_default_json: serde_json::Value =
            serde_json::from_str(&non_default.rendered).expect("valid json");
        let defaults_count = defaults_json["data"].as_array().expect("array").len();
        let non_default_count = non_default_json["data"].as_array().expect("array").len();
        assert_eq!(
            defaults_count + non_default_count,
            crate::scopes::SCOPE_REGISTRY.len()
        );
        assert!(
            defaults_json["data"]
                .as_array()
                .expect("array")
                .iter()
                .all(|e| e["default"] == true),
        );
        assert!(
            non_default_json["data"]
                .as_array()
                .expect("array")
                .iter()
                .all(|e| e["default"] == false),
        );
    }
}

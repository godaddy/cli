#[cfg(test)]
mod tests;

mod client;
pub(crate) mod errors;
pub(crate) mod output;
mod recovery;
mod workflow;

use crate::output_schema::output_schema;

use std::time::Duration;

use clap::Arg;
use cli_engine::{
    CliCoreError, CommandContext, CommandResult, CommandSpec, RuntimeCommandSpec, Tier,
};
use hosting_client::types::{Execution, ExecutionRunnerType};

use crate::{error::GddyError, hosting::common::is_wordpress_site_id, scopes};

pub(crate) const FLAG: &str = "hosting-execution";
/// Keep execution arguments out of the engine's verbose result and error metadata.
pub(crate) fn protect_argument_metadata(
    middleware: &mut cli_engine::Middleware,
    command: &str,
    args: &serde_json::Map<String, serde_json::Value>,
) {
    let verbose = &middleware.verbose;
    // Filtering a field list can leave just `all`, which the engine expands.
    let keep_field = |field: &str| !matches!(field, "all" | "args" | "effective_args");
    if verbose.split(',').map(str::trim).all(keep_field) {
        return;
    }
    let is_named = matches!(
        command.split(':').collect::<Vec<_>>().as_slice(),
        ["hosting", "plugin" | "theme" | "core" | "cache", _]
    );
    let arg = |name| args.get(name).and_then(serde_json::Value::as_str);
    let is_generic = command == "api:call"
        && arg("endpoint").is_some_and(|endpoint| {
            crate::api::should_redact_call_arguments(endpoint, arg("method").unwrap_or("GET"), args)
        });
    if is_named || is_generic {
        middleware.verbose = if verbose == "all" {
            "system,timestamp,request_id,dry_run,command,duration,env,identity".to_owned()
        } else {
            verbose
                .split(',')
                .map(str::trim)
                .filter(|field| keep_field(field))
                .collect::<Vec<_>>()
                .join(",")
        };
    }
}

const RUNNER: &str = "WP_CLI";
const BODY_LIMIT: usize = 16 * 1024;
const DEFAULT_WAIT: &str = "120";
const MAX_WAIT: u64 = 600;

output_schema!(WordPressRun {
    "appId": "string", optional;
    "site": "string", optional;
    "runner": "string", optional;
    "action": "string", optional;
    "command": "[]string", optional;
    "executionId": "string", optional;
    "status": "string | null", optional;
    "recoveryResolved": "boolean", optional;
    "execution": "object", optional;
    "stdout": "string | null", optional;
    "stderr": "string | null", optional;
});

#[derive(Clone, Copy)]
pub(super) struct Action {
    group: &'static str,
    name: &'static str,
    key: &'static str,
    plugin: bool,
    tier: Tier,
}

impl Action {
    pub(super) const fn new(
        group: &'static str,
        name: &'static str,
        key: &'static str,
        plugin: bool,
        tier: Tier,
    ) -> Self {
        Self {
            group,
            name,
            key,
            plugin,
            tier,
        }
    }

    fn request(self, plugin: Option<&str>) -> Result<(Execution, Vec<u8>), GddyError> {
        let mut words = vec![self.group.to_owned(), self.name.to_owned()];
        if self.plugin {
            let slug = plugin.filter(|slug| valid_slug(slug))
                .ok_or_else(|| GddyError::validation("Enter a valid plugin slug.")
                    .with_fix("Use --plugin with up to 1,024 ASCII letters, digits, hyphens or underscores. Start with a letter or digit."))?;
            words.push(slug.to_owned());
        }
        let body = Execution {
            action: Some(self.key.to_owned()),
            runner: Some(ExecutionRunnerType(RUNNER.to_owned())),
            command: Some(words),
            ..Execution::default()
        };
        let json = serialized_request(&body)?;
        Ok((body, json))
    }
}

fn serialized_request(body: &Execution) -> Result<Vec<u8>, GddyError> {
    // Progenitor passes this same typed value to reqwest's .json(), which uses
    // serde_json::to_vec. Check the bytes after UTF-8 encoding and escaping.
    let bytes = serde_json::to_vec(body)
        .map_err(|_| GddyError::validation("Could not encode the WordPress command."))?;
    if bytes.len() > BODY_LIMIT {
        return Err(
            GddyError::validation("The WordPress request exceeds 16 KiB.")
                .with_fix("Shorten the command input."),
        );
    }
    Ok(bytes)
}

pub(super) fn command(action: Action, description: &'static str) -> RuntimeCommandSpec {
    let help = if action.tier == Tier::Read {
        "Run on the live WordPress site. Use --dry-run to preview or --resume with an existing run ID."
    } else {
        "Run on the live WordPress site. Use --dry-run to preview or --resume with an existing run ID.\n\nAI assistants: Confirm with the user before running an action that changes a live site."
    };
    let mut spec = CommandSpec::new(action.name, description)
        .with_long(help)
        .with_system("hosting")
        .with_tier(action.tier)
        .mutates(true)
        .handles_dry_run(true)
        .auth_optional()
        .with_scopes(&[scopes::HOSTING_EXECUTION_READ])
        .with_output_schema::<WordPressRun>()
        .with_arg(
            Arg::new("app-id")
                .long("app-id")
                .required(true)
                .value_name("APP_ID")
                .help("Site ID from gddy hosting app list --app-type MHWP"),
        )
        .with_arg(
            Arg::new("resume")
                .long("resume")
                .value_name("RUN_ID")
                .help("Continue a run using the ID from an earlier invocation"),
        )
        .with_arg(
            Arg::new("resolve-recovery")
                .long("resolve-recovery")
                .value_name("RUN_ID")
                .help("Confirm an expired submission using the original run ID and command inputs"),
        )
        .with_arg(
            Arg::new("confirm-no-run")
                .long("confirm-no-run")
                .action(clap::ArgAction::SetTrue)
                .help("Resolve an expired submission after support confirms no run was created"),
        )
        .with_arg(
            Arg::new("no-wait")
                .long("no-wait")
                .action(clap::ArgAction::SetTrue)
                .help("Return as soon as the run is accepted"),
        )
        .with_arg(
            Arg::new("wait-timeout")
                .long("wait-timeout")
                .value_name("SECONDS")
                .default_value(DEFAULT_WAIT)
                .help("Time to wait after acceptance, from 1 to 600 seconds (for example, 180)"),
        );
    if action.plugin {
        spec = spec.with_arg(
            Arg::new("plugin")
                .long("plugin")
                .value_name("SLUG")
                .help("Required for a new run or to resolve recovery. Use a slug from gddy hosting plugin list, for example akismet"),
        );
    }
    RuntimeCommandSpec::new_with_context(spec, move |ctx| async move {
        let result = run_named(&ctx, action).await.map_err(|error| match error {
            CliCoreError::ExitCode { .. } => error,
            _ => CliCoreError::with_exit_code(1, error),
        })?;
        output::protect_terminal_stdout(&ctx.middleware.output_format);
        Ok(result)
    })
}

async fn run_named(ctx: &CommandContext, action: Action) -> cli_engine::Result<CommandResult> {
    let get = |name: &str| ctx.args.get(name).and_then(|v| v.as_str());
    let flag = |name: &str| {
        ctx.args
            .get(name)
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    };
    let app = app_id(get("app-id").unwrap_or_default())?;
    let resume = get("resume");
    let resolve = get("resolve-recovery");
    let no_run = flag("confirm-no-run");
    let plugin = get("plugin");
    let no_wait = flag("no-wait");
    let wait = get("wait-timeout")
        .unwrap_or(DEFAULT_WAIT)
        .parse::<u64>()
        .ok()
        .filter(|seconds| (1..=MAX_WAIT).contains(seconds))
        .map(Duration::from_secs)
        .ok_or_else(|| {
            GddyError::validation("Invalid wait time.")
                .with_fix("Use --wait-timeout with a whole number from 1 to 600.")
        })?;
    let invocation = workflow::Invocation {
        ctx,
        action,
        app: &app,
        wait,
    };
    if resolve.is_some() || no_run {
        if resolve.is_some_and(|id| no_run || !valid_id(id))
            || resume.is_some()
            || no_wait
            || ctx.dry_run()
        {
            return Err(GddyError::validation(
                "Use --resolve-recovery with the original run ID or use --confirm-no-run after verification.",
            )
            .with_fix("Use the original command inputs. Leave out --resume, --no-wait and --dry-run.")
            .into());
        }
        let (_, bytes) = action.request(plugin)?;
        return invocation.resolve_recovery(resolve, &bytes).await;
    }
    if let Some(id) = resume {
        if !valid_id(id) || plugin.is_some() || no_wait || ctx.dry_run() {
            return Err(GddyError::validation(
                "Use --resume with a valid run ID and the original command.",
            )
            .with_fix("Pass --app-id and --resume without --plugin, --no-wait or --dry-run.")
            .into());
        }
        return invocation.resume(id).await;
    }
    let (body, bytes) = action.request(plugin)?;
    invocation.run(body, &bytes, no_wait).await
}

fn valid_slug(slug: &str) -> bool {
    slug.len() <= 1024
        && slug
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn app_id(value: &str) -> Result<String, GddyError> {
    if is_wordpress_site_id(value) {
        return Ok(format!("MHWP-{}", &value[5..]));
    }
    Err(
        GddyError::validation("Use a Managed WordPress site ID for this command.")
            .with_fix("Find the site ID with gddy hosting app list --app-type MHWP."),
    )
}

// Match the public route's ID shape and keep resume parameters shell-safe.
fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

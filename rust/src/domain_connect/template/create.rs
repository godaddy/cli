//! `gddy domain-connect template create` — write, check and submit a
//! template in one command.

use std::path::Path;

use cli_engine::prompt::Prompter;
use cli_engine::{
    CommandResult, CommandSpec, InteractivityPolicy, RuntimeCommandSpec, TableColumn, Tier,
};
use serde_json::{Value, json};

use super::common::{
    SYSTEM, Template as TemplateJson, result_json, submit, submit_columns, validate,
};
use super::init::{
    GROUP_ID_LEFT_OUT, InitArgs, ask_for_the_rest, from_flags, working_dir, write_file,
};
use super::submit::conclude;
use super::types::Template;
use super::validate::submit_action;
use crate::error::GddyError;
use crate::output_schema::output_schema;
use crate::scopes::{DOMAIN_CONNECT_TEMPLATE_READ, DOMAIN_CONNECT_TEMPLATE_WRITE};

output_schema!(CreateOutput {
    "file": "string";
    "fileAction": "string";
    "recordCount": "number";
    "template": "object";
    "providerId": "string";
    "serviceId": "string";
    "action": "string";
    "outcome": "string";
    "operation": "string", optional;
    "issues": "[]object";
    "pullRequest": "object", optional;
    "message": "string", optional;
    "embed": "object", optional;
});

/// What an AI assistant is told about the submit this command ends with.
const CONFIRMATION_NOTE: &str = "AI assistants: `template create` publishes the template in a \
     public pull request and claims the provider ID for the signed-in account. Before passing \
     --confirm, show the user the provider and service IDs and the records, and get their \
     explicit confirmation. Do not infer it from a request to create a template.";

/// Said when the user was asked and chose not to submit.
const NOT_SUBMITTED: &str = "The template is saved and ready, and was not submitted.";

#[derive(Debug, Clone, clap::Args)]
struct Args {
    #[command(flatten)]
    template: InitArgs,

    /// Submit the template without being asked first; needed with --non-interactive
    #[arg(long = "confirm")]
    confirm: bool,
}

/// How far a run goes once the template has passed the checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// A dry run: nothing is written and nothing is submitted.
    Check,
    /// `--confirm` was given, so submit.
    Submit,
    /// Ask the user, who is at a terminal.
    Ask,
}

/// Submitting is public and cannot be undone, so a run that cannot ask needs
/// `--confirm`. Decided before anything is written, so a refused run leaves
/// nothing behind. The note is for an AI assistant reading the output on a
/// user's behalf; a person at a terminal does not need it.
fn mode(
    dry_run: bool,
    confirm: bool,
    interactive: bool,
    show_agent_note: bool,
) -> cli_engine::Result<Mode> {
    if dry_run {
        return Ok(Mode::Check);
    }
    if confirm {
        return Ok(Mode::Submit);
    }
    if interactive {
        return Ok(Mode::Ask);
    }
    let agent_note = if show_agent_note {
        format!(" {CONFIRMATION_NOTE}")
    } else {
        String::new()
    };
    Err(GddyError::validation(format!(
        "`template create` ends by submitting the template: it opens a public pull request \
         and registers the provider ID to your account, which cannot be undone from the \
         CLI.{agent_note}"
    ))
    .with_fix(
        "Pass --confirm to submit, or --dry-run to run the checks without writing or \
         submitting anything. To write the file only, use `gddy domain-connect template init`.",
    )
    .with_system(SYSTEM)
    .into_cli_error())
}

/// The template as the JSON object that goes into the file and is sent to be
/// checked and submitted, so the three never differ.
fn as_json(template: &Template) -> cli_engine::Result<TemplateJson> {
    match serde_json::to_value(template) {
        Ok(Value::Object(body)) => Ok(body),
        _ => Err(GddyError::unexpected("could not encode the template")
            .with_system(SYSTEM)
            .into_cli_error()),
    }
}

/// What the user is asked before the submit: what is about to be published,
/// and that it cannot be taken back.
fn question(path: &Path, template: &Template) -> String {
    let file = path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    let records = match template.records.len() {
        1 => "1 record".to_owned(),
        count => format!("{count} records"),
    };
    format!(
        "{file} is saved and ready: provider {provider}, service {}, {records}. Submitting \
         opens a public pull request and registers {provider} to your account, and cannot be \
         undone from the CLI. Submit it now?",
        template.service_id,
        provider = template.provider_id
    )
}

/// The result when the user answered no: the file is kept and can be
/// submitted later.
fn not_submitted(
    path: &Path,
    body: &TemplateJson,
    checked: &domains_client::types::TemplateAssessment,
    show_agent_note: bool,
) -> CommandResult {
    let mut data = result_json(path, body, checked);
    data["message"] = Value::String(NOT_SUBMITTED.to_owned());
    CommandResult::new(data).with_next_actions(vec![submit_action(
        &path.display().to_string(),
        show_agent_note,
    )])
}

/// What a run needs besides the template itself.
struct Run<'a> {
    client: &'a domains_client::Client,
    /// Asked only in [`Mode::Ask`], which is chosen only at a terminal.
    prompter: &'a dyn Prompter,
    dir: &'a Path,
    force: bool,
    mode: Mode,
    show_agent_note: bool,
}

/// Writes the file, checks the template and, once it is ready and the user
/// has agreed, submits it. The file is written first, so a template that is
/// not ready, or that the user decides not to submit, is still there to fix
/// and submit later.
async fn create(mut template: Template, run: &Run<'_>) -> cli_engine::Result<CommandResult> {
    let dry_run = run.mode == Mode::Check;
    let group_id_left_out = template.ungroup_lone_record();
    let body = as_json(&template)?;
    let (path, file_action) = write_file(&template, run.dir, run.force, dry_run)?;

    // The check `template validate` makes. Anything but READY ends the run
    // here with the issues.
    let checked = validate(run.client, &body).await?;
    let ready = conclude(&path, &body, &checked, true, !dry_run)?;

    let mut result = match run.mode {
        Mode::Check => ready,
        Mode::Ask if !run.prompter.confirm(&question(&path, &template), false)? => {
            not_submitted(&path, &body, &checked, run.show_agent_note)
        }
        Mode::Ask | Mode::Submit => {
            let outcome = submit(run.client, &body).await?;
            conclude(&path, &body, &outcome, false, true)?
        }
    };
    result.data["fileAction"] = json!(file_action);
    result.data["recordCount"] = json!(template.records.len());
    result.data["template"] = Value::Object(body);
    Ok(if group_id_left_out {
        result.with_warning(GROUP_ID_LEFT_OUT)
    } else {
        result
    })
}

/// The submit view, with what happened to the file and how much it holds
/// after the file's name.
fn view_columns() -> Vec<TableColumn> {
    let mut columns = submit_columns();
    columns.splice(
        1..1,
        [
            TableColumn::new("fileAction", "File action"),
            TableColumn::new("recordCount", "Records"),
        ],
    );
    columns
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<Args, _, _, _>(
        CommandSpec::from_args::<Args>(
            "create",
            "Create, check and submit a Domain Connect template",
        )
        .with_long(format!(
            "Write a Domain Connect template, check it and submit it, in one command. It \
                 does what `template init`, `template validate` and `template submit` do one \
                 after the other, and takes the same flags as `template init`.\n\
                 \n\
                 In a terminal, the command asks for any provider or service detail the \
                 flags leave out, then for the DNS records when no --add-<type> flag gives \
                 one. It asks the same questions as `template init`. With --advanced it \
                 also asks for the optional settings, like a \
                 description or a logo, and for each record's TTL and priority. It writes \
                 the template to \
                 <provider-id>.<service-id>.json in the \
                 current directory, checks it, and asks before it submits. Answer no to keep \
                 the file without submitting it.\n\
                 \n\
                 A template that's INVALID or BLOCKED isn't submitted: the command lists \
                 the issues and exits with an error. The file stays in place, so you can fix \
                 it and run `gddy domain-connect template submit`.\n\
                 \n\
                 Submitting is public and can't be undone from the CLI. With \
                 --non-interactive nothing can ask you first, so pass --confirm to submit. \
                 Pass --dry-run to run the checks without writing the file or submitting \
                 anything.\n\
                 \n\
                 {CONFIRMATION_NOTE} Use --non-interactive; the prompts need a terminal. Ask \
                 the user for the provider and service details instead of inventing them. \
                 Run `gddy guide domain-connect` and read \"Plan the template for your service\" \
                 before you ask the user anything.\n\
                 \n\
                 Example:\n\
                   gddy domain-connect template create \\\n\
                     --non-interactive \\\n\
                     --provider-id acme.com \\\n\
                     --provider-name \"Acme Corp\" \\\n\
                     --service-id email \\\n\
                     --service-name \"Acme Email\" \\\n\
                     --add-mx \"value=mail.acme.com,priority=10\" \\\n\
                     --add-txt \"data=v=spf1 include:_spf.acme.com ~all\" \\\n\
                     --confirm"
        ))
        .with_interactivity(InteractivityPolicy::DefaultOnTty)
        .with_system(SYSTEM)
        .with_tier(Tier::Mutate)
        .mutates(true)
        .handles_dry_run(true)
        .with_scopes(&[DOMAIN_CONNECT_TEMPLATE_READ, DOMAIN_CONNECT_TEMPLATE_WRITE])
        .with_output_schema::<CreateOutput>()
        .with_view(view_columns()),
        |ctx, args: Args| async move {
            let show_agent_note = ctx.middleware.output_format != "human";
            let mode = mode(
                ctx.dry_run(),
                args.confirm,
                ctx.is_interactive(),
                show_agent_note,
            )?;
            let mut template = from_flags(&args.template)?;
            // The user is signed in before this handler runs, so the client
            // is built before the questions and nothing typed is lost to it.
            let client = crate::domain::common::make_client(&ctx).await?;
            ask_for_the_rest(&ctx, args.template.advanced, &mut template)?;
            let dir = working_dir()?;
            let prompter = ctx.prompter();
            let run = Run {
                client: &client,
                prompter: prompter.as_ref(),
                dir: &dir,
                force: args.template.force,
                mode,
                show_agent_note,
            };
            create(template, &run).await
        },
    )
}

#[cfg(test)]
#[path = "create_tests.rs"]
mod tests;

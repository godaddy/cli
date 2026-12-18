//! `gddy domain-connect widget-host add` — register hostnames for the widget.

use cli_engine::{CommandResult, CommandSpec, RuntimeCommandSpec, Tier};
use serde_json::json;

use super::common::{
    Report, SYSTEM, TERMS_URL, find, list_action, parse_hostname, register, result_columns, unique,
};
use crate::idn::{DomainForm, DomainFormArgs};
use crate::output_schema::output_schema;
use crate::scopes::{DOMAIN_CONNECT_TEMPLATE_READ, DOMAIN_CONNECT_TEMPLATE_WRITE};

output_schema!(AddOutput {
    "hostnames": "[]object";
    "message": "string", optional;
    "termsUrl": "string";
});

const ADDED: &str = "added";
const WOULD_ADD: &str = "would add";
const ALREADY_REGISTERED: &str = "already registered";

/// Said when a hostname was registered. The service remembers its answer for
/// a short time, so the widget can take a moment to work on a new hostname.
const TAKES_EFFECT: &str =
    "The widget can take a minute or two to start working on a new hostname.";

#[derive(Debug, Clone, clap::Args)]
struct Args {
    /// Hostname of a page that shows the widget, like shop.example.com, or a wildcard in quotes, like '*.example.com'. Give more than one to register several at once
    #[arg(value_name = "HOSTNAME", required = true, value_parser = parse_hostname)]
    hostname: Vec<String>,

    #[command(flatten)]
    domain_format: DomainFormArgs,
}

/// Registers each hostname, or under a dry run only reads whether the account
/// has it, which also makes the service check the name. A hostname the
/// account already has is reported and is not a failure.
async fn add(
    client: &domains_client::Client,
    hostnames: &[String],
    form: DomainForm,
    dry_run: bool,
) -> cli_engine::Result<CommandResult> {
    let mut report = Report::new(form);
    for hostname in hostnames {
        let result = if dry_run {
            find(client, hostname)
                .await
                .map(|registered| match registered {
                    true => ALREADY_REGISTERED,
                    false => WOULD_ADD,
                })
        } else {
            register(client, hostname).await.map(|added| match added {
                true => ADDED,
                false => ALREADY_REGISTERED,
            })
        };
        if !report.record(hostname, result) {
            break;
        }
    }
    let added = report.any(ADDED);
    let rows = report.conclude(hostnames, "registered", dry_run)?;

    let mut data = json!({ "hostnames": rows, "termsUrl": TERMS_URL });
    if added {
        data["message"] = json!(TAKES_EFFECT);
    }
    let result = CommandResult::new(data);
    Ok(if dry_run {
        result.with_dry_run()
    } else {
        result.with_next_actions(vec![list_action()])
    })
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<Args, _, _, _>(
        CommandSpec::from_args::<Args>(
            "add",
            "Register hostnames where the Domain Connect widget works",
        )
        .with_long(format!(
            "Register one or more hostnames for the Domain Connect widget. The widget works \
             only on a page whose hostname you registered, so add each hostname that shows \
             it.\n\
             \n\
             A hostname is a name, for example shop.example.com. A wildcard, for example \
             '*.example.com', covers every subdomain of example.com, but not example.com \
             itself. Put a wildcard in quotes, so your shell doesn't expand the *. Give the \
             name alone, without https://, a port, or a path.\n\
             \n\
             Submitting a template registers its provider ID for you. If `gddy \
             domain-connect widget-host list` doesn't show it, add it here. The widget can \
             take a minute or two to start working on a new hostname.\n\
             \n\
             An account can register a limited number of hostnames, and the command tells \
             you when you reach that limit. A wildcard covers every subdomain with one \
             entry.\n\
             \n\
             The output lists what happened to each hostname. A hostname you already \
             registered shows as `already registered`, and that isn't an error. If the \
             command can't register a hostname, it exits with an error that says what \
             happened to each one. A hostname that failed isn't registered, so run the \
             command again for it.\n\
             \n\
             Pass --dry-run to check the hostnames without registering anything. A dry run \
             doesn't check the limit.\n\
             \n\
             The widget's terms and conditions are at {TERMS_URL}\n\
             \n\
             Examples:\n\
               gddy domain-connect widget-host add shop.example.com\n\
               gddy domain-connect widget-host add shop.example.com '*.example.net'"
        ))
        .with_system(SYSTEM)
        .with_tier(Tier::Mutate)
        .mutates(true)
        .handles_dry_run(true)
        .with_scopes(&[DOMAIN_CONNECT_TEMPLATE_READ, DOMAIN_CONNECT_TEMPLATE_WRITE])
        .with_output_schema::<AddOutput>()
        .with_view(result_columns()),
        |ctx, args: Args| async move {
            let form = args.domain_format.form(&ctx)?;
            let hostnames = unique(args.hostname);
            let client = crate::domain::common::make_client(&ctx).await?;
            add(&client, &hostnames, form, ctx.dry_run()).await
        },
    )
}

#[cfg(test)]
#[path = "add_tests.rs"]
mod tests;

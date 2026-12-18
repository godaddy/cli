//! `gddy domain-connect widget-host delete` — remove hostnames from the widget.

use cli_engine::{CommandResult, CommandSpec, RuntimeCommandSpec, Tier};
use serde_json::json;

use super::common::{
    Report, SYSTEM, find, list_action, parse_hostname, remove, result_columns, unique,
};
use crate::idn::{DomainForm, DomainFormArgs};
use crate::output_schema::output_schema;
use crate::scopes::{DOMAIN_CONNECT_TEMPLATE_READ, DOMAIN_CONNECT_TEMPLATE_WRITE};

output_schema!(DeleteOutput {
    "hostnames": "[]object";
    "message": "string", optional;
});

const REMOVED: &str = "removed";
const WOULD_REMOVE: &str = "would remove";
const NOT_REGISTERED: &str = "not registered";

/// Said when a hostname was removed. The service remembers its answer for a
/// short time, and the widget keeps working on a hostname that another
/// account also registered.
const TAKES_EFFECT: &str = "The widget can keep working on a removed hostname for a minute or two. It also keeps \
     working there while another account has the same hostname registered.";

#[derive(Debug, Clone, clap::Args)]
struct Args {
    /// Hostname to remove, exactly as `widget-host list` shows it, like shop.example.com, or a wildcard in quotes, like '*.example.com'. Give more than one to remove several at once
    #[arg(value_name = "HOSTNAME", required = true, value_parser = parse_hostname)]
    hostname: Vec<String>,

    #[command(flatten)]
    domain_format: DomainFormArgs,
}

/// Removes each hostname, or under a dry run only reads whether the account
/// has it. A hostname the account never registered is reported and is not a
/// failure.
async fn delete(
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
                    true => WOULD_REMOVE,
                    false => NOT_REGISTERED,
                })
        } else {
            remove(client, hostname).await.map(|removed| match removed {
                true => REMOVED,
                false => NOT_REGISTERED,
            })
        };
        if !report.record(hostname, result) {
            break;
        }
    }
    let removed = report.any(REMOVED);
    let rows = report.conclude(hostnames, "removed", dry_run)?;

    let mut data = json!({ "hostnames": rows });
    if removed {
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
            "delete",
            "Remove hostnames where the Domain Connect widget works",
        )
        .with_long(
            "Remove one or more hostnames you registered for the Domain Connect widget. The \
             widget stops working on pages at a removed hostname, unless another entry \
             covers it. To use the widget there again, register the hostname with \
             `widget-host add`.\n\
             \n\
             Give each hostname exactly as `gddy domain-connect widget-host list` shows it. \
             Removing a wildcard, for example '*.example.com', removes that one entry. It \
             doesn't remove a subdomain you registered on its own. Put a wildcard in quotes, \
             so your shell doesn't expand the *.\n\
             \n\
             The widget can keep working on a removed hostname for a minute or two. It also \
             keeps working there while another account has the same hostname registered.\n\
             \n\
             The command doesn't ask before it removes anything. Pass --dry-run to see what \
             it would remove. The output lists what happened to each hostname. A hostname \
             you never registered shows as `not registered`, and that isn't an error. If the \
             command can't remove a hostname, it exits with an error that says what happened \
             to each one. A hostname that failed is still registered, so run the command \
             again for it.\n\
             \n\
             Examples:\n\
               gddy domain-connect widget-host delete shop.example.com\n\
               gddy domain-connect widget-host delete shop.example.com '*.example.net'",
        )
        .with_system(SYSTEM)
        .with_tier(Tier::Destructive)
        .mutates(true)
        .handles_dry_run(true)
        .with_scopes(&[DOMAIN_CONNECT_TEMPLATE_READ, DOMAIN_CONNECT_TEMPLATE_WRITE])
        .with_output_schema::<DeleteOutput>()
        .with_view(result_columns()),
        |ctx, args: Args| async move {
            let form = args.domain_format.form(&ctx)?;
            let hostnames = unique(args.hostname);
            let client = crate::domain::common::make_client(&ctx).await?;
            delete(&client, &hostnames, form, ctx.dry_run()).await
        },
    )
}

#[cfg(test)]
#[path = "delete_tests.rs"]
mod tests;

//! `gddy domain-connect widget-host list` — the hostnames where the widget works.

use cli_engine::{
    CommandResult, CommandSpec, NextActionParam, RuntimeCommandSpec, TableColumn, Tier,
};
use domains_client::types::DomainConnectWidgetHost;
use serde_json::{Value, json};

use super::common::{SYSTEM, list};
use crate::idn::{DomainForm, DomainFormArgs};
use crate::next_action::next_action;
use crate::output_schema::output_schema;
use crate::scopes::DOMAIN_CONNECT_TEMPLATE_READ;

output_schema!(WidgetHost {
    "hostname": "string";
    "createdAt": "string";
});

#[derive(Debug, Clone, clap::Args)]
struct Args {
    #[command(flatten)]
    domain_format: DomainFormArgs,
}

fn view_columns() -> Vec<TableColumn> {
    vec![
        TableColumn::new("hostname", "Hostname")
            .essential(true)
            .no_truncate(true),
        TableColumn::new("createdAt", "Registered"),
    ]
}

/// The hostnames as the command returns them, in the service's order.
fn rows(hosts: &[DomainConnectWidgetHost], form: DomainForm) -> Vec<Value> {
    hosts
        .iter()
        .map(|host| {
            json!({
                "hostname": form.render(&host.hostname),
                "createdAt": host.created_at.to_string(),
            })
        })
        .collect()
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<Args, _, _, _>(
        CommandSpec::from_args::<Args>(
            "list",
            "List the hostnames where the Domain Connect widget works",
        )
        .with_long(
            "List every hostname you registered for the Domain Connect widget, sorted by \
             name. The widget works only on a page whose hostname is in this list.\n\
             \n\
             Submitting a template adds its provider ID to this list. If one is missing, \
             register it with `widget-host add`. A wildcard, for example *.example.com, \
             covers every subdomain of example.com, but not example.com itself.\n\
             \n\
             Example:\n\
               gddy domain-connect widget-host list",
        )
        .with_system(SYSTEM)
        .with_tier(Tier::Read)
        .with_scopes(&[DOMAIN_CONNECT_TEMPLATE_READ])
        .with_output_schema::<WidgetHost>()
        .with_view(view_columns()),
        |ctx, args: Args| async move {
            let form = args.domain_format.form(&ctx)?;
            let client = crate::domain::common::make_client(&ctx).await?;
            let hosts = list(&client).await?;
            Ok(
                CommandResult::new(json!(rows(&hosts, form))).with_next_actions(vec![
                    next_action(
                        "domain-connect widget-host add <hostname>",
                        "Register another hostname for the widget",
                    )
                    .with_param("hostname", NextActionParam::required()),
                ]),
            )
        },
    )
}

#[cfg(test)]
mod tests {
    use cli_engine::OutputSchema;

    use super::*;

    fn hosts(value: Value) -> Vec<DomainConnectWidgetHost> {
        serde_json::from_value(value).expect("hosts fixture")
    }

    fn hosts_of(hostname: &str) -> Vec<DomainConnectWidgetHost> {
        hosts(json!([{ "hostname": hostname, "createdAt": "2026-12-01T10:00:00Z" }]))
    }

    #[test]
    fn rows_keep_the_order_and_show_a_name_in_the_form_asked_for() {
        let hosts = hosts(json!([
            { "hostname": "*.example.com", "createdAt": "2026-12-01T10:00:00Z" },
            { "hostname": "xn--mnchen-3ya.de", "createdAt": "2026-12-02T10:00:00Z" },
        ]));

        let unicode = rows(&hosts, DomainForm::Unicode);
        assert_eq!(
            unicode,
            vec![
                json!({ "hostname": "*.example.com", "createdAt": "2026-12-01T10:00:00Z" }),
                json!({ "hostname": "münchen.de", "createdAt": "2026-12-02T10:00:00Z" }),
            ]
        );

        let punycode = rows(&hosts, DomainForm::Punycode);
        assert_eq!(punycode[1]["hostname"], "xn--mnchen-3ya.de");

        // A wildcard keeps its * in either form.
        let wildcard = hosts_of("*.xn--mnchen-3ya.de");
        assert_eq!(
            rows(&wildcard, DomainForm::Unicode)[0]["hostname"],
            "*.münchen.de"
        );
        assert_eq!(
            rows(&wildcard, DomainForm::Punycode)[0]["hostname"],
            "*.xn--mnchen-3ya.de"
        );
    }

    fn rendered(hostname: &str) -> String {
        cli_engine::preview_human_view(
            json!(rows(
                &hosts(json!([{ "hostname": hostname, "createdAt": "2026-12-01T10:00:00Z" }])),
                DomainForm::Unicode,
            )),
            &view_columns(),
        )
    }

    #[test]
    fn the_view_shows_each_hostname_with_the_date_it_was_registered() {
        let rendered = rendered("shop.example.com");

        assert!(rendered.contains("shop.example.com"), "{rendered}");
        assert!(rendered.contains("2026-12-01T10:00:00Z"), "{rendered}");
    }

    #[test]
    fn a_long_hostname_is_shown_in_full_before_its_date() {
        // Rendered at the width a pipe gets, where the table is narrowest:
        // the date gives way, the hostname is never cut short.
        let long = "*.a-rather-long-subdomain.of-a-long.customer-facing.example.com";

        let rendered = rendered(long);

        assert!(rendered.contains(long), "{rendered}");
    }

    #[test]
    fn an_account_with_no_hostnames_is_told_so() {
        let empty = cli_engine::preview_human_view(json!([]), &view_columns());

        assert!(empty.contains("(no results)"), "{empty}");
    }

    #[test]
    fn every_view_column_and_schema_field_is_a_field_of_a_row() {
        let row = &rows(
            &hosts(
                json!([{ "hostname": "shop.example.com", "createdAt": "2026-12-01T10:00:00Z" }]),
            ),
            DomainForm::Unicode,
        )[0];

        for column in view_columns() {
            assert!(row.get(&column.field).is_some(), "{}", column.field);
        }
        for field in WidgetHost::fields() {
            assert!(row.get(field.name).is_some(), "{}", field.name);
        }
    }

    #[test]
    fn list_reads_but_never_writes() {
        let meta = command().spec.metadata();
        assert_eq!(meta.scopes, [DOMAIN_CONNECT_TEMPLATE_READ]);
        assert!(!meta.dry_run_prompt);
    }
}

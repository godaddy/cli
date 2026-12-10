use cli_engine::{
    Alignment, CliCoreError, CommandResult, CommandSpec, NextAction, NextActionParam,
    RuntimeCommandSpec, TableColumn, Tier,
};
use serde_json::{Value, json};

use crate::hosting::client::ClientError;
use crate::hosting::common::{
    HostingProduct, HostingSubscriptionList, client_err, client_err_with_fix, make_client,
    next_page_token,
};
use crate::next_action::next_action;
use crate::scopes::HOSTING_SUBSCRIPTION_READ as SUB_READ;

#[derive(Debug, Clone, clap::Args)]
struct SubscriptionListArgs {
    /// Hosting product (required).
    #[arg(long, value_name = "PRODUCT", ignore_case = true)]
    hosting_product: HostingProduct,

    /// Maximum number of subscriptions to return. Omit to return all.
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
    limit: Option<u32>,
}

fn view_columns() -> Vec<TableColumn> {
    vec![
        TableColumn::new("totalAvailableSlots", "Available Slots").align(Alignment::Right),
        TableColumn::new("items", "Plans").nested(vec![
            TableColumn::new("subscriptionId", "Subscription ID").essential(true),
            TableColumn::new("label", "Plan"),
            TableColumn::new("tier", "Tier"),
            TableColumn::new("status", "Status"),
            TableColumn::new("availableSlots", "Free").align(Alignment::Right),
            TableColumn::new("slotLimit", "Slots").align(Alignment::Right),
            TableColumn::new("paidThroughDate", "Paid Through"),
        ]),
    ]
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<SubscriptionListArgs, _, _, _>(
        CommandSpec::from_args::<SubscriptionListArgs>(
            "list",
            "List available hosting plan subscriptions",
        )
        .with_long(
            "List hosting plan subscriptions available to attach to applications. \
             Results are autopaginated.",
        )
        .with_system("hosting")
        .with_tier(Tier::Read)
        .with_scopes(&[SUB_READ])
        .with_default_fields("totalAvailableSlots,items")
        .with_output_schema::<HostingSubscriptionList>()
        .with_view(view_columns()),
        |ctx, args: SubscriptionListArgs| async move {
            let limit = args.limit;
            let hosting_product = args.hosting_product;
            let client = make_client(&ctx, &[SUB_READ]).await?;

            let mut all_items: Vec<Value> = Vec::new();
            let mut page_token: Option<String> = None;

            loop {
                let page_limit =
                    limit.map(|cap| cap.saturating_sub(all_items.len() as u32).min(100));

                let response = client
                    .list_subscriptions(page_token.as_deref(), page_limit, hosting_product.as_str())
                    .await
                    .map_err(|e| list_err(e, hosting_product))?;

                if let Some(items) = response.get("items").and_then(|v| v.as_array()) {
                    all_items.extend(items.iter().cloned());
                }

                if limit.is_some_and(|cap| all_items.len() >= cap as usize) {
                    break;
                }

                match next_page_token(&response) {
                    Some(token) => page_token = Some(token),
                    None => break,
                }
            }

            Ok(list_result(all_items, limit))
        },
    )
}

/// The error of `subscription list`. A `501` for `MANAGED_WORDPRESS` is not a
/// fault: a WordPress site is billed by an Airo App Builder plan and has no
/// hosting plan, so the fix says that and points at the WordPress guide.
fn list_err(e: ClientError, hosting_product: HostingProduct) -> CliCoreError {
    if hosting_product == HostingProduct::ManagedWordpress
        && matches!(e, ClientError::Http { status: 501, .. })
    {
        return client_err_with_fix(
            e,
            "A WordPress site is billed by your Airo App Builder subscription, so it has no \
             hosting plan to list or attach. For the WordPress steps, run: \
             gddy guide hosting-wordpress",
        );
    }
    client_err(e)
}

/// Slot totals and next actions come from every plan fetched, so `--limit`
/// only shortens the list shown and can't hide a plan with a free slot.
fn list_result(mut items: Vec<Value>, limit: Option<u32>) -> CommandResult {
    let total_available_slots: u64 = items
        .iter()
        .filter_map(|item| item.get("availableSlots").and_then(|v| v.as_u64()))
        .sum();
    let next_actions = list_next_actions(&items);
    if let Some(cap) = limit {
        items.truncate(cap as usize);
    }
    CommandResult::new(json!({
        "items": items,
        "totalAvailableSlots": total_available_slots,
    }))
    .with_next_actions(next_actions)
}

fn list_next_actions(items: &[Value]) -> Vec<NextAction> {
    let attachable: Vec<String> = items
        .iter()
        .filter(|item| {
            item.get("availableSlots")
                .and_then(|v| v.as_u64())
                .unwrap_or(0)
                > 0
        })
        .filter_map(|item| {
            item.get("subscriptionId")
                .and_then(|v| v.as_str())
                .map(str::to_owned)
        })
        .collect();

    if attachable.is_empty() {
        return vec![next_action(
            "shopping catalog search --category webHosting",
            "Buy a Web Hosting plan for a Node.js app (NODEJS)",
        )];
    }

    let mut subscription_id = NextActionParam::required();
    subscription_id.r#enum = attachable;
    subscription_id.description = Some(
        "Hosting plan with availableSlots > 0. Confirm which plan to attach. \
         An app is attached to one plan."
            .to_owned(),
    );

    vec![
        next_action(
            "hosting subscription attach --app-id <app-id> --subscription-id <id>",
            "Attach an application to a hosting plan",
        )
        .with_param("app-id", NextActionParam::required())
        .with_param("subscription-id", subscription_id),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn http_err(status: u16) -> ClientError {
        ClientError::Http {
            status,
            body: r#"{"message":"m","details":[{"issue":"NOT_APPLICABLE"}]}"#.to_owned(),
            retry_after: None,
        }
    }

    /// What a caller sees of an error by default: the envelope without its
    /// metadata (which holds a timestamp) and the exit code.
    fn shown(e: CliCoreError) -> (cli_engine::Envelope, i32) {
        (
            cli_engine::build_error_envelope(&e, "hosting").prepare_for_render(""),
            cli_engine::exit_code_for_error(&e),
        )
    }

    #[test]
    fn a_501_for_wordpress_says_there_is_no_plan_to_list() {
        let (envelope, exit) = shown(list_err(http_err(501), HostingProduct::ManagedWordpress));
        let (generic, generic_exit) = shown(client_err(http_err(501)));
        let fix = envelope.fix.as_deref().unwrap_or_default();
        assert!(
            fix.starts_with("A WordPress site is billed by your Airo App Builder subscription")
                && fix.contains("no hosting plan to list or attach")
                && fix.ends_with("gddy guide hosting-wordpress"),
            "{fix}"
        );
        assert_eq!(envelope.error, generic.error);
        assert_eq!(exit, generic_exit);
    }

    #[test]
    fn a_501_for_web_hosting_keeps_the_generic_fix() {
        assert_eq!(
            shown(list_err(http_err(501), HostingProduct::WebHosting)),
            shown(client_err(http_err(501)))
        );
    }

    #[test]
    fn other_errors_are_unchanged() {
        for product in [HostingProduct::WebHosting, HostingProduct::ManagedWordpress] {
            for status in [400, 403, 404, 500, 503] {
                assert_eq!(
                    shown(list_err(http_err(status), product)),
                    shown(client_err(http_err(status))),
                    "{status} {product:?}"
                );
            }
            let network = || ClientError::Network("down".to_owned());
            assert_eq!(
                shown(list_err(network(), product)),
                shown(client_err(network())),
                "{product:?}"
            );
        }
    }

    #[test]
    fn limit_shortens_the_list_but_not_the_slot_total_or_next_actions() {
        let result = list_result(
            vec![
                json!({ "subscriptionId": "sub-full", "availableSlots": 0 }),
                json!({ "subscriptionId": "sub-free", "availableSlots": 1 }),
            ],
            Some(1),
        );

        assert_eq!(
            result.data["items"],
            json!([{ "subscriptionId": "sub-full", "availableSlots": 0 }])
        );
        assert_eq!(result.data["totalAvailableSlots"], 1);
        let actions = &result.metadata.next_actions;
        assert_eq!(actions.len(), 1);
        assert!(actions[0].command.contains("subscription attach"));
        assert_eq!(
            actions[0].params["subscription-id"].r#enum,
            vec!["sub-free".to_owned()]
        );
    }

    #[test]
    fn plans_render_as_a_nested_table() {
        let rendered = cli_engine::preview_human_view(
            json!({
                "totalAvailableSlots": 2,
                "items": [{
                    "subscriptionId": "sub-1",
                    "hostingProduct": "WEB_HOSTING",
                    "label": "Web Hosting Deluxe",
                    "tier": "DELUXE",
                    "status": "ACTIVE",
                    "attachedCount": 1,
                    "slotLimit": 3,
                    "availableSlots": 2,
                    "paidThroughDate": "2027-08-06T00:00:00Z",
                    "links": []
                }]
            }),
            &command().spec.view_columns,
        );
        assert!(rendered.contains("Plans:"), "{rendered}");
        assert!(rendered.contains("SUBSCRIPTION ID"), "{rendered}");
        assert!(rendered.contains("sub-1"), "{rendered}");
        assert!(!rendered.contains('{'), "{rendered}");
    }

    #[test]
    fn no_plans_render_without_raw_json() {
        let rendered = cli_engine::preview_human_view(
            json!({ "totalAvailableSlots": 0, "items": [] }),
            &command().spec.view_columns,
        );
        assert!(rendered.contains("Available Slots: 0"), "{rendered}");
        assert!(!rendered.contains('['), "{rendered}");
    }

    #[test]
    fn list_next_actions_attach_when_a_slot_is_free() {
        let actions = list_next_actions(&[json!({
            "subscriptionId": "sub-1",
            "availableSlots": 2
        })]);
        assert_eq!(actions.len(), 1);
        assert!(actions[0].command.contains("subscription attach"));
        assert_eq!(
            actions[0].params["subscription-id"].r#enum,
            vec!["sub-1".to_owned()]
        );
    }

    #[test]
    fn list_next_actions_shop_when_no_slots() {
        let actions = list_next_actions(&[json!({
            "subscriptionId": "sub-full",
            "availableSlots": 0
        })]);
        assert_eq!(actions.len(), 1);
        assert_eq!(
            actions[0].command,
            "gddy shopping catalog search --category webHosting"
        );
        let description = &actions[0].description;
        assert!(description.contains("Node.js"), "{description}");
        assert!(!description.contains("will use"), "{description}");
    }

    #[test]
    fn list_next_actions_shop_when_list_is_empty() {
        let actions = list_next_actions(&[]);
        assert_eq!(
            actions[0].command,
            "gddy shopping catalog search --category webHosting"
        );
    }
}

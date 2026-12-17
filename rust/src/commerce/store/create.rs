//! `gddy commerce store create --sandbox`.
//!
//! Creates a sandbox test store through Onboarding, then selects it the way
//! `store use` does, so the other commerce commands need no store id. A
//! developer gets one sandbox store: when the selected store is already an
//! active sandbox store, it is returned instead of creating another.

use cli_engine::{
    CommandContext, CommandResult, CommandSpec, NextAction, Result, RuntimeCommandSpec, Tier,
};
use commerce_client::types::{V1Store, V1StoreStatus};
use serde_json::{Value, json};

use super::context::{self, StoreEntry};
use crate::{
    commerce::{
        client::{fetch_store, make_client},
        onboarding,
    },
    next_action::{next_action, required_value},
    output_schema::output_schema,
    scopes::{COMMERCE_ONBOARDING_APPLICATION_WRITE, COMMERCE_STORE_READ},
};

const SYSTEM: &str = "commerce";

output_schema!(CreateResult {
    "storeId": "string", optional;
    "name": "string";
    "sandbox": "bool";
    "status": "string", optional;
    "applicationId": "string", optional;
    "environment": "string";
    "action": "string";
});

#[derive(Debug, Clone, clap::Args)]
struct CreateArgs {
    /// Create a sandbox test store, where card payments never charge real
    /// money. Required: you can only create sandbox stores.
    #[arg(long, required = true)]
    sandbox: bool,
    /// Name of the test store, for example "Demo shop".
    #[arg(long, value_name = "NAME", default_value = "Test store")]
    name: String,
    /// Two-letter country code of the store's market, for example US or CA.
    #[arg(long, value_name = "COUNTRY", default_value = "US", value_parser = parse_country)]
    country: String,
}

fn parse_country(raw: &str) -> std::result::Result<String, String> {
    let code = raw.trim().to_ascii_uppercase();
    if code.len() == 2 && code.bytes().all(|b| b.is_ascii_alphabetic()) {
        Ok(code)
    } else {
        Err(format!(
            "{raw:?} is not a two-letter country code, for example US"
        ))
    }
}

/// True for a store that takes only test payments and is not archived.
pub(super) fn is_active_sandbox(store: &V1Store) -> bool {
    store.mock_processor == Some(true) && store.status == Some(V1StoreStatus::Active)
}

/// The selected store for `env`, if it is an active sandbox store.
async fn selected_sandbox(ctx: &CommandContext, env: &str) -> Result<Option<(String, V1Store)>> {
    let Some(selected) = context::saved_store(env)? else {
        return Ok(None);
    };
    let client = make_client(ctx, &[COMMERCE_STORE_READ]).await?;
    match fetch_store(&client, &selected.store_id, env).await {
        Ok(store) if is_active_sandbox(&store) => Ok(Some((selected.store_id, store))),
        // A selected store that is live, archived or gone does not stop a create.
        _ => Ok(None),
    }
}

fn result(store_id: Option<&str>, name: &str, status: Option<String>, env: &str) -> Value {
    json!({
        "storeId": store_id,
        "name": name,
        "sandbox": true,
        "status": status,
        "environment": env,
    })
}

fn create_next_actions(store_id: &str) -> Vec<NextAction> {
    vec![
        next_action(
            "platform app enable gddy-payments --store-id <store-id>",
            "Enable GoDaddy Payments on the store to take test card payments",
        )
        .with_param("store-id", required_value(store_id)),
    ]
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<CreateArgs, _, _, _>(
        CommandSpec::from_args::<CreateArgs>("create", "Create a sandbox test store")
            .with_long(
                "Creates a sandbox test store owned by your GoDaddy account, for building and \
                testing apps. Card payments on it never charge real money. You can only create \
                sandbox stores, so pass --sandbox.\n\
                \n\
                The new store becomes the store the other commerce commands use. You get one \
                sandbox store: if the store you selected is already an active sandbox store, \
                the command shows it instead of creating another. Archive it with \
                `gddy commerce store archive` to create a new one.\n\
                \n\
                To take test card payments, enable GoDaddy Payments on the store afterwards with \
                `gddy platform app enable gddy-payments --store-id <store-id>`.\n\
                \n\
                Examples:\n  \
                gddy commerce store create --sandbox\n  \
                gddy commerce store create --sandbox --name \"Demo shop\" --country CA",
            )
            .with_system(SYSTEM)
            .with_tier(Tier::Mutate)
            .handles_dry_run(true)
            .with_output_schema::<CreateResult>()
            .with_scopes(&[COMMERCE_ONBOARDING_APPLICATION_WRITE, COMMERCE_STORE_READ]),
        |ctx, args: CreateArgs| async move {
            let env = ctx.middleware.env.clone();
            if let Some((store_id, store)) = selected_sandbox(&ctx, &env).await? {
                let mut data = result(
                    Some(&store_id),
                    store.display_name.as_deref().unwrap_or(&args.name),
                    store.status.map(|status| status.to_string()),
                    &env,
                );
                data["action"] = json!("existing");
                let output = CommandResult::new(data);
                return Ok(if ctx.dry_run() {
                    output.with_dry_run()
                } else {
                    output.with_next_actions(create_next_actions(&store_id))
                });
            }

            if ctx.dry_run() {
                context::check_can_save()?;
                let mut data = result(None, &args.name, None, &env);
                data["action"] = json!("would create");
                return Ok(CommandResult::new(data).with_dry_run());
            }

            let onboarding_client = onboarding::make_client(&ctx).await?;
            let created =
                onboarding::create_sandbox_store(&onboarding_client, &args.name, &args.country)
                    .await?;
            let store_client = make_client(&ctx, &[COMMERCE_STORE_READ]).await?;
            let store = fetch_store(&store_client, &created.store_id, &env)
                .await
                .ok();
            context::save_store(
                &env,
                StoreEntry {
                    store_id: created.store_id.clone(),
                    business_id: store.as_ref().and_then(|s| s.business_id.clone()),
                    display_name: Some(
                        store
                            .as_ref()
                            .and_then(|s| s.display_name.clone())
                            .unwrap_or_else(|| args.name.clone()),
                    ),
                },
            )?;
            let mut data = result(
                Some(&created.store_id),
                &args.name,
                store
                    .as_ref()
                    .and_then(|s| s.status.map(|status| status.to_string())),
                &env,
            );
            data["applicationId"] = json!(created.application_id);
            data["action"] = json!("created");
            Ok(CommandResult::new(data).with_next_actions(create_next_actions(&created.store_id)))
        },
    )
}

#[cfg(test)]
mod tests {
    use cli_engine::{Cli, CliConfig, Stage};

    use super::*;

    #[test]
    fn is_a_mutate_tier_command_scoped_to_onboarding_write_and_store_read() {
        let spec = command().spec;
        assert_eq!(spec.tier, Some(Tier::Mutate));
        assert_eq!(
            spec.metadata().scopes,
            vec![
                COMMERCE_ONBOARDING_APPLICATION_WRITE.to_string(),
                COMMERCE_STORE_READ.to_string()
            ]
        );
    }

    #[test]
    fn country_codes_are_normalized_and_validated() {
        assert_eq!(parse_country(" ca ").as_deref(), Ok("CA"));
        for bad in ["", "USA", "U1", "1"] {
            assert!(parse_country(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn only_an_active_mock_processor_store_counts_as_a_sandbox() {
        let store = |mock: Option<bool>, status: Option<V1StoreStatus>| V1Store {
            mock_processor: mock,
            status,
            ..V1Store::default()
        };
        assert!(is_active_sandbox(&store(
            Some(true),
            Some(V1StoreStatus::Active)
        )));
        assert!(!is_active_sandbox(&store(
            Some(true),
            Some(V1StoreStatus::Disabled)
        )));
        assert!(!is_active_sandbox(&store(
            Some(false),
            Some(V1StoreStatus::Active)
        )));
        assert!(!is_active_sandbox(&store(
            None,
            Some(V1StoreStatus::Active)
        )));
    }

    #[test]
    fn next_action_enables_payments_on_the_new_store() {
        let actions = create_next_actions("store-1");
        assert_eq!(actions.len(), 1);
        assert_eq!(
            actions[0].command,
            "gddy platform app enable gddy-payments --store-id <store-id>"
        );
        assert_eq!(
            actions[0].params["store-id"].value.as_deref(),
            Some("store-1")
        );
    }

    fn cli() -> Cli {
        Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_min_stage(Stage::Beta)
                .with_default_auth_provider("godaddy")
                .with_module(crate::commerce::module()),
        )
    }

    #[tokio::test]
    async fn create_without_sandbox_is_rejected_before_any_request() {
        let output = cli()
            .run(["gddy", "commerce", "store", "create", "--output", "json"])
            .await;
        assert_ne!(output.exit_code, 0, "{}", output.rendered);
        assert!(output.rendered.contains("--sandbox"), "{}", output.rendered);
    }
}

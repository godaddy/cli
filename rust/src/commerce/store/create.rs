use cli_engine::{CliCoreError, CommandResult, CommandSpec, NextAction, RuntimeCommandSpec, Tier};
use serde_json::{Value, json};

use crate::commerce::onboarding::{ClientError, OnboardingClient};
use crate::error::GddyError;
use crate::next_action::{next_action, required_value};
use crate::scopes::COMMERCE_ONBOARDING_APPLICATION_WRITE;

#[derive(Debug, Clone, clap::Args)]
struct CreateArgs {
    /// Create a sandbox test store, where card payments are simulated.
    /// Required: only sandbox stores can be created.
    #[arg(long, required = true)]
    sandbox: bool,
    /// Name of the test store, e.g. "My test shop".
    #[arg(long, value_name = "NAME", default_value = "Test store")]
    name: String,
    /// Two-letter country code of the store's market, e.g. US or CA.
    #[arg(long, value_name = "COUNTRY", default_value = "US", value_parser = parse_country)]
    country: String,
}

fn parse_country(raw: &str) -> Result<String, String> {
    let code = raw.trim().to_ascii_uppercase();
    if code.len() == 2 && code.bytes().all(|b| b.is_ascii_alphabetic()) {
        Ok(code)
    } else {
        Err(format!(
            "{raw:?} is not a two-letter country code (e.g. US)"
        ))
    }
}

/// The store-facing fields of an onboarding application. The business that
/// Onboarding creates alongside the store is an internal detail and is left out.
fn created_store(application: &Value, name: &str) -> Result<Value, CliCoreError> {
    let store_id = application["metadata"]["storeId"]
        .as_str()
        .filter(|id| !id.is_empty());
    let Some(store_id) = store_id else {
        return Err(GddyError::unexpected(format!(
            "The store was not created (application {}, status {})",
            application["id"].as_str().unwrap_or("unknown"),
            application["status"].as_str().unwrap_or("unknown"),
        ))
        .with_system("commerce")
        .into_cli_error());
    };
    Ok(json!({
        "storeId": store_id,
        "name": name,
        "sandbox": true,
        "status": application["status"],
        "applicationId": application["id"],
    }))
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

fn client_err(e: ClientError) -> CliCoreError {
    match e {
        ClientError::Http { status, body } if status == 401 || status == 403 => {
            GddyError::from_http(status, body, "commerce")
                .with_fix("Sign in again, then retry: gddy auth login")
                .into_cli_error()
        }
        e => GddyError::from(e).into_cli_error(),
    }
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<CreateArgs, _, _, _>(
        CommandSpec::from_args::<CreateArgs>("create", "Create a sandbox test store")
            .with_long(
                "Creates a sandbox test store owned by your GoDaddy account, for building and \
                testing apps. Card payments on it are simulated and never charge real money. Only \
                sandbox stores can be created, so --sandbox is required. Each run creates a new \
                store.\n\
                \n\
                To take test card payments, enable GoDaddy Payments on the store afterwards with \
                `gddy platform app enable gddy-payments --store-id <store-id>`.",
            )
            .with_system("commerce")
            .with_tier(Tier::Mutate)
            .mutates(true)
            .with_scopes(&[COMMERCE_ONBOARDING_APPLICATION_WRITE]),
        |ctx, args: CreateArgs| async move {
            let required = vec![COMMERCE_ONBOARDING_APPLICATION_WRITE.to_owned()];
            let token = ctx.credential_with_scopes(&required).await?.token;
            let base_url = crate::environments::resolve(&ctx.middleware.env)?.payments_signup_url;
            let application = OnboardingClient::new(base_url, token)
                .create_test_business(&args.name, &args.country)
                .await
                .map_err(client_err)?;
            let store = created_store(&application, &args.name)?;
            let next_actions = store["storeId"]
                .as_str()
                .map(create_next_actions)
                .unwrap_or_default();
            Ok(CommandResult::new(store).with_next_actions(next_actions))
        },
    )
}

#[cfg(test)]
mod tests {
    use cli_engine::{Cli, CliConfig, Stage};

    use super::*;

    #[test]
    fn is_a_mutate_tier_command_scoped_to_onboarding_write() {
        let spec = command().spec;
        assert_eq!(spec.tier, Some(Tier::Mutate));
        assert!(spec.mutates);
        assert_eq!(
            spec.metadata().scopes,
            vec![COMMERCE_ONBOARDING_APPLICATION_WRITE.to_string()]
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
    fn created_store_keeps_store_fields_and_drops_the_business() {
        let application = json!({
            "id": "urn:app:abc",
            "status": "COMPLETED",
            "metadata": { "storeId": "store-1", "businessId": "biz-1" },
        });
        let store = created_store(&application, "Test store").expect("store id present");
        assert_eq!(
            store,
            json!({
                "storeId": "store-1",
                "name": "Test store",
                "sandbox": true,
                "status": "COMPLETED",
                "applicationId": "urn:app:abc",
            })
        );
    }

    #[test]
    fn created_store_without_a_store_id_is_an_error_naming_the_application() {
        let application = json!({ "id": "urn:app:abc", "status": "PENDING", "metadata": {} });
        let err = created_store(&application, "Test store").expect_err("no store id");
        let message = err.to_string();
        assert!(message.contains("urn:app:abc"), "{message}");
        assert!(message.contains("PENDING"), "{message}");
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

    #[test]
    fn a_forbidden_response_suggests_signing_in_again() {
        let err = client_err(ClientError::Http {
            status: 403,
            body: r#"{"message":"forbidden"}"#.to_owned(),
        });
        let envelope = cli_engine::build_error_envelope(&err, "commerce");
        assert!(
            envelope
                .fix
                .as_deref()
                .is_some_and(|fix| fix.contains("gddy auth login")),
            "{envelope:?}"
        );
    }

    fn cli() -> Cli {
        Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_min_stage(Stage::Experimental)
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

    #[tokio::test]
    async fn create_requires_auth() {
        const AUTH_FAILURE_EXIT: i32 = 2;
        let output = cli()
            .run([
                "gddy",
                "commerce",
                "store",
                "create",
                "--sandbox",
                "--output",
                "json",
            ])
            .await;
        assert_eq!(
            output.exit_code, AUTH_FAILURE_EXIT,
            "commerce store create should require auth: {}",
            output.rendered
        );
    }
}

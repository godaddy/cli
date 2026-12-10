use cli_engine::{CommandResult, CommandSpec, RuntimeCommandSpec, Tier};

use crate::hosting::common::{HostingWebAccount, make_client, web_account_client_err};
use crate::scopes::HOSTING_ACCOUNT_READ as ACCOUNT_READ;

#[derive(Debug, Clone, clap::Args)]
pub(super) struct AccountIdArgs {
    /// Account ID, a UUID like 3f2a9c4e-1111-4a5b-8c6d-000000000001. It's the
    /// ID in the address of the account's page in your GoDaddy hosting
    /// dashboard.
    #[arg(long = "account-id", value_name = "ACCOUNT_ID", value_parser = parse_account_id)]
    pub account_id: String,
}

/// Accepts any UUID spelling and sends the hyphenated lowercase form, so a
/// mistyped ID fails here instead of as a `404` from the service.
fn parse_account_id(value: &str) -> Result<String, String> {
    uuid::Uuid::parse_str(value.trim())
        .map(|id| id.hyphenated().to_string())
        .map_err(|_| "expected a UUID, for example 3f2a9c4e-1111-4a5b-8c6d-000000000001".to_owned())
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<AccountIdArgs, _, _, _>(
        CommandSpec::from_args::<AccountIdArgs>("get", "Show one Web Hosting account")
            .with_long(
                "Show one Web Hosting account: its ID, primary domain, status, region, \
                 IP address and creation date. `status` is ACTIVE, PROVISIONING, \
                 SUSPENDED, REMOVING or UNKNOWN. Point DNS records at the IP address. \
                 Other accounts can share it.",
            )
            .with_system("hosting")
            .with_tier(Tier::Read)
            .with_scopes(&[ACCOUNT_READ])
            .with_default_fields("accountId,primaryDomain,status,region,ipAddress,createdAt")
            .with_output_schema::<HostingWebAccount>(),
        |ctx, args: AccountIdArgs| async move {
            let client = make_client(&ctx, &[ACCOUNT_READ]).await?;
            let data = client
                .get_hosting_account(&args.account_id)
                .await
                .map_err(web_account_client_err)?;
            Ok(CommandResult::new(data))
        },
    )
}

#[cfg(test)]
mod tests {
    use super::parse_account_id;
    use crate::hosting::client::{ClientError, HostingClient};
    use crate::hosting::common::{WEB_ACCOUNT_ID_HINT, web_account_client_err};
    use crate::hosting::test_support::run_hosting;
    use cli_engine::build_error_envelope;

    #[test]
    fn an_account_id_is_sent_in_hyphenated_lowercase() {
        for spelling in [
            "3f2a9c4e-1111-4a5b-8c6d-000000000001",
            "3F2A9C4E-1111-4A5B-8C6D-000000000001",
            " 3f2a9c4e11114a5b8c6d000000000001 ",
        ] {
            assert_eq!(
                parse_account_id(spelling).as_deref(),
                Ok("3f2a9c4e-1111-4a5b-8c6d-000000000001"),
                "{spelling:?}"
            );
        }
    }

    #[test]
    fn an_account_id_that_is_not_a_uuid_is_refused() {
        for bad in ["", "9388049", "example.com", "VPS-phx3-3f2a9c4e"] {
            assert!(parse_account_id(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_missing_account_says_where_the_id_comes_from() {
        let error = web_account_client_err(ClientError::Http {
            status: 404,
            body: "{}".to_owned(),
            retry_after: None,
        });
        assert_eq!(
            build_error_envelope(&error, "hosting").fix.as_deref(),
            Some(WEB_ACCOUNT_ID_HINT)
        );
    }

    const ACCOUNT: &str = "3f2a9c4e-1111-4a5b-8c6d-000000000001";

    #[tokio::test]
    async fn the_client_reads_one_account_by_id() {
        use httpmock::prelude::*;
        use serde_json::json;

        let server = MockServer::start_async().await;
        let mock = server
            .mock_async(|when, then| {
                when.method(GET)
                    .path(format!("/v1/hosting/accounts/{ACCOUNT}"))
                    .header("authorization", "Bearer test-token");
                then.status(200).json_body(json!({
                    "accountId": ACCOUNT, "primaryDomain": "example.com", "status": "ACTIVE",
                    "region": "EUROPE", "ipAddress": "198.51.100.24",
                    "createdAt": "2026-04-13T07:55:22Z"
                }));
            })
            .await;

        let body = HostingClient::new(&server.base_url(), "test-token")
            .get_hosting_account(ACCOUNT)
            .await
            .expect("get hosting account");

        mock.assert_async().await;
        assert_eq!(body["status"], "ACTIVE");
        assert_eq!(body["primaryDomain"], "example.com");
    }

    #[tokio::test]
    async fn get_help_names_the_fields() {
        let help = run_hosting(
            &super::super::tests::cli_with_web(),
            &["web", "get", "--help"],
        )
        .await;
        for field in ["--account-id", "status", "primary domain", "IP address"] {
            assert!(help.contains(field), "missing {field}: {help}");
        }
    }
}

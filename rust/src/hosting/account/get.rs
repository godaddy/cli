use cli_engine::{CliCoreError, CommandResult, CommandSpec, RuntimeCommandSpec, Tier};

use crate::error::GddyError;
use crate::hosting::client::ClientError;
use crate::hosting::common::{
    HostingAccount, client_err, empty_auth_err, error_issues, make_client,
};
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
    if value.trim().is_empty() {
        return Err("--account-id can't be empty.".to_owned());
    }
    uuid::Uuid::parse_str(value.trim())
        .map(|id| id.hyphenated().to_string())
        .map_err(|_| {
            format!(
                "\"{value}\" is not an account ID. IDs are UUIDs, for example \
                 3f2a9c4e-1111-4a5b-8c6d-000000000001."
            )
        })
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<AccountIdArgs, _, _, _>(
        CommandSpec::from_args::<AccountIdArgs>("get", "Show one Web Hosting account")
            .with_long(
                "Show one Web Hosting account: its ID, primary domain, status, region, \
                 IP address and creation date. `status` is ACTIVE, PROVISIONING, \
                 SUSPENDED, REMOVING or UNKNOWN. `region` is NORTH_AMERICA, EUROPE \
                 or ASIA. The service can add more values later. Point DNS records \
                 at the IP address. Other accounts can share it.",
            )
            .with_system("hosting")
            .with_tier(Tier::Read)
            .with_scopes(&[ACCOUNT_READ])
            .with_default_fields("accountId,primaryDomain,status,region,ipAddress,createdAt")
            .with_output_schema::<HostingAccount>(),
        |ctx, args: AccountIdArgs| async move {
            let client = make_client(&ctx, &[ACCOUNT_READ]).await?;
            let data = client
                .get_hosting_account(&args.account_id)
                .await
                .map_err(|e| account_client_err(e, &args.account_id))?;
            Ok(CommandResult::new(data))
        },
    )
}

/// Where a customer finds a Web Hosting account ID.
const ACCOUNT_ID_HINT: &str = "Check the account ID. It's the ID in the address of the \
     account's page in your GoDaddy hosting dashboard, for example \
     3f2a9c4e-1111-4a5b-8c6d-000000000001.";

/// [`client_err`] with plain messages for a missing account, a `403`
/// `ACTION_DISABLED`, and a `401` or `403` that arrives with no body. The
/// service answers `404` for an account owned by someone else too.
fn account_client_err(e: ClientError, account_id: &str) -> CliCoreError {
    if let Some(err) = empty_auth_err(&e) {
        return err.into_cli_error();
    }
    let ClientError::Http { status, .. } = &e else {
        return client_err(e);
    };
    match *status {
        404 => GddyError::not_found(format!(
            "No Web Hosting account {account_id} in your account."
        ))
        .with_fix(ACCOUNT_ID_HINT)
        .with_system("hosting")
        .into_cli_error(),
        403 if error_issues(&e)
            .iter()
            .any(|issue| issue == "ACTION_DISABLED") =>
        {
            GddyError::from_status(
                403,
                "Web Hosting account details aren't available for your account.",
                "hosting",
            )
            .with_fix(
                "Don't run the command again or log in again; neither changes the \
                 result. Use your GoDaddy hosting dashboard instead.",
            )
            .into_cli_error()
        }
        _ => client_err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::{ACCOUNT_ID_HINT, account_client_err, parse_account_id};
    use crate::hosting::client::{ClientError, HostingClient};
    use crate::hosting::test_support::{cli, run_hosting};
    use cli_engine::build_error_envelope;

    const ACCOUNT: &str = "3f2a9c4e-1111-4a5b-8c6d-000000000001";

    #[test]
    fn an_account_id_is_sent_in_hyphenated_lowercase() {
        for spelling in [
            "3f2a9c4e-1111-4a5b-8c6d-000000000001",
            "3F2A9C4E-1111-4A5B-8C6D-000000000001",
            " 3f2a9c4e11114a5b8c6d000000000001 ",
        ] {
            assert_eq!(
                parse_account_id(spelling).as_deref(),
                Ok(ACCOUNT),
                "{spelling:?}"
            );
        }
    }

    #[test]
    fn an_empty_account_id_is_named_as_empty() {
        for empty in ["", "  "] {
            assert_eq!(
                parse_account_id(empty).expect_err("empty"),
                "--account-id can't be empty."
            );
        }
    }

    #[test]
    fn an_account_id_that_is_not_a_uuid_is_refused() {
        for bad in ["9388049", "example.com", "VPS-phx3-3f2a9c4e"] {
            let message = parse_account_id(bad).expect_err("not a UUID");
            assert!(message.contains("is not an account ID"), "{bad}: {message}");
        }
    }

    fn envelope(status: u16, body: &str) -> cli_engine::Envelope {
        let e = ClientError::Http {
            status,
            body: body.to_owned(),
            retry_after: None,
        };
        build_error_envelope(&account_client_err(e, ACCOUNT), "hosting")
    }

    #[test]
    fn a_missing_account_is_named_and_says_where_the_id_comes_from() {
        let env = envelope(
            404,
            r#"{"name":"NOT_FOUND","message":"x","details":[{"issue":"NOT_FOUND"}]}"#,
        );
        let error = env.error.as_ref().expect("error");
        assert_eq!(error.code, "NOT_FOUND");
        assert_eq!(
            error.message,
            format!("No Web Hosting account {ACCOUNT} in your account.")
        );
        assert_eq!(env.fix.as_deref(), Some(ACCOUNT_ID_HINT));
    }

    #[test]
    fn a_disabled_action_says_not_to_retry_or_log_in_again() {
        let env = envelope(
            403,
            r#"{"name":"ACTION_DISABLED","message":"x","details":[{"issue":"ACTION_DISABLED"}]}"#,
        );
        let error = env.error.as_ref().expect("error");
        assert!(
            error.message.contains("aren't available"),
            "{}",
            error.message
        );
        let fix = env.fix.as_deref().unwrap_or_default();
        assert!(fix.contains("Don't run the command again"), "{fix}");
        assert!(!fix.contains("auth login"), "{fix}");
    }

    #[test]
    fn an_empty_401_or_403_asks_for_a_login() {
        assert_eq!(
            envelope(401, "").fix.as_deref(),
            Some("Run: gddy auth login")
        );
        let forbidden = envelope(403, "");
        assert_eq!(
            forbidden.error.as_ref().map(|e| e.code.as_str()),
            Some("AUTH_REQUIRED")
        );
        assert!(
            forbidden
                .fix
                .as_deref()
                .unwrap_or_default()
                .contains("gddy auth login")
        );
    }

    #[test]
    fn another_403_keeps_the_service_message() {
        let env = envelope(403, r#"{"message":"Forbidden","details":[]}"#);
        let error = env.error.as_ref().expect("error");
        assert!(error.message.contains("Forbidden"), "{}", error.message);
    }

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

        let body = HostingClient::new(server.base_url(), "test-token")
            .get_hosting_account(ACCOUNT)
            .await
            .expect("get hosting account");

        mock.assert_async().await;
        assert_eq!(body["accountId"], ACCOUNT);
        assert_eq!(body["status"], "ACTIVE");
        assert_eq!(body["primaryDomain"], "example.com");
        assert_eq!(body["ipAddress"], "198.51.100.24");
    }

    #[tokio::test]
    async fn a_status_or_region_the_cli_does_not_know_is_kept() {
        use httpmock::prelude::*;
        use serde_json::json;

        let server = MockServer::start_async().await;
        server
            .mock_async(|when, then| {
                when.method(GET)
                    .path(format!("/v1/hosting/accounts/{ACCOUNT}"));
                then.status(200).json_body(json!({
                    "accountId": ACCOUNT, "status": "MIGRATING", "region": "OCEANIA",
                    "createdAt": "2026-04-13T07:55:22Z"
                }));
            })
            .await;

        let body = HostingClient::new(server.base_url(), "test-token")
            .get_hosting_account(ACCOUNT)
            .await
            .expect("get hosting account");

        assert_eq!(body["status"], "MIGRATING");
        assert_eq!(body["region"], "OCEANIA");
    }

    #[tokio::test]
    async fn a_bad_account_id_is_rejected_before_any_request() {
        let cli = cli();
        for (id, expected) in [("9388049", "is not an account ID"), ("", "can't be empty")] {
            let out = run_hosting(&cli, &["account", "get", "--account-id", id]).await;
            assert!(out.contains(expected), "{id:?}: {out}");
        }
    }

    #[tokio::test]
    async fn get_help_names_the_fields() {
        let help = run_hosting(&cli(), &["account", "get", "--help"]).await;
        for field in [
            "--account-id",
            "status",
            "region",
            "primary domain",
            "IP address",
        ] {
            assert!(help.contains(field), "missing {field}: {help}");
        }
    }
}

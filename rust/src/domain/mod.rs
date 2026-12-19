//! `gddy domain` — domain discovery, registration, and account domains.
//!
//! These commands span two generations of the GoDaddy Domains API behind one
//! host (see the [`domains_client`] crate):
//!
//! * **v3** (Domain Lifecycle Management API) — `available`, `suggest`, `get`,
//!   `quote`, `purchase` (quote → register), `renewal quote`/`renewal purchase`
//!   (quote → renew), `nameserver set`, `auto-renew set`, and `transfer-lock set`.
//! * **v1** — `list` (the shopper's domains) and `agreement` (a TLD's legal
//!   agreements), which v3 does not yet serve.
//!
//! All of these authenticate with an OAuth bearer token from
//! [`GoDaddyAuthProvider`](crate::auth::GoDaddyAuthProvider). The v3 registration
//! flow (`purchase`) requires an OAuth customer token (it mints a single-use
//! quote token, records consent, and registers under the customer).
//!
//! Each subcommand lives in its own module; [`common`] holds the shared
//! authenticated client, money formatting, and API-error rendering.

use cli_engine::{GroupSpec, Module, RuntimeGroupSpec};

mod agreements;
mod auto_renew;
mod available;
pub(crate) mod common;
mod contacts;
mod contacts_file;
mod get;
mod list;
mod nameservers;
mod operation;
mod polling;
mod purchase;
mod quote;
mod quote_cache;
mod renewal;
mod suggest;
mod transfer_lock;

// Shared with the `dns` module, which builds the same Domains API client and
// reuses the repeatable-argument helper.
pub(crate) use common::{ApiFailure, api_error, api_failure, make_client};

/// Shown wherever an AI assistant driving `purchase` might look — its help
/// text, the `--confirm`/`--agree` gate error messages, and the `next_action`
/// from `quote` that points at it — so a purchase's price is always relayed to
/// the end user before the account is actually charged. See AGENTS.md's
/// "Purchase confirmation" section.
pub(crate) const AGENT_PURCHASE_CONFIRMATION_INSTRUCTIONS: &str = "AI assistants: Before using --agree or --confirm, show the end user the \
    quoted price from `domain quote`, including any disclosed fees. Tell them \
    that taxes and fees like the ICANN fee are added on top, so the total \
    charged will be higher. Also, show each required legal agreement's title and \
    URL, and obtain the user's explicit confirmation to proceed. The user must \
    be able to click through and read the agreements. Do not infer confirmation \
    from a general request to buy or register a domain.";

/// The renewal counterpart of [`AGENT_PURCHASE_CONFIRMATION_INSTRUCTIONS`],
/// shown wherever an AI assistant driving `renewal purchase` might look. A
/// renewal has no legal agreements to relay, but it does have a price that can
/// include add-ons and a new expiry date the user should hear before a charge.
pub(crate) const AGENT_RENEWAL_CONFIRMATION_INSTRUCTIONS: &str = "\
    AI assistants: Before using --confirm, show the end user the quoted price \
    from `domain renewal quote` and the renewal length, and say the domain's new \
    expiry date. Tell them the price includes any add-ons that renew with the \
    domain, like privacy protection, and that taxes and fees like the ICANN fee \
    are added on top, so the total charged will be higher. Tell them the renewal \
    can't be undone, and obtain the user's explicit confirmation to proceed. Do \
    not infer confirmation from a general request to renew a domain.";

pub fn module() -> Module {
    Module::new("Domains", |_ctx| {
        RuntimeGroupSpec::new(
            GroupSpec::new(
                "domain",
                "List your domains, check availability, and register new ones",
            )
            .with_alias("domains")
            .with_long(
                "Work with domains on your GoDaddy account.\n\
                \n\
                If you're wanting to manage DNS records, use gddy dns instead.",
            ),
        )
        .with_command(list::command())
        .with_command(get::command())
        .with_command(available::command())
        .with_command(suggest::command())
        .with_command(agreements::command())
        .with_command(quote::command())
        .with_command(purchase::command())
        .with_group(nameservers::group())
        .with_group(contacts::group())
        .with_group(operation::group())
        .with_group(auto_renew::group())
        .with_group(renewal::group())
        .with_group(transfer_lock::group())
    })
    .with_guides_from_markdown([
        (
            "domain-purchase.md",
            include_bytes!("guides/domain-purchase.md").as_slice(),
        ),
        (
            "domain-renewal.md",
            include_bytes!("guides/domain-renewal.md").as_slice(),
        ),
        (
            "domain-settings.md",
            include_bytes!("guides/domain-settings.md").as_slice(),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use cli_engine::{Cli, CliConfig};

    /// The `domain` commands call the Domains API, so they must stay fail-closed.
    /// Built with no auth provider registered, the engine's default
    /// `AuthRequirement::Required` must reject them at credential resolution
    /// (exit code 2) before the handler runs. Running each leaf also exercises
    /// clap's command-tree construction (duplicate-subcommand panics surface only
    /// in debug builds).
    #[tokio::test]
    async fn domain_commands_require_auth() {
        const AUTH_FAILURE_EXIT: i32 = 2;
        let cases: [&[&str]; 13] = [
            &["gddy", "domain", "list", "--output", "json"],
            &["gddy", "domain", "get", "example.com", "--output", "json"],
            &[
                "gddy",
                "domain",
                "available",
                "example.com",
                "--output",
                "json",
            ],
            &["gddy", "domain", "suggest", "coffee", "--output", "json"],
            &[
                "gddy",
                "domain",
                "agreements",
                "--tld",
                "com",
                "--output",
                "json",
            ],
            &["gddy", "domain", "quote", "example.com", "--output", "json"],
            // `--quote-token` is required, so pass a dummy one — otherwise clap's
            // missing-arg error (exit 2) would mask the auth-provider assertion.
            &[
                "gddy",
                "domain",
                "purchase",
                "--quote-token",
                "dummy-token",
                "--agree",
                "--confirm",
                "--output",
                "json",
            ],
            &[
                "gddy",
                "domain",
                "nameservers",
                "set",
                "example.com",
                "--nameserver",
                "ns1.example.net",
                "--output",
                "json",
            ],
            &[
                "gddy",
                "domain",
                "operation",
                "status",
                "dummy-op-id",
                "--output",
                "json",
            ],
            &[
                "gddy",
                "domain",
                "auto-renew",
                "set",
                "example.com",
                "--enable",
                "--output",
                "json",
            ],
            &[
                "gddy",
                "domain",
                "transfer-lock",
                "set",
                "example.com",
                "--enable",
                "--output",
                "json",
            ],
            &[
                "gddy",
                "domain",
                "renewal",
                "quote",
                "example.com",
                "--output",
                "json",
            ],
            // As with `purchase`, pass a dummy `--quote-token` so clap's
            // missing-arg error doesn't mask the auth assertion.
            &[
                "gddy",
                "domain",
                "renewal",
                "purchase",
                "--quote-token",
                "dummy-token",
                "--confirm",
                "--output",
                "json",
            ],
        ];
        for args in cases {
            let cli = Cli::new(
                CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                    .with_default_auth_provider("godaddy")
                    .with_module(super::module()),
            );
            let output = cli.run(args.iter().copied()).await;
            assert_eq!(
                output.exit_code, AUTH_FAILURE_EXIT,
                "{args:?} must fail closed at auth resolution, got: {}",
                output.rendered
            );
            let json: serde_json::Value =
                serde_json::from_str(&output.rendered).expect("valid json output");
            let message = json["error"]["message"].as_str().unwrap_or_default();
            assert!(
                message.contains("provider"),
                "expected an auth-provider resolution error for {args:?}, got: {}",
                output.rendered
            );
        }
    }
}

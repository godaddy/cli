mod get;
mod input;

use cli_engine::{GroupSpec, RuntimeGroupSpec};

pub(super) fn group() -> RuntimeGroupSpec {
    RuntimeGroupSpec::new(
        GroupSpec::new("account", "Manage Web Hosting accounts").with_long(
            "Work with your Web Hosting accounts. A Web Hosting account is one Web \
                 Hosting plan with its primary domain. It isn't your GoDaddy account, \
                 and it isn't a virtual private server or a hosting application. Use \
                 `hosting account get` to see one account's status, region and IP \
                 address.",
        ),
    )
    .with_command(get::command())
}

#[cfg(test)]
mod tests {
    use crate::hosting::test_support::{cli, run_guide, run_hosting};

    /// The subcommand list in `hosting --help` (after "Commands:").
    fn commands_section(help: &str) -> &str {
        help.split("Commands:").nth(1).unwrap_or_default()
    }

    #[tokio::test]
    async fn account_is_visible_at_the_default_stage() {
        let cli = cli();
        let help = run_hosting(&cli, &["account", "--help"]).await;
        assert!(help.contains("Web Hosting accounts"), "{help}");
        assert!(help.contains("get"), "{help}");
        let hosting = run_hosting(&cli, &["--help"]).await;
        assert!(commands_section(&hosting).contains("account"), "{hosting}");
    }

    #[tokio::test]
    async fn the_hosting_index_introduces_accounts_once() {
        let index = run_guide(&cli(), Some("hosting")).await;
        assert_eq!(index.matches("hosting account get").count(), 1, "{index}");
    }
}

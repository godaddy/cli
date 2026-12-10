mod get;

use cli_engine::{GroupSpec, RuntimeGroupSpec, Stage};

use crate::hosting::common::WEB_FLAG;

pub(super) fn group() -> RuntimeGroupSpec {
    RuntimeGroupSpec::new(
        GroupSpec::new("web", "Manage Web Hosting accounts")
            .with_long(
                "Work with your Web Hosting accounts. A Web Hosting account is the \
                 hosting plan you bought, with its primary domain. \
                 Use `hosting web get` to see one account's status, region and IP \
                 address.",
            )
            .with_feature_flag(WEB_FLAG, Stage::Experimental),
    )
    .with_command(get::command())
}

#[cfg(test)]
mod tests {
    use cli_engine::{Cli, CliConfig, Stage};

    use crate::hosting::common::WEB_FLAG;
    use crate::hosting::test_support::{cli, run_hosting};

    pub(super) fn cli_with_web() -> Cli {
        Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_min_stage(Stage::Ga)
                .with_default_auth_provider("godaddy")
                .with_feature_override(WEB_FLAG, Stage::Ga)
                .with_module(crate::hosting::module()),
        )
    }

    /// The subcommand list in `hosting --help` (after "Commands:").
    fn commands_section(help: &str) -> &str {
        help.split("Commands:").nth(1).unwrap_or_default()
    }

    #[tokio::test]
    async fn web_is_hidden_at_the_default_stage() {
        let output = run_hosting(&cli(), &["web", "--help"]).await;
        assert!(
            !output.contains("Web Hosting accounts"),
            "web should be hidden without its flag: {output}"
        );
        let hosting = run_hosting(&cli(), &["--help"]).await;
        assert!(!commands_section(&hosting).contains("web"), "{hosting}");
    }

    #[tokio::test]
    async fn web_is_visible_with_its_flag() {
        let cli = cli_with_web();
        let help = run_hosting(&cli, &["web", "--help"]).await;
        assert!(help.contains("Web Hosting accounts"), "{help}");
        assert!(help.contains("get"), "{help}");
        let hosting = run_hosting(&cli, &["--help"]).await;
        assert!(commands_section(&hosting).contains("web"), "{hosting}");
    }
}

//! `gddy domain-connect` — create, check and submit Domain Connect templates.

use cli_engine::{GroupSpec, Module, RuntimeGroupSpec, Stage};

mod template;

const FLAG: &str = "domain-connect";
const STAGE: Stage = Stage::Experimental;

pub fn module() -> Module {
    Module::new("Domain Connect", |ctx| {
        // Registered here, not on the module, so the guide is listed only
        // when the commands it describes are.
        if ctx.middleware().flag_policy.visible(Some(FLAG), STAGE) {
            ctx.add_guides_from_markdown([(
                "domain-connect.md",
                include_bytes!("guides/domain-connect.md").as_slice(),
            )]);
        }
        RuntimeGroupSpec::new(
            GroupSpec::new("domain-connect", "Publish Domain Connect templates").with_long(
                "Publish a Domain Connect template, so customers can connect a domain to \
                 your service in one step.\n\
                 \n\
                 • template init: create a template file\n\
                 • template validate: check the file without changing anything\n\
                 • template submit: publish the template for review\n\
                 • template create: do all three in one command\n\
                 \n\
                 Run `gddy guide domain-connect` for the full walkthrough.\n\
                 \n\
                 AI assistants: read \"Help a user create a template\" in that guide before \
                 you ask the user anything.",
            ),
        )
        .with_group(template::group())
    })
    .with_feature_flag(FLAG, STAGE)
}

#[cfg(test)]
mod tests {
    use cli_engine::{Cli, CliConfig, Stage};

    fn cli(min_stage: Stage) -> Cli {
        Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_min_stage(min_stage)
                .with_modules(crate::all_modules()),
        )
    }

    #[tokio::test]
    async fn the_commands_and_the_guide_are_hidden_until_the_stage_allows_them() {
        let hidden = cli(Stage::Ga);
        let help = hidden.run(["gddy", "domain-connect", "--help"]).await;
        assert_ne!(help.exit_code, 0, "{}", help.rendered);
        let guides = hidden.run(["gddy", "guide"]).await;
        assert!(
            !guides.rendered.contains("domain-connect"),
            "{}",
            guides.rendered
        );

        let revealed = cli(Stage::Experimental);
        for command in ["init", "validate", "submit", "create"] {
            let help = revealed
                .run(["gddy", "domain-connect", "template", command, "--help"])
                .await;
            assert_eq!(help.exit_code, 0, "{command}: {}", help.rendered);
        }
        let plural = revealed
            .run(["gddy", "domain-connect", "templates", "validate", "--help"])
            .await;
        assert_eq!(plural.exit_code, 0, "{}", plural.rendered);
        let guide = revealed.run(["gddy", "guide", "domain-connect"]).await;
        assert_eq!(guide.exit_code, 0, "{}", guide.rendered);
        assert!(
            guide.rendered.contains("template submit"),
            "{}",
            guide.rendered
        );
    }

    #[tokio::test]
    async fn help_sends_assistants_to_the_guide_section_written_for_them() {
        // The help names the section by its heading, so the two cannot drift.
        const SECTION: &str = "Help a user create a template";
        let guide = include_str!("guides/domain-connect.md");
        assert!(
            guide.contains(&format!("\n## {SECTION}\n")),
            "the guide has no section named {SECTION:?}"
        );
        // The guide sends an assistant there before its first command.
        let pointer = guide.find("AI assistants: go to the").expect("pointer");
        let first_section = guide.find("\n## ").expect("a section");
        assert!(pointer < first_section, "the pointer comes too late");

        let cli = cli(Stage::Experimental);
        for command in [
            vec!["gddy", "domain-connect", "--help"],
            vec!["gddy", "domain-connect", "template", "init", "--help"],
            vec!["gddy", "domain-connect", "template", "create", "--help"],
        ] {
            let help = cli.run(command.clone()).await;
            assert_eq!(help.exit_code, 0, "{command:?}: {}", help.rendered);
            // Help is wrapped to the terminal's width, which can split the name.
            let text = help
                .rendered
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            assert!(text.contains(SECTION), "{command:?}: {text}");
            assert!(text.contains("AI assistants:"), "{command:?}: {text}");
        }
    }

    #[tokio::test]
    async fn init_writes_nothing_and_needs_no_sign_in_under_dry_run() {
        let output = cli(Stage::Experimental)
            .run([
                "gddy",
                "domain-connect",
                "template",
                "init",
                "--non-interactive",
                "--provider-id",
                "dry-run-check.example",
                "--provider-name",
                "Acme",
                "--service-id",
                "svc",
                "--service-name",
                "Svc",
                "--add-a",
                "value=192.0.2.1",
                "--dry-run",
                "--output",
                "json",
            ])
            .await;

        assert_eq!(output.exit_code, 0, "{}", output.rendered);
        let payload: serde_json::Value =
            serde_json::from_str(&output.rendered).expect("json envelope");
        assert_eq!(payload["data"]["action"], "would create");
        assert_eq!(
            payload["data"]["template"]["syncPubKeyDomain"],
            "secureserver.net"
        );
        assert_eq!(
            payload["data"]["template"]["records"][0]["pointsTo"],
            "192.0.2.1"
        );
        assert!(!std::path::Path::new("dry-run-check.example.svc.json").exists());
    }

    fn scripted_cli(prompter: std::sync::Arc<cli_engine::prompt::ScriptedPrompter>) -> Cli {
        Cli::new(
            CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
                .with_min_stage(Stage::Experimental)
                .with_prompter(prompter)
                .with_modules(crate::all_modules()),
        )
    }

    fn init_args<'a>(extra: &[&'a str]) -> Vec<&'a str> {
        let mut args = vec![
            "gddy",
            "domain-connect",
            "template",
            "init",
            "--dry-run",
            "--output",
            "json",
        ];
        args.extend_from_slice(extra);
        args
    }

    #[tokio::test]
    async fn init_asks_only_for_what_the_flags_leave_out() {
        use cli_engine::prompt::{Answer, ScriptedPrompter};

        // Provider ID and service ID come from flags, so only the two names
        // are asked, then one A record (type, host, address, TTL), then no
        // more. Nothing optional is asked: no description, signing key
        // domain, group ID or essential.
        let prompter = std::sync::Arc::new(ScriptedPrompter::new([
            Answer::text("Acme Corp"),
            Answer::text("Acme Email"),
            Answer::Select(0),
            Answer::text("www"),
            Answer::text("192.0.2.1"),
            Answer::text(""),
            Answer::Confirm(false),
        ]));
        let output = scripted_cli(std::sync::Arc::clone(&prompter))
            .run(init_args(&[
                "--interactive",
                "--provider-id",
                "prompted.example",
                "--service-id",
                "svc",
            ]))
            .await;

        assert_eq!(output.exit_code, 0, "{}", output.rendered);
        let payload: serde_json::Value = serde_json::from_str(&output.rendered).expect("json");
        assert_eq!(payload["data"]["providerId"], "prompted.example");
        assert_eq!(payload["data"]["template"]["providerName"], "Acme Corp");
        assert_eq!(
            payload["data"]["template"]["syncPubKeyDomain"],
            "secureserver.net"
        );
        assert!(
            payload["data"]["template"].get("description").is_none(),
            "{}",
            payload["data"]["template"]
        );
        assert_eq!(
            payload["data"]["template"]["records"][0]["pointsTo"],
            "192.0.2.1"
        );
        assert_eq!(prompter.remaining(), 0);
        let asked = prompter.transcript().join("\n");
        assert!(!asked.contains("Provider ID"), "{asked}");
        assert!(!asked.contains("Service ID"), "{asked}");
        for unasked in ["optional", "signing key", "Group ID", "Essential"] {
            assert!(!asked.contains(unasked), "asked for {unasked}: {asked}");
        }
    }

    #[tokio::test]
    async fn init_asks_for_the_four_details_in_plain_words() {
        use cli_engine::prompt::{Answer, ScriptedPrompter};

        // No flag is given, so all four are asked. The first answer to the
        // domain name and to the label is one the command turns down, so
        // each of those is asked twice. Then comes one A record, which is
        // asked for without a yes/no first, and no more after it.
        let prompter = std::sync::Arc::new(ScriptedPrompter::new([
            Answer::text("Acme"),
            Answer::text("plain-words.example"),
            Answer::text("Acme Corp"),
            Answer::text("Bad Id"),
            Answer::text("email"),
            Answer::text("Acme Email"),
            Answer::Select(0),
            Answer::text(""),
            Answer::text("192.0.2.1"),
            Answer::text(""),
            Answer::Confirm(false),
        ]));
        let output = scripted_cli(std::sync::Arc::clone(&prompter))
            .run(init_args(&["--interactive"]))
            .await;

        assert_eq!(output.exit_code, 0, "{}", output.rendered);
        let payload: serde_json::Value = serde_json::from_str(&output.rendered).expect("json");
        assert_eq!(payload["data"]["providerId"], "plain-words.example");
        assert_eq!(payload["data"]["template"]["providerName"], "Acme Corp");
        assert_eq!(payload["data"]["serviceId"], "email");
        assert_eq!(payload["data"]["template"]["serviceName"], "Acme Email");

        let transcript = prompter.transcript();
        let (rejected, asked): (Vec<&str>, Vec<&str>) = transcript
            .iter()
            .map(String::as_str)
            .partition(|line| line.starts_with("  rejected:"));
        assert_eq!(
            asked,
            [
                "Your company's domain name, for example acme.com:",
                "Your company's domain name, for example acme.com:",
                "Your company's name as customers see it, for example \"Acme Corp\":",
                "A short label for the service you offer, for example email or managed-wordpress:",
                "A short label for the service you offer, for example email or managed-wordpress:",
                "That service's name as customers see it, for example \"Acme Email\":",
                "Record type",
                "Host (@ is the root of the domain)",
                "IPv4 address, or a variable such as %ip%",
                "TTL in seconds",
                "Add another DNS record?",
            ]
        );
        assert_eq!(
            payload["data"]["template"]["records"][0]["pointsTo"],
            "192.0.2.1"
        );
        assert_eq!(rejected.len(), 2, "{transcript:?}");
        assert!(
            rejected[0].contains("'Acme' isn't a lowercase domain name. Enter one such as"),
            "{}",
            rejected[0]
        );
        assert!(
            rejected[1].contains("'Bad Id' can't be used as the label."),
            "{}",
            rejected[1]
        );
        // Neither a question nor an explanation uses a template field's name.
        for line in &transcript {
            for term in ["Provider ID", "Service ID", "identifier"] {
                assert!(!line.contains(term), "{term:?} in {line:?}");
            }
        }
    }

    #[tokio::test]
    async fn init_without_prompts_and_without_flags_fails_with_a_fix() {
        use cli_engine::prompt::{Answer, ScriptedPrompter};

        let prompter = std::sync::Arc::new(ScriptedPrompter::new([Answer::text("unused")]));
        let output = scripted_cli(std::sync::Arc::clone(&prompter))
            .run(init_args(&["--non-interactive"]))
            .await;

        assert_ne!(output.exit_code, 0, "{}", output.rendered);
        assert!(
            output.rendered.contains("--provider-id"),
            "{}",
            output.rendered
        );
        assert_eq!(prompter.remaining(), 1, "no prompt may be asked");
    }

    #[tokio::test]
    async fn init_writes_the_signing_key_domain_a_flag_names() {
        let output = cli(Stage::Experimental)
            .run(init_args(&[
                "--non-interactive",
                "--provider-id",
                "own-key.example",
                "--provider-name",
                "Acme",
                "--service-id",
                "svc",
                "--service-name",
                "Svc",
                "--sync-pub-key-domain",
                "keys.own-key.example",
            ]))
            .await;

        assert_eq!(output.exit_code, 0, "{}", output.rendered);
        let payload: serde_json::Value = serde_json::from_str(&output.rendered).expect("json");
        assert_eq!(
            payload["data"]["template"]["syncPubKeyDomain"],
            "keys.own-key.example"
        );
    }

    #[tokio::test]
    async fn init_warns_when_it_leaves_a_group_id_out_of_a_one_record_template() {
        let output = cli(Stage::Experimental)
            .run(init_args(&[
                "--non-interactive",
                "--provider-id",
                "one-record.example",
                "--provider-name",
                "Acme",
                "--service-id",
                "svc",
                "--service-name",
                "Svc",
                "--add-a",
                "value=192.0.2.1",
                "--group-id",
                "web",
            ]))
            .await;

        assert_eq!(output.exit_code, 0, "{}", output.rendered);
        let payload: serde_json::Value = serde_json::from_str(&output.rendered).expect("json");
        let record = &payload["data"]["template"]["records"][0];
        assert_eq!(record["pointsTo"], "192.0.2.1");
        assert!(record.get("groupId").is_none(), "{record}");
        let warnings = payload["warnings"].as_array().expect("warnings");
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(
            warnings[0]
                .as_str()
                .is_some_and(|warning| warning.contains("group ID was left out")),
            "{warnings:?}"
        );
    }

    fn create_args<'a>(extra: &[&'a str]) -> Vec<&'a str> {
        let mut args = vec![
            "gddy",
            "domain-connect",
            "template",
            "create",
            "--provider-id",
            "create-check.example",
            "--provider-name",
            "Acme",
            "--service-id",
            "svc",
            "--service-name",
            "Svc",
            "--add-a",
            "value=192.0.2.1",
        ];
        args.extend_from_slice(extra);
        args
    }

    /// Stands in for a signed-in user, so a test reaches a command's handler.
    #[derive(Debug)]
    struct SignedIn;

    #[async_trait::async_trait]
    impl cli_engine::AuthProvider for SignedIn {
        fn name(&self) -> &str {
            "godaddy"
        }

        async fn get_credential(
            &self,
            env: &str,
            _command: &str,
            _tier: &str,
        ) -> cli_engine::Result<cli_engine::Credential> {
            self.status(env).await
        }

        async fn status(&self, env: &str) -> cli_engine::Result<cli_engine::Credential> {
            Ok(cli_engine::Credential {
                token: "test-token".to_owned(),
                env: env.to_owned(),
                ..Default::default()
            })
        }

        async fn logout(&self, _env: &str) -> cli_engine::Result<()> {
            Ok(())
        }

        async fn list_environments(&self) -> cli_engine::Result<Vec<String>> {
            Ok(Vec::new())
        }
    }

    /// The CLI with a signed-in user and, when given, scripted answers.
    fn signed_in_cli(
        prompter: Option<std::sync::Arc<cli_engine::prompt::ScriptedPrompter>>,
    ) -> Cli {
        let config = CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
            .with_min_stage(Stage::Experimental)
            .with_default_auth_provider("godaddy")
            .with_auth_provider(std::sync::Arc::new(SignedIn))
            // The handler picks its API address from the selected environment.
            .with_environments(std::sync::Arc::clone(crate::environments::instance()))
            .with_modules(crate::all_modules());
        Cli::new(match prompter {
            Some(prompter) => config.with_prompter(prompter),
            None => config,
        })
    }

    #[tokio::test]
    async fn create_without_confirm_and_without_a_terminal_submits_nothing() {
        // The handler stops before it writes the file or sends a request.
        let output = signed_in_cli(None)
            .run(create_args(&["--non-interactive", "--output", "json"]))
            .await;

        assert_ne!(output.exit_code, 0, "{}", output.rendered);
        let payload: serde_json::Value = serde_json::from_str(&output.rendered).expect("json");
        assert_eq!(payload["error"]["code"], "VALIDATION_ERROR", "{payload}");
        let message = payload["error"]["message"].as_str().unwrap_or_default();
        assert!(message.contains("public pull request"), "{message}");
        // An assistant reading the JSON is told to ask the user first.
        assert!(message.contains("AI assistants:"), "{message}");
        assert!(
            payload["fix"]
                .as_str()
                .is_some_and(|fix| fix.contains("--confirm")),
            "{payload}"
        );
        assert!(!std::path::Path::new("create-check.example.svc.json").exists());
    }

    #[tokio::test]
    async fn create_asks_nothing_of_a_user_who_is_not_signed_in() {
        use cli_engine::prompt::{Answer, ScriptedPrompter};

        // No one is signed in here, so the run ends before the handler. The
        // record flag is left out, so records would be asked for next.
        let prompter = std::sync::Arc::new(ScriptedPrompter::new([Answer::Confirm(true)]));
        let mut args = create_args(&["--interactive", "--output", "json"]);
        args.retain(|arg| !matches!(*arg, "--add-a" | "value=192.0.2.1"));
        let output = scripted_cli(std::sync::Arc::clone(&prompter))
            .run(args)
            .await;

        assert_ne!(output.exit_code, 0, "{}", output.rendered);
        assert_eq!(prompter.remaining(), 1, "{:?}", prompter.transcript());
        assert!(prompter.transcript().is_empty());
        assert!(!std::path::Path::new("create-check.example.svc.json").exists());
    }

    #[tokio::test]
    async fn cancelling_create_while_adding_records_writes_and_submits_nothing() {
        use cli_engine::prompt::{Answer, ScriptedPrompter};

        // Signed in, in a terminal, with no record flag: the first question
        // is the first record's type, and the user cancels there.
        let prompter = std::sync::Arc::new(ScriptedPrompter::new([Answer::Cancel]));
        let mut args = create_args(&["--interactive", "--output", "json"]);
        args.retain(|arg| !matches!(*arg, "--add-a" | "value=192.0.2.1"));
        let output = signed_in_cli(Some(std::sync::Arc::clone(&prompter)))
            .run(args)
            .await;

        assert_eq!(output.exit_code, 130, "{}", output.rendered);
        assert_eq!(prompter.transcript(), ["Record type"]);
        assert!(!std::path::Path::new("create-check.example.svc.json").exists());
    }

    #[tokio::test]
    async fn init_leaves_out_a_later_record_cancelled_part_way() {
        use cli_engine::prompt::{Answer, ScriptedPrompter};

        // One A record, yes to another, an MX record given up at its mail
        // server, then no more. The run succeeds with the A record alone.
        let prompter = std::sync::Arc::new(ScriptedPrompter::new([
            Answer::Select(0),
            Answer::text("www"),
            Answer::text("192.0.2.1"),
            Answer::text(""),
            Answer::Confirm(true),
            Answer::Select(4),
            Answer::text(""),
            Answer::Cancel,
            Answer::Confirm(false),
        ]));
        let output = scripted_cli(std::sync::Arc::clone(&prompter))
            .run(init_args(&[
                "--interactive",
                "--provider-id",
                "left-out.example",
                "--provider-name",
                "Acme",
                "--service-id",
                "svc",
                "--service-name",
                "Svc",
            ]))
            .await;

        assert_eq!(output.exit_code, 0, "{}", output.rendered);
        let payload: serde_json::Value = serde_json::from_str(&output.rendered).expect("json");
        let records = payload["data"]["template"]["records"]
            .as_array()
            .expect("records");
        assert_eq!(records.len(), 1, "{records:?}");
        assert_eq!(records[0]["type"], "A");
        assert_eq!(records[0]["host"], "www");
        assert_eq!(prompter.remaining(), 0);
    }

    #[tokio::test]
    async fn cancelling_init_exits_130_and_writes_nothing() {
        use cli_engine::prompt::{Answer, ScriptedPrompter};

        let prompter = std::sync::Arc::new(ScriptedPrompter::new([Answer::Cancel]));
        let output = scripted_cli(prompter)
            .run(init_args(&["--interactive"]))
            .await;

        assert_eq!(output.exit_code, 130, "{}", output.rendered);
    }

    #[tokio::test]
    async fn init_no_longer_has_its_own_no_interactive_flag() {
        let help = cli(Stage::Experimental)
            .run(["gddy", "domain-connect", "template", "init", "--help"])
            .await;
        assert_eq!(help.exit_code, 0, "{}", help.rendered);
        assert!(
            !help.rendered.contains("--no-interactive"),
            "{}",
            help.rendered
        );
        assert!(
            help.rendered.contains("Interactive by default"),
            "{}",
            help.rendered
        );
    }
}

use cli_engine::{Cli, CliConfig};

use super::{ReleaseArgs, manifest_path};

#[test]
fn command_accepts_version_and_manifest_flags() {
    super::command()
        .spec
        .clap_command()
        .try_get_matches_from([
            "release",
            "--application-id",
            "app-123",
            "--version",
            "1.2.3",
            "--config",
            "./godaddy.toml",
        ])
        .expect("release flags should be accepted");
}

#[test]
fn explicit_manifest_does_not_depend_on_selected_environment() {
    let config = tempfile::tempdir().expect("temporary manifest directory");
    let path = config.path().join("custom.toml");
    let args = ReleaseArgs {
        application_id: "app-123".to_owned(),
        version: "1.2.3".to_owned(),
        description: None,
        config: Some(path.clone()),
    };
    assert_eq!(manifest_path(&args, "dev").expect("explicit path"), path);
}

#[tokio::test]
async fn help_describes_the_complete_preview() {
    let cli = Cli::new(
        CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
            .with_module(crate::platform::module()),
    );
    let help = cli
        .run(["gddy", "platform", "app", "release", "--help"])
        .await;
    assert_eq!(help.exit_code, 0, "{}", help.rendered);
    let text = help
        .rendered
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(text.contains("--config"), "{text}");
    assert!(text.contains("--dry-run --output json"), "{text}");
    assert!(text.contains("does not check whether"), "{text}");
    for field in [
        "planVersion",
        "manifestPath",
        "input",
        "bindings",
        "validation",
        "warnings",
    ] {
        assert!(text.contains(field), "help omits {field}: {text}");
    }
}

#[tokio::test]
async fn submission_still_requires_authentication_after_local_preparation() {
    let directory = tempfile::tempdir().expect("temporary application");
    let manifest = directory.path().join("godaddy.toml");
    std::fs::write(
        &manifest,
        r#"name = "auth-test"
client_id = "00000000-0000-4000-8000-000000000001"
version = "1.0.0"
url = "https://example.com"
proxy_url = "https://example.com"
authorization_scopes = ["openid"]
"#,
    )
    .expect("valid manifest");
    // An unregistered provider fails immediately instead of starting a browser
    // flow. This runs the real submitting handler through credential resolution.
    let cli = Cli::new(
        CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
            .with_default_auth_provider("godaddy")
            .with_module(crate::platform::module()),
    );
    let output = cli
        .run([
            "gddy",
            "platform",
            "app",
            "release",
            "--application-id",
            "app-123",
            "--version",
            "1.2.3",
            "--config",
            manifest.to_str().expect("manifest path"),
            "--output",
            "json",
        ])
        .await;
    assert_eq!(output.exit_code, 2, "{}", output.rendered);
}

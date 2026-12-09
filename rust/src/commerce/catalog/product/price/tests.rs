//! The price commands run through the whole command tree and rendered as a person
//! reads them: what the engine does before and after the handler matters, since
//! its own answer to a `--dry-run` is "would execute" with no handler run.

use std::sync::Arc;

use cli_engine::{Cli, CliConfig, Stage};
use serde_json::{Value, from_str, json};

use crate::{
    auth::GoDaddyAuthProvider,
    commerce::module,
    environments::{
        self,
        test_support::{ENV_LOCK, EnvGuard},
    },
};

const VARIANT_ID: &str = "0c3b1a52-77de-4c0e-8f6b-1d2a9e4f5b60";
const STORE: &str = "6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b";

fn test_cli() -> Cli {
    Cli::new(
        CliConfig::new("gddy", "GoDaddy developer CLI", "gddy")
            .with_min_stage(Stage::Beta)
            .with_default_auth_provider("godaddy")
            .with_auth_provider(Arc::new(GoDaddyAuthProvider::new()))
            .with_environments(Arc::clone(environments::instance()))
            .with_startup_args(Vec::<&str>::new())
            .with_module(module()),
    )
}

/// Runs `gddy commerce catalog product price <args>` and returns the exit code and
/// what was printed.
async fn run(args: &[&str]) -> (i32, String) {
    let mut argv = vec!["gddy", "commerce", "catalog", "product", "price"];
    argv.extend_from_slice(args);
    let output = test_cli().run(argv).await;
    (output.exit_code, output.rendered)
}

fn json_of(text: &str) -> Value {
    from_str(text).unwrap_or_else(|_| json!({ "unparsed": text }))
}

/// What the command checks itself is refused, in a preview as in a real run, since
/// the engine's own answer to a `--dry-run` would have let each of these through.
#[tokio::test]
async fn a_preview_refuses_what_the_real_run_would_refuse() {
    let _lock = ENV_LOCK.lock().await;
    let _pat = EnvGuard::set("GDDY_PAT", "gd_pat_test_12345678");
    let _store = EnvGuard::set("GDDY_STORE_ID", STORE);
    let cases: [(&str, &[&str]); 5] = [
        (
            "a malformed variant",
            &["set", "not-a-uuid", "19.99", "--currency", "USD"],
        ),
        (
            "too many decimals",
            &["set", VARIANT_ID, "19.999", "--currency", "USD"],
        ),
        (
            "a compare-at below the price",
            &[
                "set",
                VARIANT_ID,
                "19.99",
                "--currency",
                "USD",
                "--compare-at",
                "15",
            ],
        ),
        ("a malformed variant on remove", &["remove", "not-a-uuid"]),
        (
            "a negative amount",
            &["set", VARIANT_ID, "-5", "--currency", "USD"],
        ),
    ];

    for (what, command) in cases {
        for dry_run in [false, true] {
            let mut args = command.to_vec();
            if dry_run {
                args.push("--dry-run");
            }
            args.extend(["--output", "json"]);

            let (exit, text) = run(&args).await;

            let json = json_of(&text);
            assert_ne!(exit, 0, "{what} dry_run={dry_run}: {text}");
            assert_eq!(
                json["error"]["code"], "VALIDATION_ERROR",
                "{what} dry_run={dry_run}: {text}"
            );
            assert!(json["data"].is_null(), "{what} claimed success: {text}");
        }
    }
}

/// A currency that is not one, a missing currency, and both a compare-at price and
/// a request to clear it are refused when the arguments are parsed.
#[tokio::test]
async fn arguments_that_cannot_work_are_refused_at_parsing() {
    let _lock = ENV_LOCK.lock().await;
    let _pat = EnvGuard::set("GDDY_PAT", "gd_pat_test_12345678");
    let _store = EnvGuard::set("GDDY_STORE_ID", STORE);
    let cases: [(&str, &[&str], &str); 4] = [
        (
            "an unknown currency",
            &["set", VARIANT_ID, "19.99", "--currency", "ZZZ"],
            "ISO 4217",
        ),
        (
            "a currency with no minor unit",
            &["set", VARIANT_ID, "19.99", "--currency", "XAU"],
            "no minor unit",
        ),
        (
            "no currency",
            &["set", VARIANT_ID, "19.99"],
            "required arguments were not provided",
        ),
        (
            "a compare-at price and a request to clear it",
            &[
                "set",
                VARIANT_ID,
                "19.99",
                "--currency",
                "USD",
                "--compare-at",
                "25",
                "--clear-compare-at",
            ],
            "cannot be used with",
        ),
    ];

    for (what, command, wanted) in cases {
        let (exit, text) = run(command).await;

        assert_ne!(exit, 0, "{what}: {text}");
        assert!(text.contains(wanted), "{what}: {text}");
    }
}

/// The commands are there, with the right words in their help.
#[tokio::test]
async fn the_price_commands_are_listed() {
    let (exit, text) = run(&["--help"]).await;

    assert_eq!(exit, 0, "{text}");
    for name in ["set", "remove"] {
        assert!(text.contains(name), "{name} missing: {text}");
    }
    let (exit, text) = run(&["set", "--help"]).await;
    assert_eq!(exit, 0, "{text}");
    assert!(text.contains("--compare-at") && text.contains("--clear-compare-at"));
}

//! The variant commands that change something, run through the whole command tree
//! and rendered as a person reads them: what the engine does before and after the
//! handler matters, since its own answer to a `--dry-run` is "would execute" with
//! no handler run, and its view of a result decides what a person sees.

use std::sync::Arc;

use cli_engine::{Cli, CliConfig, Stage, preview_human_view};
use serde_json::{Value, from_str, json};

use super::{archive, create, result::change_columns, update};
use crate::{
    auth::GoDaddyAuthProvider,
    commerce::module,
    environments::{
        self,
        test_support::{ENV_LOCK, EnvGuard},
    },
};

const PRODUCT_ID: &str = "11111111-2222-4333-8444-555555555555";
const VARIANT_ID: &str = "0c3b1a52-77de-4c0e-8f6b-1d2a9e4f5b60";
const STORE: &str = "6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b";

/// The commerce commands as the binary builds them, with its own sign-in and a
/// token supplied the way a script supplies one.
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

/// Runs `gddy commerce catalog product variant <args>` and returns the exit code
/// and what was printed.
async fn run(args: &[&str]) -> (i32, String) {
    let mut argv = vec!["gddy", "commerce", "catalog", "product", "variant"];
    argv.extend_from_slice(args);
    let output = test_cli().run(argv).await;
    (output.exit_code, output.rendered)
}

fn json_of(text: &str) -> Value {
    from_str(text).unwrap_or_else(|_| json!({ "unparsed": text }))
}

/// A preview has to fail where the real run would. These stop at the command's own
/// checks, which come before anything is requested, so the engine's generic "would
/// execute" answer would have let every one of them through.
#[tokio::test]
async fn a_preview_refuses_what_the_real_run_would_refuse() {
    let _lock = ENV_LOCK.lock().await;
    let _pat = EnvGuard::set("GDDY_PAT", "gd_pat_test_12345678");
    let _store = EnvGuard::set("GDDY_STORE_ID", STORE);
    let cases: [(&str, &[&str]); 5] = [
        (
            "create with a malformed product",
            &["create", "not-a-uuid", "--name", "x"],
        ),
        (
            "update with a malformed id",
            &["update", "not-a-uuid", "--name", "x"],
        ),
        ("update with nothing to change", &["update", VARIANT_ID]),
        ("archive with a malformed id", &["archive", "not-a-uuid"]),
        ("get with a malformed id", &["get", "not-a-uuid"]),
    ];

    for (what, command) in cases {
        for dry_run in [false, true] {
            let mut args = command.to_vec();
            if dry_run && !what.starts_with("get") {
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

/// Values the API would refuse are refused when arguments are parsed, in a preview
/// as in a real run, before a token or a store is looked at.
#[tokio::test]
async fn a_value_the_api_would_refuse_is_refused_at_parsing_in_both_modes() {
    let cases: [(&str, &[&str], &str); 6] = [
        (
            "a code with a space",
            &["create", PRODUCT_ID, "--name", "x", "--code", "has space"],
            "is not a valid code",
        ),
        (
            "an upper-case handle",
            &["create", PRODUCT_ID, "--name", "x", "--handle", "Bad Name"],
            "is not a valid handle",
        ),
        (
            "an unknown unit",
            &[
                "create",
                PRODUCT_ID,
                "--name",
                "x",
                "--weight",
                "1",
                "--weight-unit",
                "stone",
            ],
            "is not a unit of weight",
        ),
        (
            "a weight with no unit",
            &["create", PRODUCT_ID, "--name", "x", "--weight", "1"],
            "required arguments were not provided",
        ),
        (
            "a unit with no weight",
            &["create", PRODUCT_ID, "--name", "x", "--weight-unit", "kg"],
            "required arguments were not provided",
        ),
        (
            "archived as a status",
            &["update", VARIANT_ID, "--status", "archived"],
            "variant archive",
        ),
    ];

    for (what, command, wanted) in cases {
        for dry_run in [false, true] {
            let mut args = command.to_vec();
            if dry_run {
                args.push("--dry-run");
            }

            let (exit, text) = run(&args).await;

            assert_ne!(exit, 0, "{what} dry_run={dry_run}: {text}");
            assert!(
                text.contains(wanted),
                "{what} dry_run={dry_run} should say {wanted:?}: {text}"
            );
        }
    }
}

/// A preview as a person reads it, through the whole command tree. `create` makes
/// no request that needs the API until it reads the product, so this stops at a
/// refusal that comes first and checks only that the view registered on the
/// command is the one that renders a change.
#[test]
fn every_command_registers_the_shared_view_and_schema() {
    let expected: Vec<String> = change_columns().iter().map(|c| c.field.clone()).collect();

    for command in [create::command(), update::command(), archive::command()] {
        let name = command.spec.name.clone();
        let meta = command.spec.metadata();
        let fields: Vec<String> = command
            .spec
            .view_columns
            .iter()
            .map(|c| c.field.clone())
            .collect();

        assert_eq!(fields, expected, "{name}");
        assert!(meta.handles_dry_run && meta.dry_run_prompt, "{name}");
    }
}

fn rendered(data: Value) -> String {
    preview_human_view(data, &change_columns())
}

#[test]
fn a_preview_shows_what_would_happen_and_to_which_variant() {
    let text = rendered(json!({
        "action": "dry-run: would update variant",
        "variantId": VARIANT_ID,
        "changes": { "name": "New", "handle": "new-1", "status": "ACTIVE", "weight": "0.5", "weightUnit": "KG",
                     "ships": "false", "code": "TEE-L" }
    }));

    for wanted in [
        "Action: dry-run: would update variant",
        &format!("Variant: {VARIANT_ID}"),
        "New name: New",
        "New handle: new-1",
        "New code: TEE-L",
        "New status: ACTIVE",
        "New weight: 0.5",
        "New unit: KG",
        "Ships: false",
    ] {
        assert!(text.contains(wanted), "{wanted} missing: {text}");
    }
}

/// A preview has none of a variant's own fields, and printed none of their
/// headings with nothing after them.
#[test]
fn a_preview_does_not_print_a_variants_empty_headings() {
    let text = rendered(json!({
        "action": "dry-run: would create variant",
        "changes": { "name": "New" }
    }));

    for heading in ["ID:", "Code:", "Weight:", "Created:", "Handle:", "Product:"] {
        assert!(!text.contains(heading), "{heading} shown: {text}");
    }
    assert!(text.contains("New name: New"), "{text}");
}

/// A detail being emptied is hidden with the other empty values, so the preview
/// lists it by name, beside other changes and when it is the only one.
#[test]
fn a_description_being_cleared_is_shown_beside_other_changes_and_alone() {
    let mixed = rendered(json!({
        "action": "dry-run: would update variant",
        "variantId": VARIANT_ID,
        "changes": { "name": "New", "description": "" },
        "clears": ["description"]
    }));
    assert!(mixed.contains("Clears: description"), "{mixed}");
    assert!(mixed.contains("New name: New"), "{mixed}");

    let alone = rendered(json!({
        "action": "dry-run: would update variant",
        "variantId": VARIANT_ID,
        "changes": { "description": "" },
        "clears": ["description"]
    }));
    assert!(alone.contains("Clears: description"), "{alone}");
    for blank in ["New name", "New code", "New description", "New status"] {
        assert!(!alone.contains(blank), "{blank} shown empty: {alone}");
    }
}

/// A change that was made is a variant, shown as `get` shows one, and none of a
/// preview's headings are printed above it.
#[test]
fn a_change_that_was_made_is_shown_as_the_variant() {
    let text = rendered(json!({
        "id": VARIANT_ID, "code": "TEE-M", "name": "Medium", "handle": "medium",
        "status": "ACTIVE", "weight": 0.25, "unitOfWeight": "KG", "ships": true,
        "productId": PRODUCT_ID,
        "createdAt": "2026-01-01T00:00:00Z", "updatedAt": "2026-01-02T00:00:00Z"
    }));

    for wanted in [
        &format!("ID: {VARIANT_ID}"),
        "Code: TEE-M",
        "Name: Medium",
        "Weight: 0.25",
        "Unit: KG",
        "Ships: yes",
        &format!("Product: {PRODUCT_ID}"),
    ] {
        assert!(text.contains(wanted), "{wanted} missing: {text}");
    }
    for heading in ["Action:", "Variant:", "Clears:", "New name"] {
        assert!(!text.contains(heading), "{heading} shown: {text}");
    }
}

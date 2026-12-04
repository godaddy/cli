use super::selector::{expand, validate_login_args, wildcard_matches};
use super::*;

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|s| (*s).to_owned()).collect()
}

fn expanded(values: &[&str]) -> Vec<String> {
    expand(&strings(values)).expect("expands")
}

fn message(values: &[&str]) -> String {
    expand(&strings(values))
        .expect_err("is refused")
        .to_string()
}

// The cases below carry over from the exact-scope validation that selector
// expansion replaced, so the same behavior stays pinned.

#[test]
fn nothing_requested_expands_to_nothing() {
    assert!(expanded(&[]).is_empty());
}

#[test]
fn exact_scopes_pass_through_in_order() {
    assert_eq!(
        expanded(&[HOSTING_APPLICATION_READ, DOMAINS_READ]),
        vec![HOSTING_APPLICATION_READ, DOMAINS_READ]
    );
}

#[test]
fn every_directive_scope_is_accepted() {
    for scope in DIRECTIVES {
        assert_eq!(expanded(&[scope]), vec![*scope], "directive {scope:?}");
    }
}

#[test]
fn an_unregistered_scope_is_refused_by_name() {
    assert_eq!(
        message(&["domains.domain:write"]),
        "unsupported OAuth scope(s) requested: domains.domain:write"
    );
}

#[test]
fn every_unknown_entry_is_reported_and_known_ones_are_not() {
    let message = message(&[DOMAINS_READ, "bogus:scope", "another:bogus"]);
    assert!(message.contains("bogus:scope"));
    assert!(message.contains("another:bogus"));
    assert!(!message.contains(DOMAINS_READ));
}

#[test]
fn a_repeated_unknown_entry_is_reported_once() {
    assert_eq!(
        message(&["bogus:scope", "bogus:scope"]),
        "unsupported OAuth scope(s) requested: bogus:scope"
    );
}

// Selectors.

#[test]
fn default_is_exactly_the_login_request() {
    assert_eq!(expanded(&["default"]), DEFAULT_OAUTH_SCOPES);
}

#[test]
fn all_is_every_permission_scope_and_no_directive() {
    let all = expanded(&["all"]);
    assert_eq!(all, ALL);
    assert!(
        all.contains(&DOMAINS_CREATE.to_owned()),
        "step-up scopes are included"
    );
    assert!(
        DIRECTIVES
            .iter()
            .all(|directive| !all.contains(&(*directive).to_owned()))
    );
}

#[test]
fn an_action_selects_every_scope_ending_in_it() {
    let read = expanded(&["read"]);
    assert!(read.contains(&DOMAINS_READ.to_owned()));
    assert!(
        read.contains(&SHOPPING_ORDER_READ.to_owned()),
        "step-up scopes count too"
    );
    assert!(
        read.iter().all(|scope| scope.ends_with(":read")),
        "{read:?}"
    );
    let expected = ALL.iter().filter(|scope| scope.ends_with(":read")).count();
    assert_eq!(read.len(), expected);
}

#[test]
fn an_action_that_no_scope_has_is_refused() {
    assert_eq!(
        message(&["frobnicate"]),
        "unsupported OAuth scope(s) requested: frobnicate"
    );
}

#[test]
fn a_prefix_wildcard_selects_a_whole_resource_family() {
    let shopping = expanded(&["shopping.*"]);
    assert!(!shopping.is_empty());
    assert!(
        shopping.iter().all(|scope| scope.starts_with("shopping.")),
        "{shopping:?}"
    );
    assert!(shopping.contains(&SHOPPING_CATALOG_READ.to_owned()));
    assert!(shopping.contains(&SHOPPING_CHECKOUT_EXECUTE.to_owned()));
}

#[test]
fn a_wildcard_can_span_the_action_too() {
    let hosting_reads = expanded(&["hosting.*:read"]);
    assert!(hosting_reads.contains(&HOSTING_LOG_READ.to_owned()));
    assert!(
        hosting_reads
            .iter()
            .all(|scope| scope.starts_with("hosting.") && scope.ends_with(":read"))
    );
}

#[test]
fn a_wildcard_that_matches_nothing_is_refused() {
    assert_eq!(
        message(&["shoping.*"]),
        "unsupported OAuth scope(s) requested: shoping.*"
    );
}

#[test]
fn selectors_never_pull_in_directives() {
    for selector in ["all", "read", "default", "*"] {
        let scopes = expanded(&[selector]);
        let directives_in = scopes
            .iter()
            .any(|scope| DIRECTIVES.contains(&scope.as_str()) && selector != "default");
        assert!(
            !directives_in,
            "{selector:?} selected a directive: {scopes:?}"
        );
    }
}

#[test]
fn overlapping_selectors_are_deduplicated_in_first_seen_order() {
    let scopes = expanded(&[DOMAINS_READ, "domains.*", "read"]);
    assert_eq!(scopes[0], DOMAINS_READ);
    let mut seen = std::collections::HashSet::new();
    assert!(scopes.iter().all(|scope| seen.insert(scope)), "{scopes:?}");
}

#[test]
fn good_and_bad_entries_together_report_only_the_bad_ones() {
    let message = message(&["read", "shoping.*", "nope"]);
    assert!(message.contains("shoping.*"));
    assert!(message.contains("nope"));
    assert!(!message.contains("read"));
}

#[test]
fn the_error_tells_the_user_how_to_find_valid_scopes() {
    let err = expand(&strings(&["nope"])).expect_err("is refused");
    let rendered = format!("{err:?}");
    assert!(rendered.contains("gddy auth scope"), "{rendered}");
}

#[test]
fn an_exact_scope_beats_a_selector_reading_of_the_same_text() {
    // A directive is a plain scope, not an action, so it is never reinterpreted.
    assert_eq!(expanded(&[OFFLINE_ACCESS]), vec![OFFLINE_ACCESS]);
}

// The wildcard matcher itself.

#[test]
fn wildcard_matching_follows_star_semantics() {
    let cases = [
        ("a*", "abc", true),
        ("*c", "abc", true),
        ("a*c", "abc", true),
        ("a*c", "ac", true),
        ("*", "", true),
        ("*", "anything", true),
        ("a*b*c", "a-x-b-y-c", true),
        ("a*b*c", "acb", false),
        ("a*c", "abd", false),
        ("*a", "ab", false),
        ("b*", "ab", false),
        ("abc", "abc", true),
        ("abc", "abcd", false),
        ("a**c", "abc", true),
    ];
    for (pattern, text, expected) in cases {
        assert_eq!(
            wildcard_matches(pattern, text),
            expected,
            "{pattern:?} vs {text:?}"
        );
    }
}

#[test]
fn only_star_is_special() {
    assert!(!wildcard_matches("a?c", "abc"));
    assert!(!wildcard_matches("[ab]c", "ac"));
    assert!(wildcard_matches("a.c", "a.c"));
    assert!(!wildcard_matches("a.c", "abc"));
}

// Pre-run validation of the raw `auth login` flags.

fn login_args(flag: &str, value: serde_json::Value) -> cli_engine::middleware::ValueMap {
    let mut args = cli_engine::middleware::ValueMap::new();
    args.insert(flag.to_owned(), value);
    args
}

#[test]
fn login_flags_with_valid_selectors_pass() {
    for flag in ["scope", "only-scopes"] {
        for value in [
            serde_json::json!(["read", "shopping.*"]),
            serde_json::json!(["read,domains.*"]),
            serde_json::json!(["default all"]),
            serde_json::json!("read"),
        ] {
            let result = validate_login_args(&login_args(flag, value.clone()));
            assert!(result.is_ok(), "{flag} {value}: {result:?}");
        }
    }
}

#[test]
fn a_typo_in_either_login_flag_is_refused_before_login() {
    for flag in ["scope", "only-scopes"] {
        let err = validate_login_args(&login_args(flag, serde_json::json!(["read,shoping.*"])))
            .expect_err("a typo must be caught");
        assert!(err.to_string().contains("shoping.*"), "{flag}: {err}");
        assert!(!err.to_string().contains("read"), "{flag}: {err}");
    }
}

#[test]
fn a_login_without_scope_flags_passes() {
    validate_login_args(&cli_engine::middleware::ValueMap::new()).expect("nothing to check");
}

/// Selectors must reach the provider already expanded, so what the user typed
/// never appears in the request to the authorization server.
#[test]
fn expansion_output_contains_only_registered_scopes() {
    for selector in [
        "default",
        "all",
        "read",
        "shopping.*",
        "hosting.*:write",
        "*",
    ] {
        for scope in expanded(&[selector]) {
            assert!(
                ALL.contains(&scope.as_str()) || DIRECTIVES.contains(&scope.as_str()),
                "{selector:?} produced unregistered {scope:?}"
            );
        }
    }
}

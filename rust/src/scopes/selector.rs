//! Convenience selectors for `gddy auth login --scope` / `--only-scopes`.
//!
//! A selector stands for a set of scopes so nobody has to list them one by one:
//!
//! | Selector | Meaning |
//! | --- | --- |
//! | `default` | The scopes requested at login ([`DEFAULT_OAUTH_SCOPES`]). |
//! | `all` | Every permission scope, including the step-up ones. |
//! | An action such as `read` | Every permission scope that ends in that action (`:read`). |
//! | A pattern with `*`, such as `shopping.*` | Every permission scope the pattern matches. |
//! | An exact scope or directive | Itself. |
//!
//! Expansion is pure and runs before validation, so the authorization server
//! only ever sees scopes this registry knows.

use std::collections::{BTreeSet, HashSet};

use cli_engine::{Result, middleware::ValueMap};
use serde_json::Value;

use super::{ALL, DEFAULT_OAUTH_SCOPES, DIRECTIVES};
use crate::error::GddyError;

/// Selector for the scopes requested at login.
const DEFAULT: &str = "default";
/// Selector for every permission scope.
const EVERY: &str = "all";

/// Expands `requested` (exact scopes and selectors) into concrete scopes, in
/// first-seen order without duplicates.
///
/// # Errors
///
/// A validation error naming every entry that is neither a registered scope nor
/// a selector, and every pattern or action that matches no scope, so one
/// failed run reports all of them.
pub(crate) fn expand(requested: &[String]) -> Result<Vec<String>> {
    // The `Vec` keeps first-seen order, which is the order scopes are requested
    // in; the set makes the duplicate check constant time.
    let mut expanded: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut problems: BTreeSet<String> = BTreeSet::new();
    for entry in requested {
        match expand_one(entry) {
            Ok(scopes) => {
                for scope in scopes {
                    if seen.insert(scope.clone()) {
                        expanded.push(scope);
                    }
                }
            }
            Err(problem) => {
                problems.insert(problem);
            }
        }
    }
    if problems.is_empty() {
        return Ok(expanded);
    }
    Err(GddyError::validation(format!(
        "unsupported OAuth scope(s) requested: {}",
        problems.into_iter().collect::<Vec<_>>().join(", ")
    ))
    .with_fix(
        "Run `gddy auth scope` to list the scopes. Use a scope name, `default`, \
        `all`, an action such as `read`, or a pattern such as `shopping.*` \
        (quote it so your shell doesn't expand it).",
    )
    .into_cli_error())
}

/// Expands one entry, or names it as the problem when it matches nothing.
fn expand_one(entry: &str) -> std::result::Result<Vec<String>, String> {
    if ALL.contains(&entry) || DIRECTIVES.contains(&entry) {
        return Ok(vec![entry.to_owned()]);
    }
    let matched: Vec<&str> = match entry {
        DEFAULT => DEFAULT_OAUTH_SCOPES.to_vec(),
        EVERY => ALL.to_vec(),
        _ if entry.contains('*') => ALL
            .iter()
            .copied()
            .filter(|scope| wildcard_matches(entry, scope))
            .collect(),
        _ => ALL
            .iter()
            .copied()
            .filter(|scope| action_of(scope) == Some(entry))
            .collect(),
    };
    if matched.is_empty() {
        return Err(entry.to_owned());
    }
    Ok(matched.into_iter().map(str::to_owned).collect())
}

/// The action of a `resource:action` scope.
fn action_of(scope: &str) -> Option<&str> {
    scope.rsplit_once(':').map(|(_, action)| action)
}

/// Whether `text` matches `pattern`, where `*` stands for any run of characters
/// (including none) and everything else matches itself.
///
/// Deliberately not a full glob: scopes contain `.`, `:` and `-`, and a user
/// who types `?` or `[` almost certainly made a typo, not a character class.
pub(super) fn wildcard_matches(pattern: &str, text: &str) -> bool {
    let mut parts = pattern.split('*');
    let Some(first) = parts.next() else {
        return false;
    };
    let Some(mut rest) = text.strip_prefix(first) else {
        return false;
    };
    let mut parts: Vec<&str> = parts.collect();
    let Some(last) = parts.pop() else {
        // No `*` at all: only an exact match counts.
        return rest.is_empty();
    };
    for part in parts {
        let Some(at) = rest.find(part) else {
            return false;
        };
        rest = &rest[at + part.len()..];
    }
    rest.ends_with(last)
}

/// Checks the scope flags of a parsed `auth login` before anything runs, so a
/// typo is reported while the stored credentials are still intact: the login
/// clears them before it asks for scopes, and that includes a stored PAT.
///
/// Reads `--scope` and `--only-scopes` the way the engine does (one scope per
/// occurrence, or several separated by commas or whitespace).
///
/// # Errors
///
/// The same validation error [`expand`] returns.
pub(crate) fn validate_login_args(args: &ValueMap) -> Result<()> {
    let requested: Vec<String> = ["scope", "only-scopes"]
        .into_iter()
        .filter_map(|name| args.get(name))
        .flat_map(|value| match value {
            Value::Array(items) => items.iter().filter_map(Value::as_str).collect(),
            Value::String(value) => vec![value.as_str()],
            _ => Vec::new(),
        })
        .flat_map(|value| value.split(|c: char| c == ',' || c.is_whitespace()))
        .filter(|scope| !scope.is_empty())
        .map(str::to_owned)
        .collect();
    expand(&requested).map(drop)
}

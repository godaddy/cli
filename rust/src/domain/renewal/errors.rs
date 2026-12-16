//! Turn the renewal endpoints' documented failures into stable error codes with
//! a next step, so a caller (or an agent) knows what to do instead of reading
//! raw API output.

use cli_engine::CliCoreError;

use crate::domain::common::api_failure;
use crate::error::{GddyError, codes};

/// What the API said went wrong: the error `name` and each validation
/// `details[].issue`, upper-cased so matching doesn't depend on the casing the
/// API happens to use.
struct Reported {
    name: Option<String>,
    issues: Vec<String>,
}

impl Reported {
    fn parse(body: &str) -> Self {
        #[derive(serde::Deserialize)]
        struct Body {
            name: Option<String>,
            // The API allows `details: null`, which `#[serde(default)]` alone
            // wouldn't accept, so read it as optional.
            details: Option<Vec<Detail>>,
        }
        #[derive(serde::Deserialize)]
        struct Detail {
            issue: Option<String>,
        }
        let parsed = serde_json::from_str::<Body>(body).ok();
        Self {
            name: parsed
                .as_ref()
                .and_then(|b| b.name.as_deref())
                .map(str::to_ascii_uppercase),
            issues: parsed
                .map(|b| {
                    b.details
                        .unwrap_or_default()
                        .iter()
                        .filter_map(|d| d.issue.as_deref())
                        .map(str::to_ascii_uppercase)
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    fn has_issue(&self, issue: &str) -> bool {
        self.issues.iter().any(|i| i == issue)
    }
}

/// Map a failed renewal request to a coded error. Returns `None` for failures
/// with no specific guidance, which keep the generic API error text.
fn classify(domain: &str, body: &str) -> Option<GddyError> {
    let reported = Reported::parse(body);
    let quote_again = format!("Get a new quote with: gddy domain renewal quote {domain}");
    match reported.name.as_deref()? {
        "DOMAIN_NOT_FOUND" => Some(
            GddyError::not_found(format!(
                "{domain} isn't a domain in your account, so it can't be renewed."
            ))
            .with_fix("List the domains you own with: gddy domain list"),
        ),
        "UNSUPPORTED_TLD" => Some(
            GddyError::validation(format!(
                "{domain} has an extension that can't be renewed with the CLI yet."
            ))
            .with_fix("Go to your GoDaddy account to renew it."),
        ),
        "QUOTE_EXPIRED" => Some(
            GddyError::new(
                codes::CONFLICT,
                "that renewal quote has expired (quotes last about 10 minutes).",
            )
            .with_fix(quote_again),
        ),
        "QUOTE_CONSUMED" => Some(
            GddyError::new(
                codes::CONFLICT,
                format!("that renewal quote was already used, so {domain} may already be renewed."),
            )
            .with_fix(format!(
                "Check the expiry date with: gddy domain get {domain}. Only get \
                a new quote if it hasn't changed."
            )),
        ),
        "QUOTE_MISMATCH" => Some(
            GddyError::validation(format!(
                "the quote no longer matches {domain}. Its expiry date or its \
                price changed after you got the quote (for example, it was \
                renewed another way, or an add-on changed)."
            ))
            .with_fix(quote_again),
        ),
        "VALIDATION_ERROR" if reported.has_issue("INVALID_PERIOD_RANGE") => Some(
            GddyError::validation(format!(
                "{domain} can't be renewed for that many years. The registry \
                limits how long a domain can be registered, counting the time it \
                has left."
            ))
            .with_fix(format!(
                "Try a shorter period, for example: gddy domain renewal quote {domain} --period 1"
            )),
        ),
        "VALIDATION_ERROR" if reported.has_issue("OUTSIDE_RENEWAL_WINDOW") => Some(
            GddyError::validation(format!(
                "{domain} is too far from its expiry date to renew yet."
            ))
            .with_fix(format!(
                "Renew closer to the expiry date. See when it expires with: gddy domain get {domain}"
            )),
        ),
        "VALIDATION_ERROR" if reported.has_issue("NOT_RENEWABLE") => Some(
            GddyError::validation(format!(
                "{domain} can't be renewed in its current status (for example, it already expired)."
            ))
            .with_fix(format!(
                "Check its status with: gddy domain get {domain}. A domain that \
                already expired can't be renewed with the CLI; go to your \
                GoDaddy account to see your options."
            )),
        ),
        _ => None,
    }
}

/// Read a failed renewal request's response and turn it into the error to
/// report, keeping the API's own message when there's nothing more specific to
/// say.
pub(super) async fn renewal_error(
    action: &str,
    domain: &str,
    debug: bool,
    err: domains_client::Error<()>,
) -> CliCoreError {
    let failure = api_failure(action, debug, err).await;
    match classify(domain, &failure.body) {
        Some(error) => error.into_cli_error(),
        None => CliCoreError::message(failure.message),
    }
}

#[cfg(test)]
mod tests {
    use cli_engine::DetailedError as _;

    use super::*;

    fn body(name: &str, issue: Option<&str>) -> String {
        let details = issue
            .map(|i| format!(r#","details":[{{"field":"/domain","issue":"{i}"}}]"#))
            .unwrap_or_default();
        format!(r#"{{"name":"{name}","message":"x"{details}}}"#)
    }

    #[test]
    fn each_documented_failure_gets_its_own_code_and_a_next_step() {
        let cases = [
            ("DOMAIN_NOT_FOUND", None, "NOT_FOUND", "gddy domain list"),
            (
                "UNSUPPORTED_TLD",
                None,
                "VALIDATION_ERROR",
                "GoDaddy account",
            ),
            (
                "QUOTE_EXPIRED",
                None,
                "CONFLICT",
                "domain renewal quote example.com",
            ),
            (
                "QUOTE_CONSUMED",
                None,
                "CONFLICT",
                "gddy domain get example.com",
            ),
            (
                "QUOTE_MISMATCH",
                None,
                "VALIDATION_ERROR",
                "domain renewal quote example.com",
            ),
            (
                "VALIDATION_ERROR",
                Some("INVALID_PERIOD_RANGE"),
                "VALIDATION_ERROR",
                "--period 1",
            ),
            (
                "VALIDATION_ERROR",
                Some("OUTSIDE_RENEWAL_WINDOW"),
                "VALIDATION_ERROR",
                "gddy domain get example.com",
            ),
            (
                "VALIDATION_ERROR",
                Some("NOT_RENEWABLE"),
                "VALIDATION_ERROR",
                "GoDaddy account",
            ),
        ];
        for (name, issue, code, fix_contains) in cases {
            let classified = classify("example.com", &body(name, issue));
            assert!(
                classified.is_some(),
                "{name} {issue:?} should be classified"
            );
            let error = classified.expect("checked above");
            assert_eq!(error.error_code(), code, "{name} {issue:?}");
            let fix = error.error_fix().expect("every mapped failure has a fix");
            assert!(fix.contains(fix_contains), "{name} {issue:?}: {fix}");
        }
    }

    #[test]
    fn matching_ignores_the_casing_the_api_uses() {
        let error = classify("example.com", &body("quote_mismatch", None)).expect("classified");
        assert_eq!(error.error_code(), "VALIDATION_ERROR");
        let error = classify(
            "example.com",
            &body("validation_error", Some("outside_renewal_window")),
        )
        .expect("classified");
        assert!(error.to_string().contains("too far from its expiry"));
    }

    #[test]
    fn null_details_or_issues_still_classify_by_name() {
        for payload in [
            r#"{"name":"QUOTE_CONSUMED","details":null}"#,
            r#"{"name":"QUOTE_CONSUMED","details":[{"issue":null}]}"#,
            r#"{"name":"QUOTE_CONSUMED"}"#,
        ] {
            let classified = classify("example.com", payload);
            assert!(classified.is_some(), "{payload} should be classified");
            let error = classified.expect("checked above");
            assert_eq!(error.error_code(), "CONFLICT", "{payload}");
        }
    }

    #[test]
    fn unknown_or_unparseable_failures_keep_the_generic_message() {
        assert!(classify("example.com", &body("SOMETHING_ELSE", None)).is_none());
        assert!(classify("example.com", &body("VALIDATION_ERROR", Some("OTHER"))).is_none());
        assert!(classify("example.com", "not json").is_none());
        assert!(classify("example.com", "").is_none());
    }
}

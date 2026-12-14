use super::*;

#[test]
fn a_code_is_accepted_when_the_api_would_accept_it() {
    for given in ["TEE-M", "tee_m", "a", "0", "1234", &"k".repeat(128)] {
        assert_eq!(parse_code(given), Ok(given.to_owned()), "{given:?}");
    }
    assert_eq!(parse_code("  TEE-M  "), Ok("TEE-M".to_owned()));
}

/// Each of these the API refuses (the first four, and the length of 129, were
/// refused live), so a person is told here and nothing is sent.
#[test]
fn a_code_the_api_would_refuse_is_refused_here_and_says_what_is_accepted() {
    for given in [
        "has space",
        "a/b",
        "dot.dot",
        "plus+1",
        "caf\u{e9}",
        "",
        "   ",
        &"k".repeat(129),
    ] {
        let error = parse_code(given).expect_err("not a code");
        assert!(error.contains("letters, digits"), "{given:?}: {error}");
        assert!(error.contains("TEE-M"), "{given:?}: {error}");
    }
}

#[test]
fn a_unit_is_accepted_in_any_case_and_sent_in_upper_case() {
    for (given, sent) in [("kg", "KG"), ("Gr", "GR"), (" LB ", "LB"), ("oz", "OZ")] {
        assert_eq!(parse_unit(given), Ok(sent.to_owned()), "{given:?}");
    }
}

#[test]
fn an_unknown_unit_is_rejected_and_says_what_is_accepted() {
    for given in ["", "stone", "g", "kgs", "KG,LB"] {
        let error = parse_unit(given).expect_err("not a unit");
        assert!(error.contains("kg, gr, lb or oz"), "{given:?}: {error}");
    }
}

#[test]
fn a_weight_is_a_number_that_is_not_negative() {
    for (given, weight) in [("0", 0.0), ("0.25", 0.25), (" 12 ", 12.0), ("1e3", 1000.0)] {
        assert_eq!(parse_weight(given), Ok(weight), "{given:?}");
    }
    for given in ["", "heavy", "-1", "-0.5", "NaN", "inf", "-inf", "1,5"] {
        let error = parse_weight(given).expect_err("not a weight");
        assert!(error.contains("0 or more"), "{given:?}: {error}");
    }
}

#[test]
fn a_status_is_accepted_in_any_case_and_sent_in_upper_case() {
    for (given, sent) in [
        ("draft", "DRAFT"),
        ("Active", "ACTIVE"),
        (" ACTIVE ", "ACTIVE"),
    ] {
        assert_eq!(parse_status(given), Ok(sent.to_owned()), "{given:?}");
    }
}

/// Archiving is its own command, and the error says which: the variant's, not the
/// product's, which would archive the wrong thing.
#[test]
fn archived_is_not_a_status_to_set_and_the_error_points_at_the_variant_command() {
    for given in ["archived", "ARCHIVED", "bogus", ""] {
        let error = parse_status(given).expect_err("not settable");
        assert!(error.contains("draft or active"), "{given:?}: {error}");
        assert!(error.contains("`variant archive`"), "{given:?}: {error}");
        assert!(!error.contains("product archive"), "{given:?}: {error}");
    }
}

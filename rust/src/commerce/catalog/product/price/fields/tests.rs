use super::*;

#[test]
fn a_currency_is_an_iso_code_with_a_minor_unit_in_upper_case() {
    assert_eq!(parse_currency(" usd ").as_deref(), Ok("USD"));
    assert_eq!(parse_currency("JPY").as_deref(), Ok("JPY"));
    for bad in ["", "US", "ZZZ", "XAU", "XXX", "dollars"] {
        assert!(parse_currency(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn an_amount_is_read_in_the_currency_it_is_for() {
    assert_eq!(parse_amount("the amount", "19.99", "USD").ok(), Some(1999));
    assert_eq!(parse_amount("the amount", "1999", "JPY").ok(), Some(1999));
    assert_eq!(parse_amount("the amount", "1.234", "KWD").ok(), Some(1234));
    // Zeros past the currency's places change nothing.
    assert_eq!(parse_amount("the amount", "19.990", "USD").ok(), Some(1999));
    assert_eq!(parse_amount("the amount", "0", "USD").ok(), Some(0));
}

#[test]
fn an_amount_that_cannot_be_used_is_refused_and_named() {
    for (text, currency) in [
        ("19.999", "USD"),
        ("5.5", "JPY"),
        ("-1", "USD"),
        ("$19.99", "USD"),
        ("1,999", "USD"),
        ("abc", "USD"),
        ("", "USD"),
        ("99999999999999999999", "USD"),
    ] {
        let error = parse_amount("--compare-at", text, currency).expect_err(text);
        let envelope = cli_engine::build_error_envelope(&error, "commerce");
        let message = envelope.error.map(|e| e.message).unwrap_or_default();
        assert!(
            message.starts_with("--compare-at cannot be used"),
            "{message}"
        );
    }
}

use super::*;
use crate::currency::currency_decimals;

fn error(amount: &str, currency: &str) -> MoneyError {
    parse_minor_units(amount, currency).expect_err(&format!("{amount:?} {currency} is refused"))
}

#[test]
fn an_amount_becomes_minor_units_by_the_currencys_places() {
    for (amount, currency, minor) in [
        // Two places.
        ("19.99", "USD", 1999),
        ("20", "USD", 2000),
        ("20.5", "USD", 2050),
        ("0.05", "USD", 5),
        ("0.5", "USD", 50),
        ("0", "USD", 0),
        ("0.00", "USD", 0),
        (".5", "USD", 50),
        ("007.10", "USD", 710),
        ("1234567.89", "EUR", 123_456_789),
        // None: the amount is the minor unit.
        ("1999", "JPY", 1999),
        ("5", "JPY", 5),
        ("0", "JPY", 0),
        ("1500", "KRW", 1500),
        // Three.
        ("1.234", "TND", 1234),
        ("1.5", "TND", 1500),
        ("2", "KWD", 2000),
        ("0.001", "BHD", 1),
        // Four.
        ("1234.5678", "CLF", 12_345_678),
        ("1", "CLF", 10_000),
    ] {
        assert_eq!(
            parse_minor_units(amount, currency),
            Ok(minor),
            "{amount} {currency}"
        );
    }
}

/// The reason for reading digits, not a float: `0.1 + 0.2` and its kind.
#[test]
fn amounts_that_a_float_cannot_hold_are_exact() {
    for (amount, minor) in [
        ("0.29", 29),
        ("0.57", 57),
        ("1.15", 115),
        ("4.35", 435),
        ("8.2", 820),
        ("19.99", 1999),
        ("90071992547409.91", 9_007_199_254_740_991),
    ] {
        assert_eq!(parse_minor_units(amount, "USD"), Ok(minor), "{amount}");
    }
}

#[test]
fn the_case_of_the_code_and_the_space_around_the_amount_do_not_matter() {
    assert_eq!(parse_minor_units("19.99", "usd"), Ok(1999));
    assert_eq!(parse_minor_units(" 19.99\t", "Usd"), Ok(1999));
    // Padding pasted in with a non-breaking space is still padding.
    assert_eq!(parse_minor_units("\u{a0}19.99\u{a0}", "USD"), Ok(1999));
    assert_eq!(parse_minor_units("5", "jpy"), Ok(5));
}

/// A zero past the places changes no price, so asking for it is no mistake.
#[test]
fn zeros_beyond_the_currencys_places_are_accepted() {
    for (amount, currency, minor) in [
        ("19.990", "USD", 1999),
        ("19.9900000000", "USD", 1999),
        ("20.00", "USD", 2000),
        ("5.0", "JPY", 5),
        ("5.000", "JPY", 5),
        ("1.2340", "TND", 1234),
        ("0.000", "USD", 0),
    ] {
        assert_eq!(
            parse_minor_units(amount, currency),
            Ok(minor),
            "{amount} {currency}"
        );
    }
}

/// Never rounded: the amount is the person's, and a different one is not.
#[test]
fn an_amount_with_more_places_than_the_currency_has_is_refused_not_rounded() {
    for (amount, currency) in [
        ("19.999", "USD"),
        ("19.991", "USD"),
        ("19.995", "USD"),
        ("0.001", "USD"),
        ("5.5", "JPY"),
        ("5.01", "JPY"),
        ("1.2345", "TND"),
        ("1.23451", "CLF"),
        ("19.9900001", "USD"),
    ] {
        assert!(
            matches!(error(amount, currency), MoneyError::TooPrecise { .. }),
            "{amount} {currency}"
        );
    }
}

/// The message says how many places there are, and the two amounts either side
/// of what was typed, so there is something to type next.
#[test]
fn a_too_precise_amount_says_what_the_currency_allows_and_what_to_use() {
    for (amount, currency, says) in [
        (
            "19.999",
            "USD",
            "19.999 has more decimal places than USD allows; it allows 2 decimal places, so use 19.99 or 20.00",
        ),
        (
            "5.5",
            "JPY",
            "5.5 has more decimal places than JPY allows; it has no decimal places, so use 5 or 6",
        ),
        (
            "1.2345",
            "TND",
            "1.2345 has more decimal places than TND allows; it allows 3 decimal places, so use 1.234 or 1.235",
        ),
        (
            "0.001",
            "USD",
            "0.001 has more decimal places than USD allows; it allows 2 decimal places, so use 0.00 or 0.01",
        ),
    ] {
        assert_eq!(
            error(amount, currency).to_string(),
            says,
            "{amount} {currency}"
        );
    }
}

#[test]
fn a_too_precise_amount_in_a_currency_with_one_place_says_so_in_the_singular() {
    // No ISO 4217 currency has one place, so the wording is reached directly.
    let message = MoneyError::TooPrecise {
        input: "1.25".to_owned(),
        currency: "XYZ".to_owned(),
        allowed: "it allows 1 decimal place".to_owned(),
        suggestion: "1.2 or 1.3".to_owned(),
    }
    .to_string();
    assert!(message.contains("it allows 1 decimal place"), "{message}");
}

#[test]
fn an_amount_that_is_not_a_number_is_refused_with_an_example_in_the_currency() {
    for amount in [
        "abc", "1e3", "1E3", "0x10", "NaN", "inf", "Infinity", "1.2.3", "1..2", "5.", ".", "-.",
        "+5", "$5", "5$", "5 USD", "1 000", "1,999", "1,99", "1_000", "٣", "１２", "½", "5\u{a0}0",
        "--5", "1-", "1+1",
    ] {
        assert!(
            matches!(error(amount, "USD"), MoneyError::NotANumber { .. }),
            "{amount:?}"
        );
    }
    assert_eq!(
        error("$5", "USD").to_string(),
        "\"$5\" is not an amount; use digits with an optional decimal point, for example 19.99, \
         without a currency symbol or thousands separators"
    );
    assert!(error("x", "JPY").to_string().contains("for example 1999,"));
    assert!(error("x", "TND").to_string().contains("for example 1.999,"));
}

#[test]
fn nothing_is_refused_and_asks_for_an_amount() {
    for amount in ["", " ", "\t\n"] {
        assert!(
            matches!(error(amount, "USD"), MoneyError::Empty { .. }),
            "{amount:?}"
        );
    }
    assert_eq!(
        error("", "USD").to_string(),
        "an amount is required; for example 19.99"
    );
}

#[test]
fn a_negative_amount_is_refused_as_negative() {
    for amount in ["-1", "-19.99", "-0.01", "-5", " -5 "] {
        assert!(
            matches!(error(amount, "USD"), MoneyError::Negative { .. }),
            "{amount:?}"
        );
    }
    assert!(matches!(error("-5", "JPY"), MoneyError::Negative { .. }));
    assert_eq!(
        error("-5", "USD").to_string(),
        "\"-5\" is negative; an amount cannot be less than 0"
    );
}

/// A minus on something that is not an amount is the more useful error.
#[test]
fn a_minus_before_what_is_not_an_amount_is_not_an_amount() {
    for amount in ["-", "-abc", "-1.2.3", "-$5"] {
        assert!(
            matches!(error(amount, "USD"), MoneyError::NotANumber { .. }),
            "{amount:?}"
        );
    }
}

/// `-0` and `-0.00` are zero and nothing is lost, but a sign is a sign.
#[test]
fn a_negative_zero_is_still_a_negative_amount() {
    assert!(matches!(error("-0", "USD"), MoneyError::Negative { .. }));
    assert!(matches!(error("-0.00", "USD"), MoneyError::Negative { .. }));
}

#[test]
fn the_largest_amount_is_accepted_and_one_more_is_not() {
    assert_eq!(
        parse_minor_units("9007199254740991", "JPY"),
        Ok(MAX_MINOR_UNITS)
    );
    assert_eq!(
        parse_minor_units("90071992547409.91", "USD"),
        Ok(MAX_MINOR_UNITS)
    );
    assert_eq!(
        parse_minor_units("9007199254740.991", "TND"),
        Ok(MAX_MINOR_UNITS)
    );
    for (amount, currency) in [
        ("9007199254740992", "JPY"),
        ("90071992547409.92", "USD"),
        ("9007199254740.992", "TND"),
        ("90071992547410", "USD"),
        ("92233720368547758.07", "USD"),
        ("92233720368547758.08", "USD"),
        ("99999999999999999999999999999999999999", "JPY"),
        ("99999999999999999999999999999999999999.99", "USD"),
        ("0.00000000000000000000000000000000000000001", "USD"),
    ] {
        assert!(
            matches!(
                parse_minor_units(amount, currency),
                Err(MoneyError::TooLarge { .. } | MoneyError::TooPrecise { .. })
            ),
            "{amount} {currency}"
        );
    }
    assert!(matches!(
        error("90071992547409.92", "USD"),
        MoneyError::TooLarge { .. }
    ));
    assert!(matches!(
        error("99999999999999999999999999999999999999.99", "USD"),
        MoneyError::TooLarge { .. }
    ));
}

#[test]
fn a_too_large_amount_says_the_largest_in_the_currency() {
    assert_eq!(
        error("90071992547409.92", "USD").to_string(),
        "\"90071992547409.92\" is too large; the largest amount is 90071992547409.91 USD"
    );
    assert_eq!(
        error("9007199254740992", "JPY").to_string(),
        "\"9007199254740992\" is too large; the largest amount is 9007199254740991 JPY"
    );
}

/// A refusal for size is given before one for precision in the same amount, as
/// the amount is not one that could be sent however it were written.
#[test]
fn an_amount_too_large_to_send_is_too_large_even_with_too_many_places() {
    assert!(matches!(
        error("90071992547409.999", "USD"),
        MoneyError::TooLarge { .. }
    ));
}

/// The amount one below the largest has no amount above it to suggest but the
/// largest itself; at the largest there is none, and only the lower is named.
#[test]
fn the_suggestion_does_not_go_past_the_largest_amount() {
    assert_eq!(
        error("9007199254740990.5", "JPY").to_string(),
        "9007199254740990.5 has more decimal places than JPY allows; it has no decimal places, \
         so use 9007199254740990 or 9007199254740991"
    );
    assert_eq!(
        error("9007199254740991.5", "JPY").to_string(),
        "9007199254740991.5 has more decimal places than JPY allows; it has no decimal places, \
         so use 9007199254740991"
    );
}

#[test]
fn a_currency_that_cannot_hold_a_price_is_refused_before_the_amount_is_read() {
    assert_eq!(
        parse_minor_units("19.99", "ZZZ"),
        Err(MoneyError::UnknownCurrency {
            code: "ZZZ".to_owned()
        })
    );
    assert_eq!(
        parse_minor_units("19.99", "xau"),
        Err(MoneyError::NoMinorUnit {
            code: "XAU".to_owned()
        })
    );
    // The amount is not read at all: the currency is the first thing wrong.
    assert!(matches!(
        parse_minor_units("not an amount", "ZZZ"),
        Err(MoneyError::UnknownCurrency { .. })
    ));
    assert!(matches!(
        parse_minor_units("", "XXX"),
        Err(MoneyError::NoMinorUnit { .. })
    ));
    assert_eq!(
        error("5", "ZZZ").to_string(),
        "\"ZZZ\" is not an ISO 4217 currency code; use a code such as USD or JPY"
    );
    assert_eq!(
        error("5", "XAU").to_string(),
        "XAU has no minor unit, so it cannot be used for a price"
    );
}

/// What the parser takes and the formatter shows are the same amount, for every
/// place count and for the amounts that are easy to get wrong.
#[test]
fn an_amount_formatted_then_parsed_is_the_amount_again() {
    for currency in ["USD", "JPY", "TND", "CLF"] {
        for minor in [
            0,
            1,
            9,
            10,
            99,
            100,
            101,
            999,
            1000,
            1999,
            10_000,
            123_456_789,
            1_000_000_000_000,
            MAX_MINOR_UNITS - 1,
            MAX_MINOR_UNITS,
        ] {
            let shown = format_minor_units(minor, currency);
            assert_eq!(
                parse_minor_units(&shown, currency),
                Ok(minor),
                "{minor} {currency} shown as {shown}"
            );
        }
    }
}

/// Every currency ISO gives a minor unit, so no exponent is left unchecked.
#[test]
fn every_currency_with_a_minor_unit_round_trips_one_unit_and_a_hundred() {
    let mut checked = 0;
    for currency in <iso_currency::Currency as iso_currency::IntoEnumIterator>::iter() {
        let code = currency.code();
        let Some(exponent) = currency.exponent() else {
            assert!(
                matches!(
                    parse_minor_units("1", code),
                    Err(MoneyError::NoMinorUnit { .. })
                ),
                "{code}"
            );
            continue;
        };
        assert_eq!(u32::from(exponent), currency_decimals(code), "{code}");
        for minor in [1, 100, 12_345] {
            let shown = format_minor_units(minor, code);
            assert_eq!(parse_minor_units(&shown, code), Ok(minor), "{code} {shown}");
        }
        // One place past the currency's own is never accepted unless it is zero.
        let one_too_many = format!("1.{}1", "0".repeat(usize::from(exponent)));
        assert!(
            matches!(
                parse_minor_units(&one_too_many, code),
                Err(MoneyError::TooPrecise { .. })
            ),
            "{code} {one_too_many}"
        );
        let padded = format!("1.{}", "0".repeat(usize::from(exponent) + 1));
        assert_eq!(
            parse_minor_units(&padded, code),
            parse_minor_units("1", code),
            "{code} {padded}"
        );
        checked += 1;
    }
    assert!(checked > 100, "only {checked} currencies were checked");
}

use super::*;

#[test]
fn the_exponent_is_the_currencys_minor_unit() {
    for (code, exponent) in [
        ("USD", 2),
        ("EUR", 2),
        ("GBP", 2),
        ("JPY", 0),
        ("KRW", 0),
        ("UYI", 0),
        ("KWD", 3),
        ("BHD", 3),
        ("TND", 3),
        ("CLF", 4),
        ("UYW", 4),
    ] {
        assert_eq!(minor_unit_exponent(code), Ok(exponent), "{code}");
    }
}

#[test]
fn the_exponent_ignores_the_case_of_the_code() {
    assert_eq!(minor_unit_exponent("jpy"), Ok(0));
    assert_eq!(minor_unit_exponent("Tnd"), Ok(3));
}

#[test]
fn a_code_that_is_not_a_currency_has_no_exponent() {
    for code in ["", "ZZZ", "US", "USDD", "banana", " USD", "US D"] {
        assert!(
            matches!(
                minor_unit_exponent(code),
                Err(MoneyError::UnknownCurrency { .. })
            ),
            "{code:?}"
        );
    }
}

#[test]
fn a_currency_iso_gives_no_minor_unit_has_no_exponent() {
    for code in ["XAU", "XAG", "XDR", "XXX"] {
        assert_eq!(
            minor_unit_exponent(code),
            Err(MoneyError::NoMinorUnit {
                code: code.to_owned()
            }),
            "{code}"
        );
    }
}

/// Showing an amount from an API beats refusing it, so the lookup used for
/// display falls back to 2; an amount a person types has no such fallback.
#[test]
fn display_falls_back_to_two_places_where_the_exponent_is_refused() {
    assert_eq!(currency_decimals("USD"), 2);
    assert_eq!(currency_decimals("JPY"), 0);
    assert_eq!(currency_decimals("KWD"), 3);
    assert_eq!(currency_decimals("CLF"), 4);
    assert_eq!(currency_decimals("XAU"), 2);
    assert_eq!(currency_decimals("ZZZ"), 2);
    assert_eq!(currency_decimals(""), 2);
}

/// 2^53 - 1 survives a trip through a float; two more does not, since from 2^53
/// a float skips whole numbers.
#[test]
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "the round trip through a float is what this shows"
)]
fn the_largest_amount_is_the_largest_whole_number_a_float_holds_exactly() {
    assert_eq!(MAX_MINOR_UNITS, (1i64 << 53) - 1);
    assert_eq!(MAX_MINOR_UNITS as f64 as i64, MAX_MINOR_UNITS);
    assert_ne!((MAX_MINOR_UNITS + 2) as f64 as i64, MAX_MINOR_UNITS + 2);
}

#[test]
fn minor_units_are_formatted_by_the_currencys_places() {
    for (amount, code, shown) in [
        (1999, "USD", "19.99"),
        (5, "USD", "0.05"),
        (0, "USD", "0.00"),
        (-500, "USD", "-5.00"),
        (-5, "USD", "-0.05"),
        (1500, "JPY", "1500"),
        (0, "JPY", "0"),
        (-7, "JPY", "-7"),
        (1234, "BHD", "1.234"),
        (1, "TND", "0.001"),
        (12_345_678, "CLF", "1234.5678"),
        (1199, "", "11.99"),
        (1199, "ZZZ", "11.99"),
    ] {
        assert_eq!(format_minor_units(amount, code), shown, "{amount} {code}");
    }
}

/// The same everywhere: a `.` before the fraction and no grouping, however large,
/// so the text is one a script can read and the parser takes back.
#[test]
fn large_amounts_have_no_digit_grouping() {
    assert_eq!(format_minor_units(123_456_789, "USD"), "1234567.89");
    assert_eq!(format_minor_units(100_000, "USD"), "1000.00");
    assert_eq!(format_minor_units(11_988, "JPY"), "11988");
    assert_eq!(
        format_minor_units(MAX_MINOR_UNITS, "USD"),
        "90071992547409.91"
    );
    assert!(!format_minor_units(MAX_MINOR_UNITS, "JPY").contains([',', ' ', '_', '\'']));
}

#[test]
fn the_most_negative_amount_does_not_overflow_when_formatted() {
    assert_eq!(format_minor_units(i64::MIN, "JPY"), "-9223372036854775808");
}

/// What the price commands will call, by the path they will call it at.
#[test]
fn an_amount_is_parsed_at_the_modules_own_path() {
    assert_eq!(parse_minor_units("19.99", "USD"), Ok(1999));
    assert_eq!(format_minor_units(1999, "USD"), "19.99");
}

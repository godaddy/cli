//! ISO 4217 currency amounts, shared by every command group that shows or takes
//! money: the unit an amount is counted in for a currency, a minor-unit amount
//! as text, and a person's amount as minor units.
//!
//! The APIs count money in a currency's *minor units*: `1999` USD is $19.99, `1999`
//! JPY is ¥1,999 (JPY has no fractional unit) and `1999` KWD is 1.999 dinar. The
//! number of decimal places comes from the `iso_currency` crate's ISO 4217
//! dataset, not a table of our own.

// Nothing parses an amount yet: the commands that take prices come next. This
// fails to compile its expectation, and so says to remove it, once they do.
#![cfg_attr(
    not(test),
    expect(
        dead_code,
        unused_imports,
        reason = "the amount parser is used by the price commands that follow"
    )
)]

mod parse;

use thiserror::Error;

pub(crate) use parse::parse_minor_units;

/// The largest minor-unit amount that can be sent: 2^53 - 1. The API types money
/// as a `Float` so that it can exceed 32 bits, and a float counts whole numbers
/// exactly only up to here; one more and a price could arrive as a different one.
pub(crate) const MAX_MINOR_UNITS: i64 = 9_007_199_254_740_991;

/// Why an amount, or the currency it is in, cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub(crate) enum MoneyError {
    #[error("{code:?} is not an ISO 4217 currency code; use a code such as USD or JPY")]
    UnknownCurrency { code: String },
    #[error("{code} has no minor unit, so it cannot be used for a price")]
    NoMinorUnit { code: String },
    #[error("an amount is required; for example {example}")]
    Empty { example: String },
    #[error(
        "{input:?} is not an amount; use digits with an optional decimal point, for example \
         {example}, without a currency symbol or thousands separators"
    )]
    NotANumber { input: String, example: String },
    #[error("{input:?} is negative; an amount cannot be less than 0")]
    Negative { input: String },
    #[error(
        "{input} has more decimal places than {currency} allows; {allowed}, so use {suggestion}"
    )]
    TooPrecise {
        input: String,
        currency: String,
        allowed: String,
        suggestion: String,
    },
    #[error("{input:?} is too large; the largest amount is {max} {currency}")]
    TooLarge {
        input: String,
        currency: String,
        max: String,
    },
}

/// How many decimal places a currency's minor unit is, for amounts that must
/// be exact: JPY is 0, USD is 2, KWD is 3 and CLF is 4.
///
/// Unlike [`currency_decimals`] this refuses a code it cannot be sure of. A
/// price in an unknown currency, or in one ISO gives no minor unit (precious
/// metals `XAU` and `XAG`, the IMF's `XDR`, `XXX`, test codes), has no right
/// answer to fall back on.
pub(crate) fn minor_unit_exponent(code: &str) -> Result<u32, MoneyError> {
    let upper = code.to_ascii_uppercase();
    let currency =
        iso_currency::Currency::from_code(&upper).ok_or_else(|| MoneyError::UnknownCurrency {
            code: upper.clone(),
        })?;
    currency
        .exponent()
        .map(u32::from)
        .ok_or(MoneyError::NoMinorUnit { code: upper })
}

/// [`minor_unit_exponent`] for showing an amount that came from an API, where
/// showing something beats refusing: 2 for a code that is unrecognized or has
/// no minor unit, none of which is a currency a person pays in.
pub(crate) fn currency_decimals(code: &str) -> u32 {
    minor_unit_exponent(code).unwrap_or(2)
}

/// An ISO-4217 minor-unit amount as a plain decimal: `.` before the fraction, no
/// digit grouping and no currency, so `1999` USD is `19.99`, `1999` JPY is `1999`
/// and `1999` KWD is `1.999`. It is the same in every locale, so it reads the same
/// wherever it is shown and is what [`parse_minor_units`] takes back.
pub(crate) fn format_minor_units(value: i64, currency: &str) -> String {
    // The sign is kept apart and the digits come from the absolute value, so a
    // small negative amount is `-0.05`, not `0.-5`, and `i64::MIN` cannot overflow.
    let sign = if value < 0 { "-" } else { "" };
    let absolute = value.unsigned_abs();

    // `decimals` is how many digits follow the point. Dividing by 10^decimals
    // splits the amount: the quotient is the whole units and the remainder is the
    // fraction, e.g. 1999 USD (decimals 2) is 19 whole and a fraction of 99.
    let decimals = currency_decimals(currency);
    let scale = 10u64.pow(decimals);
    let whole = absolute / scale;
    let fraction = absolute % scale;

    if decimals == 0 {
        // A currency with no fractional unit has no point: the fraction is always 0.
        format!("{sign}{whole}")
    } else {
        // The fraction is padded with zeros to `decimals` digits, since 5 USD
        // cents is `.05`, not `.5`.
        let width = decimals as usize;
        format!("{sign}{whole}.{fraction:0width$}")
    }
}

#[cfg(test)]
mod tests;

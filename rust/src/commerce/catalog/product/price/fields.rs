//! What the price commands share: reading a currency and an amount a person
//! typed, and the errors for ones that cannot be used.

use cli_engine::{CliCoreError, Result};

use crate::{
    currency::{MoneyError, format_minor_units, minor_unit_exponent, parse_minor_units},
    error::GddyError,
};

/// A `--currency` value as the API takes it: an ISO 4217 code in upper case, one
/// that has a minor unit. Case does not matter when it is typed.
pub(super) fn parse_currency(value: &str) -> std::result::Result<String, String> {
    let code = value.trim();
    minor_unit_exponent(code)
        .map(|_| code.to_ascii_uppercase())
        .map_err(|error| error.to_string())
}

/// An amount a person typed, in `currency`, as minor units. `what` names where it
/// came from, for the error: the amount, or `--compare-at`.
pub(super) fn parse_amount(what: &str, text: &str, currency: &str) -> Result<i64> {
    parse_minor_units(text, currency).map_err(|error| refuse(what, &error, currency))
}

/// The error for an amount that cannot be used, with the reason in the money
/// module's words.
fn refuse(what: &str, error: &MoneyError, currency: &str) -> CliCoreError {
    GddyError::validation(format!("{what} cannot be used: {error}"))
        .with_fix(format!(
            "Give the amount in {currency}, as a plain number such as {}.",
            format_minor_units(1999, currency)
        ))
        .with_system("commerce")
        .into_cli_error()
}

/// The error for a compare-at price below the price. A compare-at price is what
/// the item cost before a sale, so one below the price is not a sale.
pub(super) fn compare_at_below_price(compare_at: i64, price: i64, currency: &str) -> CliCoreError {
    GddyError::validation(format!(
        "the compare-at price {} is below the price {}",
        format_minor_units(compare_at, currency),
        format_minor_units(price, currency),
    ))
    .with_fix(
        "A compare-at price is the price before a sale, so it has to be at least \
        the price. Raise --compare-at, or use --clear-compare-at to end the sale.",
    )
    .with_system("commerce")
    .into_cli_error()
}

#[cfg(test)]
mod tests;

//! A person's amount (`19.99`) as the integer minor units the API takes (`1999`).

use super::{MAX_MINOR_UNITS, MoneyError, format_minor_units, minor_unit_exponent};

/// An amount a person typed, in `currency`, as minor units.
///
/// The text is read digit by digit, never as a float, so `0.29` is 29 and a
/// 16-digit amount does not drift. It is an optional whole part, then an optional
/// point and fraction: `19.99`, `20`, `.5`. No sign, symbol or separator is
/// accepted, since `1,999` is a thousand to one person and a decimal to another.
///
/// An amount with more decimal places than the currency has is refused, not
/// rounded, since a price must be the one that was typed: `19.999` USD and `5.5`
/// JPY are errors that name the nearest amounts. Zeros beyond the currency's
/// places change nothing, so `19.990` USD and `5.0` JPY are accepted.
///
/// The result is from 0 to [`MAX_MINOR_UNITS`].
pub(crate) fn parse_minor_units(amount: &str, currency: &str) -> Result<i64, MoneyError> {
    let decimals = minor_unit_exponent(currency)?;
    let code = currency.to_ascii_uppercase();
    let input = amount.trim();
    let example = || format_minor_units(1999, &code);

    if input.is_empty() {
        return Err(MoneyError::Empty { example: example() });
    }
    let (negative, unsigned) = match input.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, input),
    };
    let Some((whole, fraction)) = split_amount(unsigned) else {
        return Err(MoneyError::NotANumber {
            input: input.to_owned(),
            example: example(),
        });
    };
    if negative {
        return Err(MoneyError::Negative {
            input: input.to_owned(),
        });
    }

    let places = decimals as usize;
    let (kept, beyond) = if fraction.len() > places {
        fraction.split_at(places)
    } else {
        (fraction, "")
    };
    let too_large = || MoneyError::TooLarge {
        input: input.to_owned(),
        currency: code.clone(),
        max: format_minor_units(MAX_MINOR_UNITS, &code),
    };
    let padding = places - kept.len();
    let mut minor: i64 = 0;
    for digit in whole
        .bytes()
        .chain(kept.bytes())
        .chain(std::iter::repeat_n(b'0', padding))
    {
        minor = minor
            .checked_mul(10)
            .and_then(|shifted| shifted.checked_add(i64::from(digit - b'0')))
            .filter(|minor| *minor <= MAX_MINOR_UNITS)
            .ok_or_else(too_large)?;
    }

    if beyond.bytes().any(|digit| digit != b'0') {
        let lower = format_minor_units(minor, &code);
        let suggestion = match minor.checked_add(1).filter(|up| *up <= MAX_MINOR_UNITS) {
            Some(up) => format!("{lower} or {}", format_minor_units(up, &code)),
            None => lower,
        };
        return Err(MoneyError::TooPrecise {
            input: input.to_owned(),
            currency: code,
            allowed: match places {
                0 => "it has no decimal places".to_owned(),
                1 => "it allows 1 decimal place".to_owned(),
                n => format!("it allows {n} decimal places"),
            },
            suggestion,
        });
    }
    Ok(minor)
}

/// The whole and fraction digits of an unsigned amount, or none when it is not
/// one: only ASCII digits and at most one point, with a digit on at least one
/// side of it and after it when there is one (`.5` and `5` but not `5.` or `.`).
fn split_amount(unsigned: &str) -> Option<(&str, &str)> {
    let (whole, fraction) = match unsigned.split_once('.') {
        Some((_, "")) => return None,
        Some(parts) => parts,
        None => (unsigned, ""),
    };
    let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    if (whole.is_empty() && fraction.is_empty()) || !digits(whole) || !digits(fraction) {
        return None;
    }
    Some((whole, fraction))
}

#[cfg(test)]
mod tests;

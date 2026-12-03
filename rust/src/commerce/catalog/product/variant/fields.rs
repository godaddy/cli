//! The flags the commands that change a variant share, and what each accepts. The
//! API takes most of these as free strings; these are what it accepts, checked
//! when arguments are parsed so a value it would refuse is named before anything
//! is sent, in a `--dry-run` as in a real run.

/// The longest code the API accepts.
const MAX_CODE: usize = 128;

/// The units of weight the API takes, in the form it takes them.
const UNITS: [&str; 4] = ["KG", "GR", "LB", "OZ"];

/// A `--code` value: the variant's own identifier, 1 to 128 letters, digits, `-`
/// and `_`. The API refuses anything else, and treats codes as the same whatever
/// their case, so one differing only in case is a code already in use.
pub(super) fn parse_code(value: &str) -> Result<String, String> {
    let code = value.trim();
    let valid = !code.is_empty()
        && code.len() <= MAX_CODE
        && code
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
    if valid {
        Ok(code.to_owned())
    } else {
        Err(format!(
            "{value:?} is not a valid code; use 1 to {MAX_CODE} letters, digits, `-` or `_`, \
             for example TEE-M"
        ))
    }
}

/// A `--status` value for a variant: draft or active, in the form the API takes
/// them. Case does not matter. Archiving is its own command, and an error that
/// pointed at the product's would archive the wrong thing.
pub(super) fn parse_status(value: &str) -> Result<String, String> {
    let upper = value.trim().to_ascii_uppercase();
    if matches!(upper.as_str(), "DRAFT" | "ACTIVE") {
        Ok(upper)
    } else {
        Err(format!(
            "{value:?} is not a status a variant can be set to; use draft or active; \
             to archive a variant use `variant archive`"
        ))
    }
}

/// A `--weight-unit` value as the API takes it. Case does not matter.
pub(super) fn parse_unit(value: &str) -> Result<String, String> {
    let upper = value.trim().to_ascii_uppercase();
    if UNITS.contains(&upper.as_str()) {
        Ok(upper)
    } else {
        Err(format!(
            "{value:?} is not a unit of weight; use kg, gr, lb or oz"
        ))
    }
}

/// A `--weight` value: a number that is not negative. The API takes a negative
/// one, which a variant cannot weigh, so it is refused here.
pub(super) fn parse_weight(value: &str) -> Result<f64, String> {
    match value.trim().parse::<f64>() {
        Ok(weight) if weight.is_finite() && weight >= 0.0 => Ok(weight),
        _ => Err(format!(
            "{value:?} is not a weight; use a number that is 0 or more, for example 0.25"
        )),
    }
}

#[cfg(test)]
mod tests;

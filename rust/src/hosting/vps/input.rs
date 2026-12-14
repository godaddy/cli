//! Checks on `hosting vps` arguments, so a wrong value fails here with a clear
//! message instead of as an empty `404` from the server.

/// A server ID looks like `VPS-<data center>-<uuid>`.
pub(super) fn server_id(value: &str) -> Result<String, String> {
    if value.trim().is_empty() {
        return Err("--server-id can't be empty.".to_owned());
    }
    if is_server_id(value) {
        return Ok(value.to_owned());
    }
    Err(format!(
        "\"{value}\" is not a server ID. IDs look like VPS-<dc>-<uuid>. Run: gddy hosting vps list"
    ))
}

fn is_server_id(value: &str) -> bool {
    let Some(rest) = value
        .get(..4)
        .filter(|p| p.eq_ignore_ascii_case("VPS-"))
        .map(|_| &value[4..])
    else {
        return false;
    };
    let Some((data_center, uuid)) = rest.split_once('-') else {
        return false;
    };
    !data_center.is_empty()
        && data_center.chars().all(|c| c.is_ascii_alphanumeric())
        && is_uuid(uuid)
}

fn is_uuid(value: &str) -> bool {
    value.len() == 36
        && value.char_indices().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_hexdigit(),
        })
}

/// An operation ID is the number a start, stop or restart returns.
pub(super) fn operation_id(value: &str) -> Result<String, String> {
    if !value.is_empty() && value.chars().all(|c| c.is_ascii_digit()) {
        return Ok(value.to_owned());
    }
    Err(format!(
        "\"{value}\" is not an operation ID. IDs are numbers, and start, stop and restart return them."
    ))
}

/// `--limit` is a count of 1 or more.
pub(super) fn limit(value: &str) -> Result<u32, String> {
    match value.parse::<u32>() {
        Ok(n) if n >= 1 => Ok(n),
        _ => Err("--limit must be 1 or more.".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "VPS-ams3-97dfed08-93bb-484c-b213-11f0f12d022e";

    #[test]
    fn a_server_id_has_a_data_center_and_a_uuid() {
        assert!(server_id(ID).is_ok());
        assert!(server_id("vps-SIN2-97dfed08-93bb-484c-b213-11f0f12d022e").is_ok());
    }

    #[test]
    fn an_empty_server_id_is_named_as_empty() {
        assert_eq!(
            server_id("").expect_err("empty"),
            "--server-id can't be empty."
        );
    }

    #[test]
    fn other_values_are_not_server_ids() {
        for value in [
            "VPS-xyz-123",
            "97dfed08-93bb-484c-b213-11f0f12d022e",
            "VPS--97dfed08-93bb-484c-b213-11f0f12d022e",
            "VPS-ams3-97dfed08-93bb-484c-b213-11f0f12d022",
            "VPS-ams3-97dfed08-93bb-484c-b213-11f0f12d022g",
            "VPS",
            "é",
        ] {
            let message = server_id(value).expect_err("not an ID");
            assert!(message.contains("is not a server ID"), "{value}: {message}");
            assert!(message.contains("gddy hosting vps list"), "{message}");
        }
    }

    #[test]
    fn an_operation_id_is_a_number() {
        assert_eq!(operation_id("12345").expect("a number"), "12345");
        for value in ["abc", "", "12a", "-1", "1.5"] {
            assert!(operation_id(value).is_err(), "{value}");
        }
    }

    #[test]
    fn a_limit_is_one_or_more() {
        assert_eq!(limit("1").expect("one"), 1);
        for value in ["0", "-1", "abc", ""] {
            assert_eq!(
                limit(value).expect_err("below one"),
                "--limit must be 1 or more."
            );
        }
    }
}

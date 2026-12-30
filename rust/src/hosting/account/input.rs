//! Checks on `hosting account` arguments, so a wrong value fails here with a
//! clear message instead of as a `404` from the server.

/// Accepts any UUID spelling and sends the hyphenated lowercase form.
pub(super) fn account_id(value: &str) -> Result<String, String> {
    if value.trim().is_empty() {
        return Err("--account-id can't be empty.".to_owned());
    }
    uuid::Uuid::parse_str(value.trim())
        .map(|id| id.hyphenated().to_string())
        .map_err(|_| {
            format!(
                "\"{value}\" is not an account ID. IDs are UUIDs, for example \
                 3f2a9c4e-1111-4a5b-8c6d-000000000001."
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACCOUNT: &str = "3f2a9c4e-1111-4a5b-8c6d-000000000001";

    #[test]
    fn an_account_id_is_sent_in_hyphenated_lowercase() {
        for spelling in [
            "3f2a9c4e-1111-4a5b-8c6d-000000000001",
            "3F2A9C4E-1111-4A5B-8C6D-000000000001",
            " 3f2a9c4e11114a5b8c6d000000000001 ",
        ] {
            assert_eq!(account_id(spelling).as_deref(), Ok(ACCOUNT), "{spelling:?}");
        }
    }

    #[test]
    fn an_empty_account_id_is_named_as_empty() {
        for empty in ["", "  "] {
            assert_eq!(
                account_id(empty).expect_err("empty"),
                "--account-id can't be empty."
            );
        }
    }

    #[test]
    fn an_account_id_that_is_not_a_uuid_is_refused() {
        for bad in ["9388049", "example.com", "VPS-phx3-3f2a9c4e"] {
            let message = account_id(bad).expect_err("not a UUID");
            assert!(message.contains("is not an account ID"), "{bad}: {message}");
        }
    }
}

//! Confirmation code for a reviewed checkout session.
//!
//! `checkout get` (and `create`/`update`) print a short code that identifies
//! exactly what the customer is asked to review: the items, the totals, the
//! required agreements, and the selected payment method. `checkout complete
//! --confirm <code>` recomputes the code from the session as it is right now
//! and refuses to place the order when it differs, so a session that changed
//! after the review (a re-price, an added item, a new agreement) is never
//! charged on the strength of the old review.
//!
//! The code is a binding to what was shown, not a secret: it is derived from a
//! fixed allowlist of fields, never the whole response, so volatile fields
//! (expiry times, links, messages, generated IDs) can't cause a false mismatch.
//! Lists are sorted so the order the API returns them in doesn't matter.

use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Length of the printed code, in hex digits.
pub(crate) const CODE_LEN: usize = 16;

/// Bump when the allowlist changes, so a code issued by an older release never
/// matches one computed by a newer release.
const FORMAT_VERSION: u8 = 1;

/// Checkout status in which an order can be placed.
pub(crate) const READY_STATUS: &str = "ready_for_complete";

#[derive(Serialize, PartialEq, Eq, PartialOrd, Ord)]
struct ReviewedItem {
    product: Option<String>,
    name: Option<String>,
    title: Option<String>,
    price: Option<i64>,
    term: Option<(u64, String)>,
    quantity: u64,
    totals: Vec<(String, i64)>,
    included: Vec<String>,
}

#[derive(Serialize)]
struct Reviewed {
    version: u8,
    id: String,
    status: String,
    currency: String,
    totals: Vec<(String, i64)>,
    items: Vec<ReviewedItem>,
    agreements: Vec<String>,
    payment: Option<String>,
}

fn string_at(value: &Value, pointer: &str) -> Option<String> {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn totals(value: Option<&Value>) -> Vec<(String, i64)> {
    let mut totals = value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|total| {
            Some((
                total.get("type")?.as_str()?.to_owned(),
                total.get("amount")?.as_i64()?,
            ))
        })
        .collect::<Vec<_>>();
    totals.sort();
    totals
}

fn reviewed_item(line_item: &Value) -> ReviewedItem {
    let mut included = line_item
        .get("included_products")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|product| product.get("title").and_then(Value::as_str))
        .map(str::to_owned)
        .collect::<Vec<_>>();
    included.sort();
    ReviewedItem {
        product: string_at(line_item, "/item/id"),
        name: string_at(line_item, "/item/display_name")
            .or_else(|| string_at(line_item, "/item/common_name")),
        title: string_at(line_item, "/item/title"),
        price: line_item.pointer("/item/price").and_then(Value::as_i64),
        term: line_item
            .pointer("/item/term/number_of_terms")
            .and_then(Value::as_u64)
            .zip(string_at(line_item, "/item/term/term_type")),
        quantity: line_item
            .get("quantity")
            .and_then(Value::as_u64)
            .unwrap_or(1),
        totals: totals(line_item.get("totals")),
        included,
    }
}

fn required_agreement_keys(checkout: &Value) -> Vec<String> {
    let mut keys = checkout
        .get("required_agreements")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|agreement| agreement.get("required").and_then(Value::as_bool) == Some(true))
        .filter_map(|agreement| agreement.get("key").and_then(Value::as_str))
        .filter(|key| !key.trim().is_empty())
        .map(str::to_owned)
        .collect::<Vec<_>>();
    keys.sort();
    keys.dedup();
    keys
}

fn selected_payment_id(checkout: &Value) -> Option<String> {
    checkout
        .pointer("/payment/instruments")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|instrument| instrument.get("selected").and_then(Value::as_bool) == Some(true))
        .and_then(|instrument| instrument.get("id").and_then(Value::as_str))
        .map(str::to_owned)
}

/// The confirmation code for a checkout session, from its JSON form.
///
/// Returns `None` when the session lacks what a customer needs to review (an
/// ID, a currency, or a total), because a code that doesn't cover the total
/// would confirm nothing.
pub(crate) fn confirmation_code(checkout: &Value) -> Option<String> {
    let totals = totals(checkout.get("totals"));
    if !totals.iter().any(|(kind, _)| kind == "total") {
        return None;
    }
    let mut items = checkout
        .get("line_items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(reviewed_item)
        .collect::<Vec<_>>();
    items.sort();
    let reviewed = Reviewed {
        version: FORMAT_VERSION,
        id: string_at(checkout, "/id")?,
        status: string_at(checkout, "/status")?,
        currency: string_at(checkout, "/currency")?,
        totals,
        items,
        agreements: required_agreement_keys(checkout),
        payment: selected_payment_id(checkout),
    };
    let canonical = serde_json::to_vec(&reviewed).ok()?;
    let digest = Sha256::digest(canonical);
    Some(
        digest
            .iter()
            .take(CODE_LEN / 2)
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    )
}

/// The code to show the customer: only a session that is ready to be placed
/// has one worth confirming.
pub(crate) fn code_to_show(checkout: &Value) -> Option<String> {
    if checkout.get("status").and_then(Value::as_str) == Some(READY_STATUS) {
        confirmation_code(checkout)
    } else {
        None
    }
}

/// Adds `confirmation_code` to a checkout's JSON output when the session is
/// ready to be placed, so `--output json` consumers see the same code the
/// human view prints. `checkout` is the session as the API returned it.
pub(crate) fn with_confirmation_code(mut checkout: Value) -> Value {
    if let Some(code) = code_to_show(&checkout)
        && let Some(object) = checkout.as_object_mut()
    {
        object.insert("confirmation_code".to_owned(), Value::String(code));
    }
    checkout
}

/// The session's total and required agreements, for an error that sends the
/// customer back to review. What differs from the earlier review isn't
/// recoverable from a hash, so errors report the current state instead.
pub(crate) fn current_summary(checkout: &Value) -> String {
    let total = crate::shopping::money::format_total(
        checkout.get("totals"),
        checkout.get("currency").and_then(Value::as_str),
    )
    .unwrap_or_else(|| "an unknown total".to_owned());
    let agreements = checkout
        .get("required_agreements")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|agreement| agreement.get("required").and_then(Value::as_bool) == Some(true))
        .filter_map(|agreement| {
            let key = agreement.get("key").and_then(Value::as_str)?;
            Some(
                agreement
                    .get("title")
                    .and_then(Value::as_str)
                    .filter(|title| !title.trim().is_empty())
                    .unwrap_or(key)
                    .to_owned(),
            )
        })
        .collect::<Vec<_>>();
    if agreements.is_empty() {
        format!("Total: {total}.")
    } else {
        format!(
            "Total: {total}. Required agreements: {}.",
            agreements.join(", ")
        )
    }
}

/// Whether `code` is well formed: exactly [`CODE_LEN`] lowercase hex digits.
pub(crate) fn parse_code(code: &str) -> Result<String, String> {
    let code = code.trim();
    if code.len() == CODE_LEN
        && code
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        Ok(code.to_owned())
    } else {
        Err(format!(
            "expected the {CODE_LEN}-character confirmation code printed by `gddy shopping checkout get`"
        ))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn session() -> Value {
        json!({
            "id": "checkout-1",
            "status": "ready_for_complete",
            "currency": "USD",
            "totals": [
                {"type": "subtotal", "amount": 919, "display_text": "Subtotal"},
                {"type": "tax", "amount": 0, "display_text": "Tax"},
                {"type": "fee", "amount": 20, "display_text": "Fees"},
                {"type": "total", "amount": 939, "display_text": "Total"}
            ],
            "line_items": [{
                "id": "line-1",
                "quantity": 1,
                "item": {
                    "id": "domain",
                    "common_name": "example.com",
                    "display_name": "example.com",
                    "price": 919,
                    "title": ".com Domain Registration",
                    "term": {"number_of_terms": 1, "term_type": "YEAR"}
                },
                "totals": [
                    {"type": "subtotal", "amount": 919},
                    {"type": "total", "amount": 919}
                ]
            }],
            "required_agreements": [{
                "key": "universal_terms_and_conditions",
                "required": true,
                "title": "Universal Terms and Conditions",
                "url": "https://example.test/terms"
            }],
            "payment": {"instruments": [{
                "id": "payment-1",
                "selected": true,
                "billing_address": {"street_address": "123 Street St."}
            }]},
            "links": [{"type": "terms_of_service", "url": "https://example.test/terms"}],
            "expires_at": "2026-12-29T00:00:00Z",
            "messages": []
        })
    }

    fn code(checkout: &Value) -> String {
        confirmation_code(checkout).expect("a reviewable session has a code")
    }

    fn object(checkout: &mut Value) -> &mut serde_json::Map<String, Value> {
        checkout.as_object_mut().expect("session is an object")
    }

    #[test]
    fn code_is_sixteen_lowercase_hex_digits() {
        let code = code(&session());
        assert_eq!(code.len(), CODE_LEN);
        assert_eq!(parse_code(&code), Ok(code));
    }

    #[test]
    fn code_is_stable_across_volatile_fields() {
        let reviewed = code(&session());
        let mut later = session();
        let fields = object(&mut later);
        fields.insert("expires_at".to_owned(), json!("2027-01-01T00:00:00Z"));
        fields.insert("links".to_owned(), json!([]));
        fields.insert("messages".to_owned(), json!([{"type": "info"}]));
        fields.insert("continue_url".to_owned(), json!("https://example.test/c"));
        fields.insert("ucp".to_owned(), json!({"version": "2099-01-01"}));
        fields.insert("buyer".to_owned(), json!({"email": "someone@example.test"}));

        assert_eq!(code(&later), reviewed);
    }

    #[test]
    fn code_ignores_payment_details_other_than_the_selected_id() {
        let reviewed = code(&session());
        let mut other = session();
        other["payment"]["instruments"][0]["billing_address"] =
            json!({"street_address": "9 Elsewhere Rd"});
        other["payment"]["instruments"]
            .as_array_mut()
            .expect("instruments")
            .push(json!({"id": "payment-2", "selected": false}));

        assert_eq!(code(&other), reviewed);
    }

    #[test]
    fn code_ignores_the_order_the_api_lists_things_in() {
        let mut first = session();
        first["required_agreements"] = json!([
            {"key": "b_terms", "required": true},
            {"key": "a_terms", "required": true}
        ]);
        first["totals"] = json!([
            {"type": "total", "amount": 939},
            {"type": "fee", "amount": 20},
            {"type": "subtotal", "amount": 919}
        ]);
        first["line_items"] = json!([
            {"quantity": 1, "item": {"id": "domain", "common_name": "a.com", "price": 919}},
            {"quantity": 2, "item": {"id": "domain", "common_name": "b.com", "price": 919}}
        ]);
        let mut second = first.clone();
        second["required_agreements"] = json!([
            {"key": "a_terms", "required": true},
            {"key": "b_terms", "required": true}
        ]);
        second["totals"] = json!([
            {"type": "subtotal", "amount": 919},
            {"type": "total", "amount": 939},
            {"type": "fee", "amount": 20}
        ]);
        second["line_items"] = json!([
            {"quantity": 2, "item": {"id": "domain", "common_name": "b.com", "price": 919}},
            {"quantity": 1, "item": {"id": "domain", "common_name": "a.com", "price": 919}}
        ]);

        assert_eq!(code(&first), code(&second));
    }

    #[test]
    fn code_changes_when_the_total_changes() {
        let reviewed = code(&session());
        let mut repriced = session();
        repriced["totals"][3]["amount"] = json!(1_939);

        assert_ne!(code(&repriced), reviewed);
    }

    #[test]
    fn code_changes_when_only_a_fee_or_tax_changes() {
        let reviewed = code(&session());
        let mut taxed = session();
        taxed["totals"][1]["amount"] = json!(75);
        let mut fee = session();
        fee["totals"][2]["amount"] = json!(0);

        assert_ne!(code(&taxed), reviewed);
        assert_ne!(code(&fee), reviewed);
    }

    #[test]
    fn code_changes_when_the_currency_changes() {
        let reviewed = code(&session());
        let mut other = session();
        other["currency"] = json!("GBP");

        assert_ne!(code(&other), reviewed);
    }

    #[test]
    fn code_changes_when_a_free_item_is_added() {
        let reviewed = code(&session());
        let mut added = session();
        added["line_items"]
            .as_array_mut()
            .expect("line items")
            .push(json!({
                "quantity": 1,
                "item": {"id": "trial", "common_name": "free-trial", "price": 0},
                "totals": [{"type": "total", "amount": 0}]
            }));

        assert_ne!(code(&added), reviewed);
    }

    #[test]
    fn code_changes_when_an_equally_priced_item_is_swapped() {
        let reviewed = code(&session());
        let mut swapped = session();
        swapped["line_items"][0]["item"]["common_name"] = json!("other.com");
        swapped["line_items"][0]["item"]["display_name"] = json!("other.com");

        assert_ne!(code(&swapped), reviewed);
    }

    #[test]
    fn code_changes_when_quantity_or_term_changes() {
        let reviewed = code(&session());
        let mut quantity = session();
        quantity["line_items"][0]["quantity"] = json!(2);
        let mut term = session();
        term["line_items"][0]["item"]["term"]["number_of_terms"] = json!(2);

        assert_ne!(code(&quantity), reviewed);
        assert_ne!(code(&term), reviewed);
    }

    #[test]
    fn code_changes_when_a_required_agreement_is_added() {
        let reviewed = code(&session());
        let mut added = session();
        added["required_agreements"]
            .as_array_mut()
            .expect("agreements")
            .push(json!({"key": "domain_registration", "required": true}));

        assert_ne!(code(&added), reviewed);
    }

    #[test]
    fn code_ignores_optional_agreements() {
        let reviewed = code(&session());
        let mut optional = session();
        optional["required_agreements"]
            .as_array_mut()
            .expect("agreements")
            .push(json!({"key": "marketing", "required": false}));

        assert_eq!(code(&optional), reviewed);
    }

    #[test]
    fn code_changes_when_the_selected_payment_method_changes() {
        let reviewed = code(&session());
        let mut other = session();
        other["payment"]["instruments"][0]["id"] = json!("payment-9");
        let mut none = session();
        none["payment"]["instruments"][0]["selected"] = json!(false);

        assert_ne!(code(&other), reviewed);
        assert_ne!(code(&none), reviewed);
    }

    #[test]
    fn code_changes_when_the_status_changes() {
        let reviewed = code(&session());
        let mut other = session();
        other["status"] = json!("complete_in_progress");

        assert_ne!(code(&other), reviewed);
    }

    #[test]
    fn no_code_without_an_id_currency_or_total() {
        for field in ["id", "currency", "status"] {
            let mut checkout = session();
            object(&mut checkout).remove(field);
            assert_eq!(confirmation_code(&checkout), None, "{field}");
        }
        let mut no_total = session();
        no_total["totals"] = json!([{"type": "subtotal", "amount": 919}]);
        assert_eq!(confirmation_code(&no_total), None);
    }

    #[test]
    fn json_output_carries_the_code_only_when_ready_to_place() {
        let ready = with_confirmation_code(session());
        assert_eq!(ready["confirmation_code"], json!(code(&session())));

        let mut incomplete = session();
        incomplete["status"] = json!("incomplete");
        assert!(
            with_confirmation_code(incomplete)
                .get("confirmation_code")
                .is_none()
        );
    }

    #[test]
    fn the_output_code_does_not_feed_back_into_the_code() {
        let output = with_confirmation_code(session());

        assert_eq!(code(&output), code(&session()));
    }

    #[test]
    fn parse_code_rejects_malformed_codes() {
        assert!(parse_code("").is_err());
        assert!(parse_code("abc").is_err());
        assert!(parse_code("ABCDEF0123456789").is_err());
        assert!(parse_code("zzzzzzzzzzzzzzzz").is_err());
        assert!(parse_code("0123456789abcdef0").is_err());
        assert_eq!(
            parse_code(" 0123456789abcdef "),
            Ok("0123456789abcdef".to_owned())
        );
    }

    #[test]
    fn current_summary_names_the_total_and_agreements() {
        let summary = current_summary(&session());

        assert_eq!(
            summary,
            "Total: USD 9.39. Required agreements: Universal Terms and Conditions."
        );
    }
}

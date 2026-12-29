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
//! (expiry times, messages, generated IDs) can't cause a false mismatch.
//! The legal links the customer is told to read are part of the review. Lists are sorted so the order the API returns them in doesn't matter.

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

/// A product bundled into a line item, identified by everything the customer
/// is shown about it, so a different variant, quantity, or period with the
/// same title doesn't keep the old code.
#[derive(Serialize, PartialEq, Eq, PartialOrd, Ord)]
struct ReviewedIncluded {
    id: Option<String>,
    title: Option<String>,
    quantity: Option<u64>,
    period: Option<(u64, String)>,
}

#[derive(Serialize, PartialEq, Eq, PartialOrd, Ord)]
struct ReviewedItem {
    product: Option<String>,
    common_name: Option<String>,
    display_name: Option<String>,
    title: Option<String>,
    price: Option<i64>,
    term: Option<(u64, String)>,
    quantity: u64,
    /// The purchase-defining input sent back on update, as canonical JSON.
    input: Option<String>,
    totals: Vec<ReviewedTotal>,
    included: Vec<ReviewedIncluded>,
    /// The line item this one is attached to (an add-on belongs to one
    /// purchase), identified by what the customer is shown about it, since
    /// line item IDs are generated.
    parent: Option<ReviewedParent>,
}

/// The purchase an add-on is attached to. Two domains can share a product and
/// have no input, so the names and term tell them apart.
#[derive(Serialize, PartialEq, Eq, PartialOrd, Ord)]
struct ReviewedParent {
    product: Option<String>,
    common_name: Option<String>,
    display_name: Option<String>,
    term: Option<(u64, String)>,
    input: Option<String>,
}

/// A required agreement as the customer is shown it: the key alone isn't
/// enough, because its link or inline terms can change under the same key.
#[derive(Serialize, PartialEq, Eq, PartialOrd, Ord)]
struct ReviewedAgreement {
    key: String,
    url: Option<String>,
    content: Option<String>,
}

#[derive(Serialize)]
struct Reviewed {
    version: u8,
    id: String,
    status: String,
    currency: String,
    totals: Vec<ReviewedTotal>,
    items: Vec<ReviewedItem>,
    agreements: Vec<ReviewedAgreement>,
    /// The `(type, url)` of each link shown for review, such as the terms of
    /// service and privacy policy.
    links: Vec<(String, String)>,
    payment: Option<String>,
}

fn string_at(value: &Value, pointer: &str) -> Option<String> {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .map(str::to_owned)
}

/// One entry of a `totals` list, with the labeled lines that break it down
/// (a fee or tax can change its breakdown while its amount stays the same).
#[derive(Serialize, PartialEq, Eq, PartialOrd, Ord)]
struct ReviewedTotal {
    kind: String,
    amount: i64,
    lines: Vec<(String, i64)>,
}

fn totals(value: Option<&Value>) -> Vec<ReviewedTotal> {
    let mut totals = value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|total| {
            let mut lines = total
                .get("lines")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|line| {
                    (
                        string_at(line, "/display_text").unwrap_or_default(),
                        line.get("amount")
                            .and_then(Value::as_i64)
                            .unwrap_or_default(),
                    )
                })
                .collect::<Vec<_>>();
            lines.sort();
            Some(ReviewedTotal {
                kind: total.get("type")?.as_str()?.to_owned(),
                amount: total.get("amount")?.as_i64()?,
                lines,
            })
        })
        .collect::<Vec<_>>();
    totals.sort();
    totals
}

/// JSON text with object keys sorted at every depth, so the same input always
/// serializes the same way whatever order the API sends its keys in.
fn canonical_json(value: &Value) -> String {
    match value {
        Value::Object(object) => {
            let mut entries = object.iter().collect::<Vec<_>>();
            entries.sort_by_key(|(key, _)| key.as_str());
            let entries = entries
                .into_iter()
                .map(|(key, value)| {
                    format!("{}:{}", Value::String(key.clone()), canonical_json(value))
                })
                .collect::<Vec<_>>();
            format!("{{{}}}", entries.join(","))
        }
        Value::Array(items) => {
            let items = items.iter().map(canonical_json).collect::<Vec<_>>();
            format!("[{}]", items.join(","))
        }
        other => other.to_string(),
    }
}

fn period(value: Option<&Value>) -> Option<(u64, String)> {
    let value = value?;
    Some((
        value.get("count")?.as_u64()?,
        value.get("unit")?.as_str()?.to_owned(),
    ))
}

fn term(line_item: &Value) -> Option<(u64, String)> {
    line_item
        .pointer("/item/term/number_of_terms")
        .and_then(Value::as_u64)
        .zip(string_at(line_item, "/item/term/term_type"))
}

fn reviewed_item(line_item: &Value, line_items: &[Value]) -> ReviewedItem {
    let mut included = line_item
        .get("included_products")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|product| ReviewedIncluded {
            id: string_at(product, "/id"),
            title: string_at(product, "/title"),
            quantity: product.get("quantity").and_then(Value::as_u64),
            period: period(product.get("included_period")),
        })
        .collect::<Vec<_>>();
    included.sort();
    let parent = string_at(line_item, "/parent_id").map(|parent_id| {
        let parent = line_items
            .iter()
            .find(|candidate| string_at(candidate, "/id").as_deref() == Some(parent_id.as_str()));
        ReviewedParent {
            product: parent.and_then(|parent| string_at(parent, "/item/id")),
            common_name: parent.and_then(|parent| string_at(parent, "/item/common_name")),
            display_name: parent.and_then(|parent| string_at(parent, "/item/display_name")),
            term: parent.and_then(term),
            input: parent
                .and_then(|parent| parent.get("input"))
                .filter(|input| !input.is_null())
                .map(canonical_json),
        }
    });
    ReviewedItem {
        product: string_at(line_item, "/item/id"),
        common_name: string_at(line_item, "/item/common_name"),
        display_name: string_at(line_item, "/item/display_name"),
        title: string_at(line_item, "/item/title"),
        price: line_item.pointer("/item/price").and_then(Value::as_i64),
        term: term(line_item),
        quantity: line_item
            .get("quantity")
            .and_then(Value::as_u64)
            .unwrap_or(1),
        input: line_item
            .get("input")
            .filter(|input| !input.is_null())
            .map(canonical_json),
        totals: totals(line_item.get("totals")),
        included,
        parent,
    }
}

fn links(checkout: &Value) -> Vec<(String, String)> {
    let mut links = checkout
        .get("links")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|link| {
            Some((
                string_at(link, "/type").unwrap_or_default(),
                string_at(link, "/url")?,
            ))
        })
        .collect::<Vec<_>>();
    links.sort();
    links.dedup();
    links
}

fn required_agreements(checkout: &Value) -> Vec<ReviewedAgreement> {
    let mut agreements = checkout
        .get("required_agreements")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|agreement| agreement.get("required").and_then(Value::as_bool) == Some(true))
        .filter_map(|agreement| {
            let key = agreement.get("key").and_then(Value::as_str)?;
            (!key.trim().is_empty()).then(|| ReviewedAgreement {
                key: key.to_owned(),
                url: string_at(agreement, "/url"),
                content: string_at(agreement, "/content"),
            })
        })
        .collect::<Vec<_>>();
    agreements.sort();
    agreements.dedup();
    agreements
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
    if !totals.iter().any(|total| total.kind == "total") {
        return None;
    }
    let line_items = checkout
        .get("line_items")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let mut items = line_items
        .iter()
        .map(|line_item| reviewed_item(line_item, line_items))
        .collect::<Vec<_>>();
    items.sort();
    let reviewed = Reviewed {
        version: FORMAT_VERSION,
        id: string_at(checkout, "/id")?,
        status: string_at(checkout, "/status")?,
        currency: string_at(checkout, "/currency")
            .filter(|currency| !currency.trim().is_empty())?,
        totals,
        items,
        agreements: required_agreements(checkout),
        links: links(checkout),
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
    fn code_changes_when_either_name_changes_on_its_own() {
        let reviewed = code(&session());
        let mut common = session();
        common["line_items"][0]["item"]["common_name"] = json!("other.com");
        let mut display = session();
        display["line_items"][0]["item"]["display_name"] = json!("other.com");

        assert_ne!(code(&common), reviewed, "common_name alone");
        assert_ne!(code(&display), reviewed, "display_name alone");
    }

    #[test]
    fn code_changes_when_the_line_item_input_changes() {
        let mut with_input = session();
        with_input["line_items"][0]["input"] = json!({"type": "domain", "name": "a.com"});
        let reviewed = code(&with_input);
        let mut changed = with_input.clone();
        changed["line_items"][0]["input"]["name"] = json!("b.com");

        assert_ne!(code(&changed), reviewed);
        assert_ne!(
            code(&session()),
            reviewed,
            "adding an input changes the code"
        );
    }

    #[test]
    fn code_ignores_the_key_order_of_the_line_item_input() {
        let mut first = session();
        first["line_items"][0]["input"] =
            serde_json::from_str(r#"{"type":"domain","opts":{"b":1,"a":2},"name":"a.com"}"#)
                .expect("json");
        let mut second = session();
        second["line_items"][0]["input"] =
            serde_json::from_str(r#"{"name":"a.com","opts":{"a":2,"b":1},"type":"domain"}"#)
                .expect("json");

        assert_eq!(code(&first), code(&second));
    }

    #[test]
    fn code_changes_when_an_included_product_changes_under_the_same_title() {
        let included = |id: &str, quantity: u64, count: u64, unit: &str| {
            let mut checkout = session();
            checkout["line_items"][0]["included_products"] = json!([{
                "id": id,
                "title": "Standard SSL",
                "quantity": quantity,
                "included_period": {"count": count, "unit": unit}
            }]);
            checkout
        };
        let reviewed = code(&included("variant-1", 1, 1, "year"));

        assert_ne!(
            code(&included("variant-2", 1, 1, "year")),
            reviewed,
            "variant"
        );
        assert_ne!(
            code(&included("variant-1", 2, 1, "year")),
            reviewed,
            "quantity"
        );
        assert_ne!(
            code(&included("variant-1", 1, 2, "year")),
            reviewed,
            "period count"
        );
        assert_ne!(
            code(&included("variant-1", 1, 1, "month")),
            reviewed,
            "period unit"
        );
        assert_ne!(code(&session()), reviewed, "a removed included product");
    }

    #[test]
    fn code_changes_when_an_agreement_changes_under_the_same_key() {
        let agreement = |url: Option<&str>, content: Option<&str>| {
            let mut checkout = session();
            checkout["required_agreements"] = json!([{
                "key": "terms",
                "required": true,
                "url": url,
                "content": content
            }]);
            checkout
        };
        let reviewed = code(&agreement(Some("https://example.test/terms-v1"), None));

        assert_ne!(
            code(&agreement(Some("https://example.test/terms-v2"), None)),
            reviewed,
            "url"
        );
        let inline = code(&agreement(None, Some("You agree to X.")));
        assert_ne!(
            code(&agreement(None, Some("You agree to Y."))),
            inline,
            "content"
        );
        assert_ne!(inline, reviewed);
    }

    #[test]
    fn code_changes_when_a_legal_link_changes() {
        let reviewed = code(&session());
        let mut changed = session();
        changed["links"] =
            json!([{"type": "terms_of_service", "url": "https://example.test/new-terms"}]);
        assert_ne!(code(&changed), reviewed);
        changed["links"] = json!([]);
        assert_ne!(code(&changed), reviewed);
    }

    #[test]
    fn code_changes_when_an_add_on_moves_to_another_purchase() {
        let with_add_on = |parent: &str| {
            let mut checkout = session();
            let line_items = checkout["line_items"]
                .as_array_mut()
                .expect("line items are an array");
            let mut second = line_items[0].clone();
            second["id"] = json!("line-2");
            second["item"]["common_name"] = json!("two.example");
            second["item"]["display_name"] = json!("two.example");
            let mut add_on = line_items[0].clone();
            add_on["id"] = json!("line-3");
            add_on["item"]["id"] = json!("privacy");
            add_on["input"] = Value::Null;
            add_on["parent_id"] = json!(parent);
            line_items.push(second);
            line_items.push(add_on);
            checkout
        };
        assert_eq!(code(&with_add_on("line-1")), code(&with_add_on("line-1")));
        assert_ne!(code(&with_add_on("line-1")), code(&with_add_on("line-2")));
    }

    #[test]
    fn code_changes_when_a_fee_breakdown_changes_but_its_amount_does_not() {
        let with_lines = |lines: Value| {
            let mut checkout = session();
            checkout["totals"][2]["lines"] = lines;
            checkout
        };
        let reviewed = code(&with_lines(json!([
            {"display_text": "ICANN fee", "amount": 18},
            {"display_text": "Processing", "amount": 2}
        ])));
        assert_ne!(
            code(&with_lines(json!([
                {"display_text": "ICANN fee", "amount": 15},
                {"display_text": "Processing", "amount": 5}
            ]))),
            reviewed
        );
    }

    #[test]
    fn no_code_for_a_blank_currency() {
        let mut checkout = session();
        checkout["currency"] = json!("  ");
        assert_eq!(confirmation_code(&checkout), None);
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

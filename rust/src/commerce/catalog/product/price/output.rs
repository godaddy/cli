//! What the price commands print: amounts as plain decimals in their currency
//! (`19.99`, not the `1999` the API counts in), and whether the price is a sale.

use cli_engine::TableColumn;
use serde::Serialize;

use crate::{
    commerce::catalog::client::Price, currency::format_minor_units, output_schema::output_schema,
};

/// One price of a variant.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PriceView {
    pub(super) id: String,
    pub(super) variant_id: String,
    pub(super) currency: String,
    pub(super) price: String,
    pub(super) compare_at_price: Option<String>,
    pub(super) on_sale: bool,
    pub(super) created_at: String,
    pub(super) updated_at: String,
}

impl PriceView {
    pub(super) fn new(price: Price, variant_id: &str) -> Self {
        // A compare-at amount is shown in its own currency, and is a sale only
        // beside a price in the same one: `1999` in another currency is not the
        // price's `1999`.
        let compare_at_price = price
            .compare_at
            .zip(price.compare_at_currency.as_deref())
            .map(|(amount, currency)| format_minor_units(amount, currency));
        let on_sale = price.compare_at_currency.as_deref() == Some(price.currency.as_str());
        Self {
            price: format_minor_units(price.amount, &price.currency),
            compare_at_price,
            on_sale,
            id: price.id,
            variant_id: variant_id.to_owned(),
            currency: price.currency,
            created_at: price.created_at,
            updated_at: price.updated_at,
        }
    }
}

// What `set` and `remove` print: the price as it now is, or with `--dry-run`
// what would change.
output_schema!(PriceChange {
    "action": "string";
    "variantId": "string";
    "id": "string", optional;
    "currency": "string";
    "price": "string", optional;
    "compareAtPrice": "string", optional;
    "clearsCompareAt": "bool", optional;
    "changesCurrencyFrom": "string", optional;
    "onSale": "bool", optional;
    "createdAt": "string", optional;
    "updatedAt": "string", optional;
});

/// The columns for a change a person reads; each is left out when the output has
/// no value for it, since a preview and a change carry different things.
pub(super) fn change_columns() -> Vec<TableColumn> {
    let optional =
        |field: &str, header: &str| TableColumn::new(field, header).hide_when_empty(true);
    vec![
        optional("action", "Action"),
        optional("variantId", "Variant"),
        optional("currency", "Currency"),
        optional("price", "Price"),
        optional("compareAtPrice", "Compare-at"),
        optional("clearsCompareAt", "Ends sale"),
        optional("changesCurrencyFrom", "Changes currency from"),
        optional("onSale", "On sale"),
        optional("id", "Price ID"),
        optional("createdAt", "Created"),
        optional("updatedAt", "Updated"),
    ]
}

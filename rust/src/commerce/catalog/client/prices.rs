//! The client's price operations. A variant has at most one price, in one
//! currency: the API refuses a second.
//!
//! The API counts money as a `Float` of minor units. Whole numbers are exact in
//! one up to 2^53 - 1, so an amount is read back as an `i64` only when it is a
//! whole number in that range; anything else is an answer that cannot be used,
//! never one that is rounded into a price.

use cli_engine::{CliCoreError, Result};

use super::{
    CatalogClient, PriceClearCompareAt, PriceCreate, PriceFind, PriceRemove, PriceUpdate,
    malformed, request_refused,
};
use crate::{
    commerce::catalog::operations::{
        price_clear_compare_at, price_create, price_find, price_remove, price_update,
    },
    currency::MAX_MINOR_UNITS,
};

/// One price of a variant, in one currency, in minor units.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::commerce::catalog) struct Price {
    pub(in crate::commerce::catalog) id: String,
    pub(in crate::commerce::catalog) currency: String,
    pub(in crate::commerce::catalog) amount: i64,
    /// The compare-at amount, only when it is above zero: the API treats zero
    /// and less as no sale, so they are no compare-at price here either.
    pub(in crate::commerce::catalog) compare_at: Option<i64>,
    /// The currency the compare-at amount is in. It is the price's own currency
    /// when the API keeps them together, which it does; it is kept so that an
    /// amount in another currency is never compared with, or shown as, the price's.
    pub(in crate::commerce::catalog) compare_at_currency: Option<String>,
    pub(in crate::commerce::catalog) created_at: String,
    pub(in crate::commerce::catalog) updated_at: String,
}

/// A price amount from the API as minor units: a whole number from 0 to
/// [`MAX_MINOR_UNITS`].
fn amount_from(value: f64) -> Result<i64> {
    if value.is_finite() && value.fract() == 0.0 && (0.0..=MAX_MINOR_UNITS as f64).contains(&value)
    {
        Ok(value as i64)
    } else {
        Err(malformed("it gave a price that is not a whole amount"))
    }
}

/// A [`Price`] from each operation's own type for the same selection.
macro_rules! price_from {
    ($($node:ty),+ $(,)?) => {$(
        impl TryFrom<$node> for Price {
            type Error = CliCoreError;

            fn try_from(node: $node) -> Result<Self> {
                // Zero or less is no sale, as the API reads it.
                let (compare_at, compare_at_currency) = match node.compare_at_value {
                    Some(money) if money.value > 0.0 => {
                        (Some(amount_from(money.value)?), Some(money.currency_code))
                    }
                    _ => (None, None),
                };
                Ok(Self {
                    id: node.id,
                    currency: node.value.currency_code,
                    amount: amount_from(node.value.value)?,
                    compare_at,
                    compare_at_currency,
                    created_at: node.created_at,
                    updated_at: node.updated_at,
                })
            }
        }
    )+};
}

price_from!(
    price_clear_compare_at::PriceClearCompareAtUpdateSkuPrice,
    price_find::PriceFindSkuPricesEdgesNode,
    price_create::PriceCreateCreateSkuPrice,
    price_update::PriceUpdateUpdateSkuPrice,
);

impl CatalogClient {
    /// A variant's price, or `None` when it has none.
    pub(in crate::commerce::catalog) async fn find_price(
        &self,
        variant_id: &str,
    ) -> Result<Option<Price>> {
        let data = self
            .send::<PriceFind>(
                price_find::Variables {
                    sku_id: variant_id.to_owned(),
                },
                &["skuPrices.edges"],
                request_refused,
            )
            .await?;
        // An edge that is not described is not "no price": reading it that way
        // would have `set` add a second price, and `remove` say there is none.
        let mut edges = data
            .sku_prices
            .and_then(|page| page.edges)
            .unwrap_or_default()
            .into_iter();
        match edges.next() {
            None => Ok(None),
            Some(Some(price_find::PriceFindSkuPricesEdges { node: Some(node) })) => {
                Price::try_from(node).map(Some)
            }
            Some(_) => Err(malformed("it listed a price without describing it")),
        }
    }

    /// Gives a variant a price in `currency`. `None` when the store has no
    /// variant with that id.
    pub(in crate::commerce::catalog) async fn create_price(
        &self,
        variant_id: &str,
        currency: &str,
        amount: i64,
        compare_at: Option<i64>,
    ) -> Result<Option<Price>> {
        let money = |value: i64| price_create::SimpleMoneyInput {
            currency_code: currency.to_owned(),
            value: value as f64,
        };
        let data = self
            .exchange::<PriceCreate>(
                price_create::Variables {
                    input: price_create::MutationCreateSkuPriceInput {
                        sku_id: variant_id.to_owned(),
                        value: money(amount),
                        compare_at_value: compare_at.map(money),
                    },
                },
                &["createSkuPrice"],
                request_refused,
                true,
            )
            .await?;
        data.and_then(|data| data.create_sku_price)
            .map(Price::try_from)
            .transpose()
    }

    /// Changes a price's amount and currency, and its compare-at amount when one
    /// is given. `None` when the store has no price with that id.
    pub(in crate::commerce::catalog) async fn update_price(
        &self,
        price_id: &str,
        currency: &str,
        amount: i64,
        compare_at: Option<i64>,
    ) -> Result<Option<Price>> {
        let money = |value: i64| price_update::SimpleMoneyInput {
            currency_code: currency.to_owned(),
            value: value as f64,
        };
        let data = self
            .exchange::<PriceUpdate>(
                price_update::Variables {
                    id: price_id.to_owned(),
                    input: price_update::MutationUpdateSkuPriceInput {
                        value: Some(money(amount)),
                        compare_at_value: compare_at.map(money),
                    },
                },
                &["updateSkuPrice"],
                request_refused,
                true,
            )
            .await?;
        data.and_then(|data| data.update_sku_price)
            .map(Price::try_from)
            .transpose()
    }

    /// Changes a price's amount and currency and ends its compare-at price, so
    /// the variant is no longer on sale. `None` when the store has no price with
    /// that id.
    pub(in crate::commerce::catalog) async fn update_price_ending_sale(
        &self,
        price_id: &str,
        currency: &str,
        amount: i64,
    ) -> Result<Option<Price>> {
        let data = self
            .exchange::<PriceClearCompareAt>(
                price_clear_compare_at::Variables {
                    id: price_id.to_owned(),
                    value: price_clear_compare_at::SimpleMoneyInput {
                        currency_code: currency.to_owned(),
                        value: amount as f64,
                    },
                },
                &["updateSkuPrice"],
                request_refused,
                true,
            )
            .await?;
        data.and_then(|data| data.update_sku_price)
            .map(Price::try_from)
            .transpose()
    }

    /// Takes the prices with these ids off a variant. `false` when the store has
    /// no variant with that id.
    pub(in crate::commerce::catalog) async fn remove_prices(
        &self,
        variant_id: &str,
        price_ids: Vec<String>,
    ) -> Result<bool> {
        let data = self
            .exchange::<PriceRemove>(
                price_remove::Variables {
                    id: variant_id.to_owned(),
                    input: price_remove::MutationRemovePricesFromSkuInput { price_ids },
                },
                &["removePricesFromSku"],
                request_refused,
                true,
            )
            .await?;
        Ok(data.and_then(|data| data.remove_prices_from_sku).is_some())
    }
}

//! `gddy commerce catalog product price set` — give a variant a price, or change
//! the one it has.
//!
//! A variant has one price, in one currency: the API refuses to add a second, even
//! in another currency. It has one mutation to add a price and another to change
//! it, so `set` looks for the variant's price first and uses the one that fits. It
//! is the same command either way, and the output says which it was.

use std::future::Future;

use cli_engine::{CliCoreError, CommandResult, CommandSpec, Result, RuntimeCommandSpec, Tier};
use serde_json::{Map, Value, to_value};

use super::{
    fields::{compare_at_below_price, parse_amount, parse_currency},
    output::{PriceChange, PriceView, change_columns},
};
use crate::{
    commerce::{
        catalog::{
            client::{CatalogClient, Price},
            connect,
            product::variant::{parse_variant_id, variant_not_found},
        },
        store::StoreIdArg,
    },
    currency::format_minor_units,
    error::GddyError,
    scopes::COMMERCE_PRODUCT_WRITE,
};

#[derive(Debug, Clone, clap::Args)]
struct SetArgs {
    #[command(flatten)]
    store: StoreIdArg,

    /// The variant to price, as listed by
    /// `gddy commerce catalog product variant list`.
    #[arg(value_name = "VARIANT_ID")]
    variant_id: String,

    /// The price, as a plain number in the currency: 19.99 for USD, 1999 for JPY.
    #[arg(value_name = "AMOUNT", allow_hyphen_values = true)]
    amount: String,

    /// The currency of the price, as an ISO 4217 code such as USD.
    #[arg(long, value_name = "CODE", value_parser = parse_currency)]
    currency: String,

    /// The price before a sale. A variant is on sale while this is above zero.
    /// It has to be at least the price.
    #[arg(long, value_name = "AMOUNT", allow_hyphen_values = true)]
    compare_at: Option<String>,

    /// End the sale by removing the compare-at price.
    #[arg(long, conflicts_with = "compare_at")]
    clear_compare_at: bool,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<SetArgs, _, _, _>(
        CommandSpec::from_args::<SetArgs>("set", "Set a variant's price")
            .with_long(
                "Sets a variant's price. A variant has one price, in one \
                currency.\n\
                \n\
                Giving a different currency than the variant's price is in \
                changes the price to it, and ends its compare-at price, since \
                that amount was in the old currency. Use --dry-run to see \
                this first.\n\
                \n\
                To signal that a variant is on sale, use --compare-at to set \
                the price before the sale. Setting only the price leaves an \
                existing compare-at price as it is, and it is refused if the new \
                price is above it. --clear-compare-at ends the sale.\n\
                \n\
                To find the variant's id to use for setting prices, use \
                `gddy commerce catalog product variant list <product-id>`.\n\
                \n\
                Examples:\n \
                gddy commerce catalog product price set 6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b 19.99 --currency USD\n  \
                gddy commerce catalog product price set 6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b 15 --currency USD --compare-at 19.99\n  \
                gddy commerce catalog product price set 6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b 19.99 --currency USD --clear-compare-at",
            )
            .with_system("commerce")
            .with_tier(Tier::Mutate)
            .mutates(true)
            .handles_dry_run(true)
            .with_output_schema::<PriceChange>()
            .with_view(change_columns())
            .with_scopes(&[COMMERCE_PRODUCT_WRITE]),
        |ctx, args: SetArgs| async move {
            set(&args, &ctx.middleware.env, ctx.dry_run(), || {
                connect(&ctx, &args.store, &[COMMERCE_PRODUCT_WRITE])
            })
            .await
        },
    )
}

/// What a `set` asks for, with its amounts read.
struct Request {
    amount: i64,
    /// The compare-at price that was given.
    compare_at: Option<i64>,
}

/// What `set` does to the compare-at price, given the one the variant has now.
enum Compare {
    /// Leave it as it is.
    Keep,
    /// Make it this.
    Set(i64),
    /// End the sale. The API takes a compare-at price of 0 for none.
    Clear,
}

impl Request {
    /// The amounts of `args`, read in `args.currency`. A compare-at price below
    /// the price is refused here, before anything is requested.
    fn read(args: &SetArgs) -> Result<Self> {
        let amount = parse_amount("the amount", &args.amount, &args.currency)?;
        let compare_at = args
            .compare_at
            .as_deref()
            .map(|text| parse_amount("--compare-at", text, &args.currency))
            .transpose()?;
        if let Some(compare_at) = compare_at.filter(|compare_at| *compare_at < amount) {
            return Err(compare_at_below_price(compare_at, amount, &args.currency));
        }
        Ok(Self { amount, compare_at })
    }

    /// What to do to the compare-at price of `existing`, the variant's price now.
    /// One that stays has to be at least the new price, so a price raised past it
    /// is refused and not left as a "sale" that costs more than it did. One that
    /// is in another currency than the price, or than the price is being set in,
    /// cannot stay: an amount means something else in another currency, so it is
    /// ended, and never compared with the new price.
    fn compare(&self, args: &SetArgs, existing: Option<&Price>) -> Result<Compare> {
        if let Some(compare_at) = self.compare_at {
            return Ok(Compare::Set(compare_at));
        }
        let Some(price) = existing else {
            return Ok(Compare::Keep);
        };
        let Some(kept) = price.compare_at else {
            return Ok(Compare::Keep);
        };
        let same_currency = price.currency == args.currency
            && price.compare_at_currency.as_deref() == Some(args.currency.as_str());
        if args.clear_compare_at || !same_currency {
            return Ok(Compare::Clear);
        }
        if kept < self.amount {
            return Err(compare_at_below_price(kept, self.amount, &args.currency));
        }
        Ok(Compare::Keep)
    }
}

/// What `set` does, with the way it reaches the API passed in so a test can see
/// that a bad id, amount or currency is refused before anything is requested.
/// Under `--dry-run` the price is looked for and nothing is changed.
async fn set<F, Fut>(args: &SetArgs, env: &str, dry_run: bool, connect: F) -> Result<CommandResult>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<CatalogClient>>,
{
    let store_flag = args.store.store_id.as_deref();
    let variant_id = parse_variant_id(&args.variant_id, store_flag)?;
    let request = Request::read(args)?;
    let client = connect().await?;
    let existing = client.find_price(&variant_id).await?;
    let compare = request.compare(args, existing.as_ref())?;

    if dry_run {
        if existing.is_none() {
            // A variant that is not there has no prices either, and the real run
            // would be refused.
            client
                .get_variant(&variant_id)
                .await?
                .ok_or_else(|| variant_not_found(&variant_id, env, store_flag))?;
        }
        return Ok(preview(
            args,
            &variant_id,
            &request,
            &compare,
            existing.as_ref(),
        ));
    }

    let (action, price) = match existing {
        Some(existing) => {
            let updated = match compare {
                Compare::Clear => {
                    client
                        .update_price_ending_sale(&existing.id, &args.currency, request.amount)
                        .await?
                }
                Compare::Keep => {
                    client
                        .update_price(&existing.id, &args.currency, request.amount, None)
                        .await?
                }
                Compare::Set(amount) => {
                    client
                        .update_price(&existing.id, &args.currency, request.amount, Some(amount))
                        .await?
                }
            }
            .ok_or_else(price_vanished)?;
            ("updated", updated)
        }
        None => {
            let compare_at = match compare {
                Compare::Set(amount) => Some(amount),
                Compare::Keep | Compare::Clear => None,
            };
            let created = client
                .create_price(&variant_id, &args.currency, request.amount, compare_at)
                .await?
                .ok_or_else(|| variant_not_found(&variant_id, env, store_flag))?;
            ("created", created)
        }
    };
    let mut data = match to_value(PriceView::new(price, &variant_id)) {
        Ok(Value::Object(data)) => data,
        _ => return Err(not_shown()),
    };
    data.insert("action".to_owned(), Value::from(action));
    Ok(CommandResult::new(Value::Object(data)))
}

/// What a `--dry-run` prints: what would be done, to which price, with the
/// amounts as they would be stored.
fn preview(
    args: &SetArgs,
    variant_id: &str,
    request: &Request,
    compare: &Compare,
    existing: Option<&Price>,
) -> CommandResult {
    let show = |amount: i64| Value::from(format_minor_units(amount, &args.currency));
    let mut data = Map::new();
    data.insert(
        "action".to_owned(),
        Value::from(if existing.is_some() {
            "dry-run: would update price"
        } else {
            "dry-run: would add price"
        }),
    );
    data.insert("variantId".to_owned(), Value::from(variant_id));
    data.insert("currency".to_owned(), Value::from(args.currency.as_str()));
    data.insert("price".to_owned(), show(request.amount));
    match compare {
        Compare::Set(amount) => {
            data.insert("compareAtPrice".to_owned(), show(*amount));
        }
        Compare::Clear => {
            data.insert("clearsCompareAt".to_owned(), Value::from(true));
        }
        Compare::Keep => {}
    }
    if let Some(existing) = existing {
        data.insert("id".to_owned(), Value::from(existing.id.as_str()));
        if existing.currency != args.currency {
            data.insert(
                "changesCurrencyFrom".to_owned(),
                Value::from(existing.currency.as_str()),
            );
        }
    }
    CommandResult::new(Value::Object(data)).with_dry_run()
}

/// The error for a price that was there a moment ago and is not now.
fn price_vanished() -> CliCoreError {
    GddyError::not_found("the variant's price was removed while it was being changed")
        .with_fix("Run the command again.")
        .with_system("commerce")
        .into_cli_error()
}

fn not_shown() -> CliCoreError {
    GddyError::unexpected("the price could not be shown")
        .with_system("commerce")
        .into_cli_error()
}

#[cfg(test)]
mod tests;

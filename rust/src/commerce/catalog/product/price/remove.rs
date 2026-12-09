//! `gddy commerce catalog product price remove` — take a variant's price away.

use std::future::Future;

use cli_engine::{CliCoreError, CommandResult, CommandSpec, Result, RuntimeCommandSpec, Tier};
use serde_json::{Value, json};

use super::output::{PriceChange, change_columns};
use crate::{
    commerce::{
        catalog::{
            client::CatalogClient,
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
struct RemoveArgs {
    #[command(flatten)]
    store: StoreIdArg,

    /// The variant whose price to remove, as listed by
    /// `gddy commerce catalog product variant list`.
    #[arg(value_name = "VARIANT_ID")]
    variant_id: String,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<RemoveArgs, _, _, _>(
        CommandSpec::from_args::<RemoveArgs>("remove", "Remove a variant's price")
            .with_long(
                "Removes a variant's price, compare-at price and all, so it has \
                no price. To end only a sale, use `price set <variant-id> \
                <amount> --currency <code> --clear-compare-at`.\n\
                \n\
                Examples:\n  \
                gddy commerce catalog product price remove 6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b",
            )
            .with_system("commerce")
            .with_tier(Tier::Mutate)
            .mutates(true)
            .handles_dry_run(true)
            .with_output_schema::<PriceChange>()
            .with_view(change_columns())
            .with_scopes(&[COMMERCE_PRODUCT_WRITE]),
        |ctx, args: RemoveArgs| async move {
            remove(&args, &ctx.middleware.env, ctx.dry_run(), || {
                connect(&ctx, &args.store, &[COMMERCE_PRODUCT_WRITE])
            })
            .await
        },
    )
}

/// What `remove` does, with the way it reaches the API passed in so a test can
/// see that a bad id is refused before anything is requested. Under `--dry-run`
/// the price is looked for and nothing is removed.
async fn remove<F, Fut>(
    args: &RemoveArgs,
    env: &str,
    dry_run: bool,
    connect: F,
) -> Result<CommandResult>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<CatalogClient>>,
{
    let store_flag = args.store.store_id.as_deref();
    let variant_id = parse_variant_id(&args.variant_id, store_flag)?;
    let client = connect().await?;
    let Some(price) = client.find_price(&variant_id).await? else {
        // Tell a variant that is not there from one with no price in the currency.
        client
            .get_variant(&variant_id)
            .await?
            .ok_or_else(|| variant_not_found(&variant_id, env, store_flag))?;
        return Err(no_price(&variant_id));
    };
    let mut data = json!({
        "variantId": variant_id,
        "currency": price.currency,
        "id": price.id,
        "price": format_minor_units(price.amount, &price.currency),
    });
    if let (Some(compare_at), Some(currency), Some(fields)) = (
        price.compare_at,
        price.compare_at_currency.as_deref(),
        data.as_object_mut(),
    ) {
        fields.insert(
            "compareAtPrice".to_owned(),
            Value::from(format_minor_units(compare_at, currency)),
        );
    }
    if dry_run {
        data["action"] = Value::from("dry-run: would remove price");
        return Ok(CommandResult::new(data).with_dry_run());
    }
    if !client
        .remove_prices(&variant_id, vec![price.id.clone()])
        .await?
    {
        return Err(variant_not_found(&variant_id, env, store_flag));
    }
    data["action"] = Value::from("removed");
    Ok(CommandResult::new(data))
}

/// The error for a variant with no price.
fn no_price(variant_id: &str) -> CliCoreError {
    GddyError::not_found(format!("variant {variant_id:?} has no price"))
        .with_fix("Give it one with `gddy commerce catalog product price set`.")
        .with_system("commerce")
        .into_cli_error()
}

#[cfg(test)]
mod tests;

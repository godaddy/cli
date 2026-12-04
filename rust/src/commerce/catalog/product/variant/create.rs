//! `gddy commerce catalog product variant create` — add a variant to a product.

use std::future::Future;

use cli_engine::{CliCoreError, CommandResult, CommandSpec, Result, RuntimeCommandSpec, Tier};
use serde_json::to_value;

use super::{
    fields::{parse_code, parse_status, parse_unit, parse_weight},
    output::VariantDetail,
    result::{ChangeResult, Detail, change_columns, changed, preview},
};
use crate::{
    commerce::{
        catalog::{
            client::{CatalogClient, VariantBatchFailure},
            connect,
            operations::variant_create::CreateSKUInput,
            product::{
                fields::{parse_handle, parse_name},
                get::{named_store, parse_product_id, product_not_found},
            },
        },
        store::StoreIdArg,
    },
    error::GddyError,
    scopes::COMMERCE_PRODUCT_WRITE,
};

#[derive(Debug, Clone, clap::Args)]
struct CreateArgs {
    #[command(flatten)]
    store: StoreIdArg,

    /// The product to add the variant to, as listed by `gddy commerce catalog
    /// product list`.
    #[arg(value_name = "PRODUCT_ID")]
    product_id: String,

    /// The variant's name, as customers see it, for example "Medium".
    #[arg(long, value_name = "NAME", value_parser = parse_name)]
    name: String,

    /// The variant's own code (1 to 128 letters, digits, `-` and `_`). The API
    /// generates this if it's omitted. Codes are unique across the store.
    #[arg(long, value_name = "CODE", value_parser = parse_code)]
    code: Option<String>,

    /// A short handle for the variant: lowercase letters, digits, `-` and `_`.
    /// This is generated from the name when not specified. Handles are unique
    /// across the store, so two variants with the same name each need a
    /// --handle.
    #[arg(long, value_name = "HANDLE", value_parser = parse_handle)]
    handle: Option<String>,

    /// A description of the variant.
    #[arg(long, value_name = "TEXT")]
    description: Option<String>,

    /// Whether the variant is in a draft, active, or archived state.
    #[arg(long, value_name = "STATUS", value_parser = parse_status)]
    status: Option<String>,

    /// The variant's weight, in the unit given with --weight-unit.
    #[arg(long, value_name = "WEIGHT", value_parser = parse_weight, requires = "weight_unit")]
    weight: Option<f64>,

    /// The unit of the weight: kg, gr, lb or oz.
    #[arg(long, value_name = "UNIT", value_parser = parse_unit, requires = "weight")]
    weight_unit: Option<String>,

    /// Whether the variant is shipped: true or false.
    #[arg(long, value_name = "BOOL")]
    ships: Option<bool>,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<CreateArgs, _, _, _>(
        CommandSpec::from_args::<CreateArgs>("create", "Add a variant to a product")
            .with_long(
                "Adds a variant to a product, meaning a version of the product \
                that can be selected for purchase, such as a specific size or \
                color. A variant needs a name. Its code and handle are made for you \
                if you leave them off, or you can give your own. Prices and \
                stock are added separately.\n\
                \n\
                Examples:\n  \
                gddy commerce catalog product variant create 6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b --name Medium\n  \
                gddy commerce catalog product variant create 6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b --name Large --code TEE-L --weight 0.3 --weight-unit kg",
            )
            .with_system("commerce")
            .with_tier(Tier::Mutate)
            .mutates(true)
            .handles_dry_run(true)
            .with_output_schema::<ChangeResult>()
            .with_view(change_columns())
            .with_scopes(&[COMMERCE_PRODUCT_WRITE]),
        |ctx, args: CreateArgs| async move {
            create(&args, &ctx.middleware.env, ctx.dry_run(), || {
                connect(&ctx, &args.store, &[COMMERCE_PRODUCT_WRITE])
            })
            .await
        },
    )
}

/// What `create` sends: only what the person gave, so the API's own defaults apply
/// to everything else. `shipping` is the API's flag that it is switched off, which
/// is the opposite of `--ships`.
fn input(args: &CreateArgs, product_id: &str) -> CreateSKUInput {
    CreateSKUInput {
        sku_group_id: Some(product_id.to_owned()),
        label: args.name.clone(),
        code: args.code.clone(),
        name: args.handle.clone(),
        description: args.description.clone(),
        status: args.status.clone(),
        weight: args.weight,
        unit_of_weight: args.weight_unit.clone(),
        disable_shipping: args.ships.map(|ships| !ships),
        ..CreateSKUInput::default()
    }
}

/// The details a preview lists, in the order the flags are shown.
fn details(args: &CreateArgs) -> Vec<Detail<'static>> {
    vec![
        ("name", Some(args.name.clone())),
        ("code", args.code.clone()),
        ("handle", args.handle.clone()),
        ("description", args.description.clone()),
        ("status", args.status.clone()),
        ("weight", args.weight.map(|weight| weight.to_string())),
        ("weightUnit", args.weight_unit.clone()),
        ("ships", args.ships.map(|ships| ships.to_string())),
    ]
}

/// The columns the recovery advice asks `variant list` for: enough to tell a variant
/// from another of the same name, which is what the code and the handle are for.
const SHOW_TO_TELL_APART: &str = "id,code,name,handle";

/// The error for a create whose outcome is not known: the cause, and how to find out
/// whether the variant exists before trying again. A variant is found by listing
/// the product's variants, by the code if one was given and else by the name.
fn maybe_created(
    cause: CliCoreError,
    name: &str,
    code: Option<&str>,
    handle: Option<&str>,
    product_id: &str,
    store_flag: Option<&str>,
) -> CliCoreError {
    // The most specific thing the person gave: a code and a handle are each unique
    // across the store, and a name is not, so an existing variant of the same name
    // is not the one that was being created.
    let find = match (code, handle) {
        (Some(code), _) => format!("the variant with code {code}"),
        (None, Some(handle)) => format!("the variant with handle {handle}"),
        (None, None) => format!("a variant named {name:?}"),
    };
    // The handle is not in the list by default, so the command asks for it.
    let list = named_store(
        &format!(
            "gddy commerce catalog product variant list {product_id} --fields {SHOW_TO_TELL_APART}"
        ),
        store_flag,
    );
    // What went wrong is the cause's to say, and it is not repeated here: it is the
    // one thing about this failure that does not help, and it can carry detail that
    // belongs in a debug trace. What matters is that the outcome is not known.
    let _ = cause;
    GddyError::unexpected(
        "the variant may or may not have been created: the answer was lost or could not be read",
    )
    .with_fix(format!(
        "Do not run create again yet. Check whether it exists with: {list}, looking for {find}. \
         Create it only if it is not there."
    ))
    .with_system("commerce")
    .into_cli_error()
}

/// What `create` does, with the way it reaches the API passed in so a test can see
/// that a bad product id is refused before anything is requested. Under
/// `--dry-run` the product is read, since the real run needs it to be there, and
/// nothing is created.
async fn create<F, Fut>(
    args: &CreateArgs,
    env: &str,
    dry_run: bool,
    connect: F,
) -> Result<CommandResult>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<CatalogClient>>,
{
    let store_flag = args.store.store_id.as_deref();
    let product_id = parse_product_id(&args.product_id, store_flag)?;
    let client = connect().await?;
    if dry_run {
        client
            .get_product(&product_id)
            .await?
            .ok_or_else(|| product_not_found(&product_id, env, store_flag))?;
        return Ok(preview(
            "dry-run: would create variant",
            None,
            Some(&product_id),
            &details(args),
        ));
    }
    let batch = client.create_variants(vec![input(args, &product_id)]).await;
    match batch.failure {
        Some(VariantBatchFailure::ProductNotFound) => {
            Err(product_not_found(&product_id, env, store_flag))
        }
        Some(VariantBatchFailure::Refused(error)) => Err(error),
        // The one request may have been acted on, and the answer was all there was
        // to say so. Saying only that it failed would invite a second create. The API
        // refuses a repeat, since a code and a handle are unique across the store, but
        // as "already in use", which is also what a create that did succeed would say
        // and which hides that the first exists. So the error says to look first, and
        // how.
        Some(VariantBatchFailure::Unknown { error, from, count }) => {
            // One variant was sent, so the span is exactly that one.
            debug_assert_eq!((from, count), (0, 1));
            Err(maybe_created(
                error,
                &args.name,
                args.code.as_deref(),
                args.handle.as_deref(),
                &product_id,
                store_flag,
            ))
        }
        None => {
            let variant = batch.created.into_iter().next().map(VariantDetail::from);
            let variant = variant.ok_or_else(|| {
                GddyError::unexpected("the variant could not be shown")
                    .with_system("commerce")
                    .into_cli_error()
            })?;
            changed(to_value(variant), store_flag)
        }
    }
}

#[cfg(test)]
mod tests;

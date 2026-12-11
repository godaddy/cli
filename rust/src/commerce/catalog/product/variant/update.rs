//! `gddy commerce catalog product variant update` — change a variant's details.

use std::future::Future;

use cli_engine::{CommandResult, CommandSpec, Result, RuntimeCommandSpec, Tier};
use serde_json::to_value;

use super::{
    fields::{parse_code, parse_status, parse_unit, parse_weight},
    get::{parse_variant_id, variant_not_found},
    output::VariantDetail,
    result::{ChangeResult, Detail, change_columns, changed, preview},
};
use crate::{
    commerce::{
        catalog::{
            client::CatalogClient,
            connect,
            operations::variant_update::MutationUpdateSkuInput,
            product::fields::{parse_handle, parse_name},
        },
        store::StoreIdArg,
    },
    error::GddyError,
    scopes::COMMERCE_PRODUCT_WRITE,
};

#[derive(Debug, Clone, clap::Args)]
struct UpdateArgs {
    #[command(flatten)]
    store: StoreIdArg,

    /// The variant to change, as listed by
    /// `gddy commerce catalog product variant list`.
    #[arg(value_name = "VARIANT_ID")]
    variant_id: String,

    /// A new name, as customers see it.
    #[arg(long, value_name = "NAME", value_parser = parse_name)]
    name: Option<String>,

    /// A new code (1 to 128 letters, digits, `-` and `_`), unique across the store.
    #[arg(long, value_name = "CODE", value_parser = parse_code)]
    code: Option<String>,

    /// A new short handle: lowercase letters, digits, `-` and `_`.
    #[arg(long, value_name = "HANDLE", value_parser = parse_handle)]
    handle: Option<String>,

    /// A new description. An empty one clears it.
    #[arg(long, value_name = "TEXT")]
    description: Option<String>,

    /// Set the variant to draft or active. On an archived variant this brings it
    /// back.
    #[arg(long, value_name = "STATUS", value_parser = parse_status)]
    status: Option<String>,

    /// A new weight, in the unit given with --weight-unit.
    #[arg(long, value_name = "WEIGHT", value_parser = parse_weight, requires = "weight_unit")]
    weight: Option<f64>,

    /// The unit of the weight: kg, gr, lb or oz.
    #[arg(long, value_name = "UNIT", value_parser = parse_unit)]
    weight_unit: Option<String>,

    /// Whether the variant is shipped: true or false.
    #[arg(long, value_name = "BOOL")]
    ships: Option<bool>,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<UpdateArgs, _, _, _>(
        CommandSpec::from_args::<UpdateArgs>("update", "Change a variant's details")
            .with_long(
                "Changes details about a variant. At least one of --name, \
                --code, --handle, --description, --status, --weight, \
                --weight-unit or --ships is required. Find a variant's id with \
                `gddy commerce catalog product variant list <product-id>`. To \
                archive a variant, use `variant archive`.\n\
                \n\
                Examples:\n  \
                gddy commerce catalog product variant update 6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b --name \"Extra large\"\n  \
                gddy commerce catalog product variant update 6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b --weight 0.4 --weight-unit kg",
            )
            .with_system("commerce")
            .with_tier(Tier::Mutate)
            .mutates(true)
            .handles_dry_run(true)
            .with_output_schema::<ChangeResult>()
            .with_view(change_columns())
            .with_scopes(&[COMMERCE_PRODUCT_WRITE]),
        |ctx, args: UpdateArgs| async move {
            update(&args, &ctx.middleware.env, ctx.dry_run(), || {
                connect(&ctx, &args.store, &[COMMERCE_PRODUCT_WRITE])
            })
            .await
        },
    )
}

/// Whether the person named anything to change.
fn names_a_change(args: &UpdateArgs) -> bool {
    args.name.is_some()
        || args.code.is_some()
        || args.handle.is_some()
        || args.description.is_some()
        || args.status.is_some()
        || args.weight.is_some()
        || args.weight_unit.is_some()
        || args.ships.is_some()
}

/// What `update` sends: only what the person gave, so everything else is left
/// as it is.
fn input(args: &UpdateArgs) -> MutationUpdateSkuInput {
    MutationUpdateSkuInput {
        label: args.name.clone(),
        code: args.code.clone(),
        name: args.handle.clone(),
        description: args.description.clone(),
        status: args.status.clone(),
        weight: args.weight,
        unit_of_weight: args.weight_unit.clone(),
        disable_shipping: args.ships.map(|ships| !ships),
        ..MutationUpdateSkuInput::default()
    }
}

/// The details a preview lists, in the order the flags are shown.
fn details(args: &UpdateArgs) -> Vec<Detail<'static>> {
    vec![
        ("name", args.name.clone()),
        ("code", args.code.clone()),
        ("handle", args.handle.clone()),
        ("description", args.description.clone()),
        ("status", args.status.clone()),
        ("weight", args.weight.map(|weight| weight.to_string())),
        ("weightUnit", args.weight_unit.clone()),
        ("ships", args.ships.map(|ships| ships.to_string())),
    ]
}

/// What `update` does, with the way it reaches the API passed in so a test can
/// see that a bad id or an empty change is refused before anything is
/// requested. Under `--dry-run` the variant is read and nothing is changed.
async fn update<F, Fut>(
    args: &UpdateArgs,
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
    if !names_a_change(args) {
        return Err(
            GddyError::validation("nothing to change: no new details were given")
                .with_fix(
                    "Give at least one of --name, --code, --handle, \
                    --description, --status, --weight, --weight-unit or --ships, \
                    for example: \
                    gddy commerce catalog product variant update <variant-id> --name \"New name\"",
                )
                .with_system("commerce")
                .into_cli_error(),
        );
    }
    let client = connect().await?;
    if dry_run {
        // The variant has to be there for the real run to change it.
        client
            .get_variant(&variant_id)
            .await?
            .ok_or_else(|| variant_not_found(&variant_id, env, store_flag))?;
        return Ok(preview(
            "dry-run: would update variant",
            Some(&variant_id),
            None,
            &details(args),
        ));
    }
    let variant = client
        .update_variant(&variant_id, input(args))
        .await?
        .ok_or_else(|| variant_not_found(&variant_id, env, store_flag))?;
    changed(to_value(VariantDetail::from(variant)), store_flag)
}

#[cfg(test)]
mod tests;

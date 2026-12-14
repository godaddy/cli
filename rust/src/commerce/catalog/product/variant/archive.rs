//! `gddy commerce catalog product variant archive` — take a variant out of sale.

use std::future::Future;

use cli_engine::{CommandResult, CommandSpec, Result, RuntimeCommandSpec, Tier};
use serde_json::to_value;

use super::{
    get::{parse_variant_id, variant_not_found},
    output::VariantDetail,
    result::{ChangeResult, change_columns, changed, preview},
};
use crate::{
    commerce::{
        catalog::{client::CatalogClient, connect},
        store::StoreIdArg,
    },
    scopes::COMMERCE_PRODUCT_WRITE,
};

#[derive(Debug, Clone, clap::Args)]
struct ArchiveArgs {
    #[command(flatten)]
    store: StoreIdArg,

    /// The variant to archive, as listed by `gddy commerce catalog product variant
    /// list`.
    #[arg(value_name = "VARIANT_ID")]
    variant_id: String,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<ArchiveArgs, _, _, _>(
        CommandSpec::from_args::<ArchiveArgs>("archive", "Archive a variant")
            .with_long(
                "Archives a variant, making it no longer for sale. Find a \
                variant's id with \
                `gddy commerce catalog product variant list <product-id>`.\n\
                \n\
                Examples:\n  \
                gddy commerce catalog product variant archive 6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b\n\
                \n\
                An archived variant can be restored by setting its status with \
                `variant update <variant-id> --status draft` or \
                `--status active`.",
            )
            .with_system("commerce")
            .with_tier(Tier::Mutate)
            .mutates(true)
            .handles_dry_run(true)
            .with_output_schema::<ChangeResult>()
            .with_view(change_columns())
            .with_scopes(&[COMMERCE_PRODUCT_WRITE]),
        |ctx, args: ArchiveArgs| async move {
            archive(&args, &ctx.middleware.env, ctx.dry_run(), || {
                connect(&ctx, &args.store, &[COMMERCE_PRODUCT_WRITE])
            })
            .await
        },
    )
}

/// What `archive` does, with the way it reaches the API passed in so a test can
/// see that a bad id is refused before anything is requested. Under `--dry-run`
/// the variant is read and nothing is archived.
async fn archive<F, Fut>(
    args: &ArchiveArgs,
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
    if dry_run {
        // The variant has to be there for the real run to archive it.
        client
            .get_variant(&variant_id)
            .await?
            .ok_or_else(|| variant_not_found(&variant_id, env, store_flag))?;
        return Ok(preview(
            "dry-run: would archive variant",
            Some(&variant_id),
            None,
            &[],
        ));
    }
    let variant = client
        .archive_variant(&variant_id)
        .await?
        .ok_or_else(|| variant_not_found(&variant_id, env, store_flag))?;
    changed(to_value(VariantDetail::from(variant)), store_flag)
}

#[cfg(test)]
mod tests;

//! `gddy commerce catalog product variant get` — one variant's details.

use std::future::Future;

use cli_engine::{
    CliCoreError, CommandResult, CommandSpec, NextActionParam, Result, RuntimeCommandSpec,
    TableColumn, Tier,
};
use serde_json::{Value, to_value};
use uuid::Uuid;

use super::output::VariantDetail;
use crate::{
    commerce::{
        catalog::{client::CatalogClient, connect, follow_up, product::get::named_store},
        store::StoreIdArg,
    },
    error::GddyError,
    output_schema::output_schema,
    scopes::COMMERCE_PRODUCT_READ,
};

output_schema!(VariantResult {
    "id": "string";
    "code": "string";
    "name": "string";
    "handle": "string";
    "status": "string", optional;
    "weight": "number", optional;
    "unitOfWeight": "string", optional;
    "ships": "bool", optional;
    "productId": "string", optional;
    "description": "string", optional;
    "createdAt": "string";
    "updatedAt": "string";
    "archivedAt": "string", optional;
});

/// The fields `get` shows people, labelled in merchant terms.
pub(super) fn view_columns() -> Vec<TableColumn> {
    vec![
        TableColumn::new("id", "ID"),
        TableColumn::new("code", "Code"),
        TableColumn::new("name", "Name"),
        TableColumn::new("handle", "Handle"),
        TableColumn::new("status", "Status"),
        TableColumn::new("productId", "Product"),
        TableColumn::new("description", "Description"),
        TableColumn::new("weight", "Weight"),
        TableColumn::new("unitOfWeight", "Unit"),
        TableColumn::new("ships", "Ships"),
        TableColumn::new("createdAt", "Created"),
        TableColumn::new("updatedAt", "Updated"),
        TableColumn::new("archivedAt", "Archived"),
    ]
}

#[derive(Debug, Clone, clap::Args)]
struct GetArgs {
    #[command(flatten)]
    store: StoreIdArg,

    /// The variant to show, as listed by `gddy commerce catalog product variant
    /// list`.
    #[arg(value_name = "VARIANT_ID")]
    variant_id: String,
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<GetArgs, _, _, _>(
        CommandSpec::from_args::<GetArgs>("get", "Show a variant's details")
            .with_long(
                "Shows details of a product variant. Find a variant's id with \
                 `gddy commerce catalog product variant list <product-id>`.\n\
                 \n\
                 Examples:\n  \
                 gddy commerce catalog product variant get 6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b",
            )
            .with_system("commerce")
            .with_tier(Tier::Read)
            .with_output_schema::<VariantResult>()
            .with_view(view_columns())
            .with_scopes(&[COMMERCE_PRODUCT_READ]),
        |ctx, args: GetArgs| async move {
            get(&args, &ctx.middleware.env, || {
                connect(&ctx, &args.store, &[COMMERCE_PRODUCT_READ])
            })
            .await
        },
    )
}

/// What `get` does, with the way it reaches the API passed in so a test can see
/// whether it was used: the id is checked first, and only a valid one connects.
async fn get<F, Fut>(args: &GetArgs, env: &str, connect: F) -> Result<CommandResult>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<CatalogClient>>,
{
    let store_flag = args.store.store_id.as_deref();
    let variant_id = parse_variant_id(&args.variant_id, store_flag)?;
    let client = connect().await?;
    show(&client, &variant_id, env, store_flag).await
}

/// The variant id in the form the API takes: a UUID, hyphenated. Checked here,
/// before anything is sent, so a mistyped id is named as one instead of coming
/// back as a refused request.
pub(in crate::commerce::catalog::product) fn parse_variant_id(
    value: &str,
    store_flag: Option<&str>,
) -> Result<String> {
    Uuid::parse_str(value.trim())
        .map(|id| id.hyphenated().to_string())
        .map_err(|_| {
            GddyError::validation(format!("{value:?} is not a variant id"))
                .with_fix(format!(
                    "A variant id is a UUID such as 6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b. \
                     Find it with: {}",
                    list_command(store_flag)
                ))
                .with_system("commerce")
                .into_cli_error()
        })
}

/// The command that lists a product's variants, for a hint to send the person to,
/// naming the store when `--store-id` chose it: left out, the hint would look in
/// the selected store.
fn list_command(store_flag: Option<&str>) -> String {
    named_store(
        "gddy commerce catalog product variant list <product-id>",
        store_flag,
    )
}

/// The error for a variant the store does not have.
pub(in crate::commerce::catalog::product) fn variant_not_found(
    variant_id: &str,
    env: &str,
    store_flag: Option<&str>,
) -> CliCoreError {
    GddyError::not_found(format!(
        "no variant {variant_id:?} was found in this store in the {env} environment"
    ))
    .with_fix(format!(
        "Find a product's variants with: {}",
        list_command(store_flag)
    ))
    .with_system("commerce")
    .into_cli_error()
}

/// Reads and shows one variant. A variant the store does not have is a
/// not-found error, not an empty result.
async fn show(
    client: &CatalogClient,
    variant_id: &str,
    env: &str,
    store_flag: Option<&str>,
) -> Result<CommandResult> {
    let variant = client
        .get_variant(variant_id)
        .await?
        .ok_or_else(|| variant_not_found(variant_id, env, store_flag))?;
    let detail = VariantDetail::from(variant);
    let product_id = detail.product_id.clone();
    let data: Value = to_value(detail).map_err(|_| {
        GddyError::unexpected("the variant could not be shown")
            .with_system("commerce")
            .into_cli_error()
    })?;
    let result = CommandResult::new(data);
    Ok(match product_id {
        Some(id) => result.with_next_actions(vec![
            follow_up(
                "commerce catalog product get <product-id>",
                "Show the product this variant belongs to",
                store_flag,
            )
            .with_param(
                "product-id",
                NextActionParam {
                    value: Some(id),
                    required: true,
                    ..Default::default()
                },
            ),
        ]),
        None => result,
    })
}

#[cfg(test)]
mod tests;

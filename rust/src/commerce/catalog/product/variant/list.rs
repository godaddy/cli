//! `gddy commerce catalog product variant list` — a product's variants.
//!
//! One page at a time, with the engine's cursor pagination, as `product list`:
//! `--limit` sets the page size and `--continue` resumes after the previous page.

use std::future::Future;

use cli_engine::{
    Alignment, CliCoreError, CommandResult, CommandSpec, CursorConfig, CursorContinuation,
    NextActionParam, Result, RuntimeCommandSpec, TableColumn, Tier,
};
use serde_json::{Value, to_value};
use uuid::Uuid;

use super::output::VariantSummary;
use crate::{
    commerce::{
        catalog::{
            client::CatalogClient,
            connect, follow_up,
            product::{
                get::{parse_product_id, product_not_found},
                list::{
                    DEFAULT_LIMIT, MAX_LIMIT, bad_token, issue_token, parse_status, resume_cursor,
                },
            },
        },
        store::StoreIdArg,
    },
    error::GddyError,
    output_schema::output_schema,
    scopes::COMMERCE_PRODUCT_READ,
};

output_schema!(VariantListItem {
    "id": "string";
    "code": "string";
    "name": "string";
    "handle": "string";
    "status": "string", optional;
    "weight": "number", optional;
    "unitOfWeight": "string", optional;
    "ships": "bool", optional;
    "createdAt": "string";
    "updatedAt": "string";
});

/// The columns `list` shows people, headed in merchant terms.
pub(super) fn view_columns() -> Vec<TableColumn> {
    vec![
        TableColumn::new("id", "ID").essential(true),
        TableColumn::new("code", "Code"),
        TableColumn::new("name", "Name"),
        TableColumn::new("handle", "Handle"),
        TableColumn::new("status", "Status"),
        TableColumn::new("weight", "Weight").align(Alignment::Right),
        TableColumn::new("unitOfWeight", "Unit"),
        TableColumn::new("ships", "Ships"),
        TableColumn::new("createdAt", "Created"),
        TableColumn::new("updatedAt", "Updated"),
    ]
}

#[derive(Debug, Clone, clap::Args)]
struct ListArgs {
    #[command(flatten)]
    store: StoreIdArg,

    /// The product whose variants to list, as listed by `gddy commerce catalog
    /// product list`.
    #[arg(value_name = "PRODUCT_ID")]
    product_id: String,

    /// Only variants with this status (repeatable): draft, active or archived.
    /// Without it, draft and active variants are listed and archived ones are
    /// left out.
    #[arg(long, value_name = "STATUS", value_parser = parse_status)]
    status: Vec<String>,
}

/// The error for a `--continue` token printed for another product's variants. The
/// API does not refuse such a cursor: it reads it as the end of this product's
/// list, which would end a walk early without a word.
fn another_product() -> CliCoreError {
    GddyError::validation("the --continue token was printed for another product's variants")
        .with_fix(
            "Pass the same product id as the previous page, or leave --continue \
            off to start from the first page.",
        )
        .with_system("commerce")
        .into_cli_error()
}

/// The token for the page after `cursor`: the product it is a position in, then
/// the filter and cursor as `product list` issues them.
fn issue(product_id: &str, statuses: &[String], cursor: &str) -> String {
    format!("{product_id}|{}", issue_token(statuses, cursor))
}

/// The API cursor to resume from for `--continue token`, or `None` to start from
/// the first page. As for `product list`, only leaving `--continue` off starts
/// over: anything given has to be a token this command printed, for the same
/// product and the same `--status` filter.
fn resume(product_id: &str, token: Option<&str>, statuses: &[String]) -> Result<Option<String>> {
    let Some(given) = token else {
        return Ok(None);
    };
    let (issued_for, rest) = given.split_once('|').ok_or_else(bad_token)?;
    match Uuid::parse_str(issued_for) {
        Ok(issued) if issued.hyphenated().to_string() == product_id => {}
        Ok(_) => return Err(another_product()),
        Err(_) => return Err(bad_token()),
    }
    resume_cursor(Some(rest), statuses)
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<ListArgs, _, _, _>(
        CommandSpec::from_args::<ListArgs>("list", "List a product's variants")
            .with_long(
                "Lists a product's variants. Find a product's id with \
                `gddy commerce catalog product list`.\n\
                \n\
                Draft and active variants are listed. Archived ones are left out \
                unless you ask for them with --status archived.\n\
                \n\
                A page of 25 is shown at a time; this can be changed with the \
                --limit option (up to 100). If there are more pages available, \
                use the suggested next page action which adds a --continue \
                token.\n\
                \n\
                Examples:\n  \
                gddy commerce catalog product variant list 6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b\n  \
                gddy commerce catalog product variant list 6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b --status archived",
            )
            .with_system("commerce")
            .with_tier(Tier::Read)
            .with_default_fields("id,code,name,handle,status,weight,unitOfWeight,ships")
            .with_output_schema::<VariantListItem>()
            .with_view(view_columns())
            .with_scopes(&[COMMERCE_PRODUCT_READ])
            .with_cursor(CursorConfig::new(DEFAULT_LIMIT, MAX_LIMIT)),
        |ctx, args: ListArgs| async move {
            list(
                &args,
                ctx.middleware.continue_token.as_deref(),
                ctx.middleware.cursor_limit,
                &ctx.middleware.env,
                || connect(&ctx, &args.store, &[COMMERCE_PRODUCT_READ]),
            )
            .await
        },
    )
}

/// What `list` does, with the way it reaches the API passed in so a test can see
/// whether it was used: the product id and the token are checked first, so a bad
/// one fails before anything is requested.
async fn list<F, Fut>(
    args: &ListArgs,
    continue_token: Option<&str>,
    limit: i64,
    env: &str,
    connect: F,
) -> Result<CommandResult>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<CatalogClient>>,
{
    let store_flag = args.store.store_id.as_deref();
    let product_id = parse_product_id(&args.product_id, store_flag)?;
    let after = resume(&product_id, continue_token, &args.status)?;
    let client = connect().await?;
    let filter = (!args.status.is_empty()).then_some(args.status.as_slice());
    let group = client
        .list_variants(&product_id, limit, after.as_deref(), filter)
        .await?
        .ok_or_else(|| product_not_found(&product_id, env, store_flag))?;

    let Some(page) = group.skus else {
        return Ok(list_result(
            Vec::new(),
            CursorContinuation::done(),
            store_flag,
        ));
    };
    let variants: Vec<VariantSummary> = page
        .edges
        .unwrap_or_default()
        .into_iter()
        .flatten()
        .filter_map(|edge| edge.node)
        .map(VariantSummary::from)
        .collect();
    let continuation = match page.page_info.end_cursor {
        Some(cursor) if page.page_info.has_next_page => {
            CursorContinuation::more(issue(&product_id, &args.status, &cursor))
        }
        _ => CursorContinuation::done(),
    };
    let data: Vec<Value> = variants
        .into_iter()
        .map(to_value)
        .collect::<std::result::Result<_, _>>()
        .map_err(|_| {
            GddyError::unexpected("the variant list could not be shown")
                .with_system("commerce")
                .into_cli_error()
        })?;
    Ok(list_result(
        data,
        continuation.with_total(page.total_count),
        store_flag,
    ))
}

/// The result of a list: the page, where it leaves off, and, only when there is a
/// variant to show, a step that uses one.
fn list_result(
    variants: Vec<Value>,
    continuation: CursorContinuation,
    store_flag: Option<&str>,
) -> CommandResult {
    let offer = !variants.is_empty();
    let result = CommandResult::new(Value::Array(variants)).with_cursor(continuation);
    if offer {
        result.with_next_actions(vec![
            follow_up(
                "commerce catalog product variant get <variant-id>",
                "Show one variant",
                store_flag,
            )
            .with_param("variant-id", NextActionParam::required()),
        ])
    } else {
        result
    }
}

#[cfg(test)]
mod tests;

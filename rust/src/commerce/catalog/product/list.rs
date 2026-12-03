//! `gddy commerce catalog product list` — the products in a store.
//!
//! One page at a time, with the engine's cursor pagination: `--limit` sets the
//! page size and `--continue` resumes after the previous page. The API's own
//! cursor is what moves forward, so nothing before the page asked for is read.

use std::future::Future;

use cli_engine::{
    Alignment, CliCoreError, CommandResult, CommandSpec, CursorConfig, CursorContinuation,
    NextActionParam, Result, RuntimeCommandSpec, TableColumn, Tier,
};
use serde_json::{Value, to_value};

use super::output::ProductSummary;
use crate::{
    commerce::{
        catalog::{client::CatalogClient, connect, follow_up},
        store::StoreIdArg,
    },
    error::GddyError,
    output_schema::output_schema,
    scopes::COMMERCE_PRODUCT_READ,
};

/// Products on a page when `--limit` is not given.
pub(super) const DEFAULT_LIMIT: i64 = 25;

/// The most `--limit` accepts: the most the API returns in one request.
pub(super) const MAX_LIMIT: i64 = 100;

/// The statuses a product can have, in the form the API takes them.
const STATUSES: [&str; 3] = ["DRAFT", "ACTIVE", "ARCHIVED"];

output_schema!(ProductListItem {
    "id": "string";
    "handle": "string";
    "name": "string";
    "status": "string";
    "type": "string";
    "description": "string", optional;
    "variantCount": "number", optional;
    "priceMin": "number", optional;
    "priceMax": "number", optional;
    "compareAtPriceMin": "number", optional;
    "compareAtPriceMax": "number", optional;
    "createdAt": "string";
    "updatedAt": "string";
});

/// The columns `list` shows people, headed in merchant terms.
fn view_columns() -> Vec<TableColumn> {
    vec![
        TableColumn::new("id", "ID").essential(true),
        TableColumn::new("name", "Name"),
        TableColumn::new("handle", "Handle"),
        TableColumn::new("status", "Status"),
        TableColumn::new("type", "Type"),
        TableColumn::new("variantCount", "Variants").align(Alignment::Right),
        TableColumn::new("priceMin", "Price from").align(Alignment::Right),
        TableColumn::new("priceMax", "Price to").align(Alignment::Right),
        TableColumn::new("compareAtPriceMin", "Compare-at from").align(Alignment::Right),
        TableColumn::new("compareAtPriceMax", "Compare-at to").align(Alignment::Right),
        TableColumn::new("createdAt", "Created"),
        TableColumn::new("updatedAt", "Updated"),
    ]
}

#[derive(Debug, Clone, clap::Args)]
struct ListArgs {
    #[command(flatten)]
    store: StoreIdArg,

    /// Only products with this status (repeatable): draft, active or archived.
    /// Without it, products of every status are listed.
    #[arg(long, value_name = "STATUS", value_parser = parse_status)]
    status: Vec<String>,
}

/// One `--status` value as the API takes it. Case does not matter, so `active`
/// and `ACTIVE` both work.
pub(super) fn parse_status(value: &str) -> std::result::Result<String, String> {
    let upper = value.trim().to_ascii_uppercase();
    if STATUSES.contains(&upper.as_str()) {
        Ok(upper)
    } else {
        Err(format!(
            "{value:?} is not a product status; use draft, active or archived"
        ))
    }
}

/// The `--status` values as one comparable string: sorted, without repeats, so
/// `--status draft --status active` and `--status active --status draft` are the
/// same filter. Empty for no filter.
fn statuses_key(statuses: &[String]) -> String {
    let mut sorted: Vec<&str> = statuses.iter().map(String::as_str).collect();
    sorted.sort_unstable();
    sorted.dedup();
    sorted.join(",")
}

/// The `--continue` token for the page after `cursor`: the API's cursor, with the
/// filter it was issued for in front of it. A cursor means a position in one
/// particular list, so it must not be reused with another filter, and putting the
/// filter in the token is how a changed `--status` is noticed.
pub(super) fn issue_token(statuses: &[String], cursor: &str) -> String {
    format!("{}|{cursor}", statuses_key(statuses))
}

/// The error for a `--continue` token that is not one the list command printed.
pub(super) fn bad_token() -> CliCoreError {
    GddyError::validation("the --continue token is invalid")
        .with_fix(
            "Copy the token exactly as the previous page printed it, or leave \
            --continue off to start from the first page.",
        )
        .with_system("commerce")
        .into_cli_error()
}

/// The API cursor to resume from for `--continue token`, or `None` to start from
/// the first page. Only leaving `--continue` off starts from the first page: a
/// value that was given has to be a token this command issued, for the same
/// `--status` filter, or it is an error and not a quiet return to page one. That
/// includes an empty one, which is what `--continue "$TOKEN"` becomes when the
/// variable is empty, and where a script would otherwise read page one again
/// without noticing. The token is used as given and not trimmed, since its
/// cursor is the API's and opaque.
pub(super) fn resume_cursor(token: Option<&str>, statuses: &[String]) -> Result<Option<String>> {
    let Some(token) = token else {
        return Ok(None);
    };
    let (issued_for, cursor) = token.split_once('|').ok_or_else(bad_token)?;
    let known = issued_for.is_empty()
        || issued_for
            .split(',')
            .all(|status| STATUSES.contains(&status));
    if !known || cursor.is_empty() {
        return Err(bad_token());
    }
    if issued_for != statuses_key(statuses) {
        let was = if issued_for.is_empty() {
            "no --status".to_owned()
        } else {
            format!(
                "--status {}",
                issued_for.to_lowercase().replace(',', " --status ")
            )
        };
        return Err(GddyError::validation(format!(
            "the --continue token was issued for a list with {was}, which is not this list"
        ))
        .with_fix(
            "Pass the same --status values as the previous page, or leave \
            --continue off to start a new list from the first page.",
        )
        .with_system("commerce")
        .into_cli_error());
    }
    Ok(Some(cursor.to_owned()))
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<ListArgs, _, _, _>(
        CommandSpec::from_args::<ListArgs>("list", "List the products in your store")
            .with_long(
                "Lists the products in your store, with each one's lowest and \
                 highest price and compare-at price (in your store's currency).\n\
                 \n\
                 A page of 25 is shown at a time. --limit sets the page size (up \
                 to 100), and when there is more, the output ends with the \
                 command for the next page, which adds --continue with a token. \
                 Pass the same --status values with it.\n\
                 \n\
                 Examples:\n  \
                 gddy commerce catalog product list\n  \
                 gddy commerce catalog product list --status active --status draft --limit 100",
            )
            .with_system("commerce")
            .with_tier(Tier::Read)
            .with_default_fields("id,name,handle,status,type,variantCount,priceMin,priceMax")
            .with_output_schema::<ProductListItem>()
            .with_view(view_columns())
            .with_scopes(&[COMMERCE_PRODUCT_READ])
            .with_cursor(CursorConfig::new(DEFAULT_LIMIT, MAX_LIMIT)),
        |ctx, args: ListArgs| async move {
            list(
                &args,
                ctx.middleware.continue_token.as_deref(),
                ctx.middleware.cursor_limit,
                || connect(&ctx, &args.store, &[COMMERCE_PRODUCT_READ]),
            )
            .await
        },
    )
}

/// What `list` does, with the way it reaches the API passed in so a test can see
/// whether it was used: the token is checked first, so a bad one fails before
/// anything is requested.
async fn list<F, Fut>(
    args: &ListArgs,
    continue_token: Option<&str>,
    limit: i64,
    connect: F,
) -> Result<CommandResult>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<CatalogClient>>,
{
    let after = resume_cursor(continue_token, &args.status)?;
    let client = connect().await?;
    let (products, continuation) =
        list_page(&client, &args.status, limit, after.as_deref()).await?;
    let data: Vec<Value> = products
        .into_iter()
        .map(to_value)
        .collect::<std::result::Result<_, _>>()
        .map_err(|_| {
            GddyError::unexpected("the product list could not be shown")
                .with_system("commerce")
                .into_cli_error()
        })?;
    Ok(list_result(
        data,
        continuation,
        args.store.store_id.as_deref(),
    ))
}

/// The result of a list: the page, where it leaves off, and, only when there is a
/// product to show, a next step that uses one.
fn list_result(
    products: Vec<Value>,
    continuation: CursorContinuation,
    store_flag: Option<&str>,
) -> CommandResult {
    let offer = !products.is_empty();
    let result = CommandResult::new(Value::Array(products)).with_cursor(continuation);
    if offer {
        result.with_next_actions(vec![
            follow_up(
                "commerce catalog product get <product-id>",
                "Show one product",
                store_flag,
            )
            .with_param("product-id", NextActionParam::required()),
        ])
    } else {
        result
    }
}

/// One page of products, `limit` at most, after `after`, and where it ends. The
/// continuation carries the token for the next page when the API says there is
/// one, and the total number of products the API reports.
async fn list_page(
    client: &CatalogClient,
    statuses: &[String],
    limit: i64,
    after: Option<&str>,
) -> Result<(Vec<ProductSummary>, CursorContinuation)> {
    let filter = (!statuses.is_empty()).then_some(statuses);
    let Some(page) = client.list_products(limit, after, filter).await? else {
        return Ok((Vec::new(), CursorContinuation::done()));
    };
    let products: Vec<ProductSummary> = page
        .edges
        .unwrap_or_default()
        .into_iter()
        .flatten()
        .filter_map(|edge| edge.node)
        .map(ProductSummary::from)
        .collect();
    // The client has already refused a next page that has no cursor.
    let continuation = match page.page_info.end_cursor {
        Some(cursor) if page.page_info.has_next_page => {
            CursorContinuation::more(issue_token(statuses, &cursor))
        }
        _ => CursorContinuation::done(),
    };
    Ok((products, continuation.with_total(page.total_count)))
}

#[cfg(test)]
mod tests;

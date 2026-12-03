//! What the commands that change a variant print: the variant as it now is, or
//! with `--dry-run` what would change, and the next step.

use cli_engine::{CommandResult, NextActionParam, Result, TableColumn};
use serde_json::Value;

use super::get::view_columns;
use crate::{commerce::catalog::follow_up, error::GddyError, output_schema::output_schema};

// What `create`, `update` and `archive` print: the variant as it now is, or with
// `--dry-run` what would change.
output_schema!(ChangeResult {
    "id": "string", optional;
    "code": "string", optional;
    "name": "string", optional;
    "handle": "string", optional;
    "status": "string", optional;
    "weight": "number", optional;
    "unitOfWeight": "string", optional;
    "ships": "bool", optional;
    "productId": "string", optional;
    "description": "string", optional;
    "createdAt": "string", optional;
    "updatedAt": "string", optional;
    "archivedAt": "string", optional;
    "action": "string", optional;
    "variantId": "string", optional;
    "changes": "object", optional;
    "clears": "[]string", optional;
});

/// The columns for a change a person reads. A change that was made is a variant
/// and a preview is not, so each column is left out when the output has no value
/// for it. The details a preview would send are columns of their own, reached by
/// their path in `changes`, so an empty one is left out too.
pub(super) fn change_columns() -> Vec<TableColumn> {
    let optional =
        |field: &str, header: &str| TableColumn::new(field, header).hide_when_empty(true);
    let mut columns = vec![
        optional("action", "Action"),
        optional("variantId", "Variant"),
        optional("clears", "Clears"),
        optional("changes.name", "New name"),
        optional("changes.code", "New code"),
        optional("changes.handle", "New handle"),
        optional("changes.description", "New description"),
        optional("changes.status", "New status"),
        optional("changes.weight", "New weight"),
        optional("changes.weightUnit", "New unit"),
        optional("changes.ships", "Ships"),
    ];
    columns.extend(
        view_columns()
            .into_iter()
            .map(|column| column.hide_when_empty(true)),
    );
    columns
}

/// A detail a command was given, for a preview to list: its name as the output
/// shows it, and its value as text.
pub(super) type Detail<'a> = (&'a str, Option<String>);

/// What a `--dry-run` of a change prints: the action, the variant it is for when
/// there is one, and the details that would be sent, only those given. Marked as
/// a preview so a consumer can tell it from a change that was made. A detail given
/// as empty empties what is there, so it is also listed by name, where text
/// output, which hides empty values, will show it.
pub(super) fn preview(
    action: &str,
    variant_id: Option<&str>,
    product_id: Option<&str>,
    details: &[Detail<'_>],
) -> CommandResult {
    let mut changes = serde_json::Map::new();
    let mut clears = Vec::new();
    for (name, value) in details {
        if let Some(value) = value {
            changes.insert((*name).to_owned(), Value::from(value.as_str()));
            if value.is_empty() {
                clears.push(Value::from(*name));
            }
        }
    }
    let mut data = serde_json::Map::new();
    data.insert("action".to_owned(), Value::from(action));
    if let Some(id) = variant_id {
        data.insert("variantId".to_owned(), Value::from(id));
    }
    // A variant that does not exist yet has no id, so a preview of creating one is
    // told apart from another by the product it would be added to.
    if let Some(id) = product_id {
        data.insert("productId".to_owned(), Value::from(id));
    }
    data.insert("changes".to_owned(), Value::Object(changes));
    if !clears.is_empty() {
        data.insert("clears".to_owned(), Value::Array(clears));
    }
    CommandResult::new(Value::Object(data)).with_dry_run()
}

/// The result of a change: `variant` as the API now has it, and a step to read it
/// back. A variant that cannot be turned into output is an error, not an empty
/// result.
pub(super) fn changed(
    variant: std::result::Result<Value, serde_json::Error>,
    store_flag: Option<&str>,
) -> Result<CommandResult> {
    let data = variant.map_err(|_| {
        GddyError::unexpected("the variant could not be shown")
            .with_system("commerce")
            .into_cli_error()
    })?;
    let id = data["id"].as_str().map(str::to_owned);
    let result = CommandResult::new(data);
    Ok(match id {
        Some(id) => result.with_next_actions(vec![
            follow_up(
                "commerce catalog product variant get <variant-id>",
                "Read the variant back",
                store_flag,
            )
            .with_param(
                "variant-id",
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

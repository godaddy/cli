//! `gddy commerce store archive`.
//!
//! Archives a sandbox test store by setting its status to `DISABLED`. Only
//! sandbox stores can be archived here, so a live store is never touched. When
//! the archived store is the selected one, the selection is cleared too.

use cli_engine::{CommandResult, CommandSpec, RuntimeCommandSpec, Tier};
use commerce_client::types::V1StoreStatus;
use serde_json::json;

use super::{
    context::{self, StoreIdInput},
    resolve_store_id,
};
use crate::{
    commerce::client::{archive_store, fetch_store, make_client},
    error::GddyError,
    output_schema::output_schema,
    scopes::{COMMERCE_STORE_READ, COMMERCE_STORE_UPDATE},
};

const SYSTEM: &str = "commerce";

output_schema!(ArchiveResult {
    "storeId": "string";
    "displayName": "string", optional;
    "status": "string";
    "environment": "string";
    "selectionCleared": "bool";
    "action": "string";
});

#[derive(Debug, Clone, clap::Args)]
struct ArchiveArgs {
    /// Sandbox store to archive. Defaults to the store chosen with `gddy
    /// commerce store use`, or GDDY_STORE_ID / GDDY_STORE_ID_<ENV>.
    #[arg(value_name = "STORE_ID")]
    store_id: Option<String>,
}

fn not_a_sandbox(store_id: &str) -> cli_engine::CliCoreError {
    GddyError::validation(format!(
        "store {store_id} is not a sandbox test store, so it can't be archived here"
    ))
    .with_fix(
        "You can archive only sandbox test stores from the command line. Check the store id, \
         or run `gddy commerce store get <store-id>` to see the store.",
    )
    .with_system(SYSTEM)
    .into_cli_error()
}

pub(super) fn command() -> RuntimeCommandSpec {
    RuntimeCommandSpec::new_typed_with_context::<ArchiveArgs, _, _, _>(
        CommandSpec::from_args::<ArchiveArgs>("archive", "Archive a sandbox test store")
            .with_long(
                "Archives a sandbox test store so it no longer counts as your sandbox store. \
                The command doesn't delete anything. You can then create a new sandbox store \
                with `gddy commerce store create --sandbox`. You can archive only sandbox test \
                stores, and you can't undo an archive from the command line.\n\
                \n\
                With no store id it archives the store you chose with `gddy commerce store use`, \
                and clears that choice. Pass --dry-run to check the store without archiving it.\n\
                \n\
                Examples:\n  \
                gddy commerce store archive --dry-run\n  \
                gddy commerce store archive 6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b",
            )
            .with_system(SYSTEM)
            .with_tier(Tier::Mutate)
            .handles_dry_run(true)
            .with_output_schema::<ArchiveResult>()
            .with_scopes(&[COMMERCE_STORE_READ, COMMERCE_STORE_UPDATE]),
        |ctx, args: ArchiveArgs| async move {
            let env = ctx.middleware.env.clone();
            let store_id =
                resolve_store_id(&env, args.store_id.as_deref(), StoreIdInput::Argument)?;
            let client = make_client(&ctx, &[COMMERCE_STORE_READ, COMMERCE_STORE_UPDATE]).await?;
            let store = fetch_store(&client, &store_id, &env).await?;
            if store.mock_processor != Some(true) {
                return Err(not_a_sandbox(&store_id));
            }
            let selected =
                context::saved_store(&env)?.is_some_and(|entry| entry.store_id == store_id);
            let already_archived = store.status == Some(V1StoreStatus::Disabled);

            let action = match (already_archived, ctx.dry_run()) {
                (true, _) => "already archived",
                (false, true) => "would archive",
                (false, false) => {
                    archive_store(&client, &store_id, &env).await?;
                    "archived"
                }
            };
            let selection_cleared = if selected && !ctx.dry_run() {
                context::clear_store(&env)?.is_some()
            } else {
                false
            };
            if ctx.dry_run() && selected {
                context::check_can_clear()?;
            }

            let output = CommandResult::new(json!({
                "storeId": store_id,
                "displayName": store.display_name,
                "status": if action == "would archive" { "ACTIVE" } else { "DISABLED" },
                "environment": env,
                "selectionCleared": selection_cleared,
                "action": action,
            }));
            Ok(if ctx.dry_run() {
                output.with_dry_run()
            } else {
                output
            })
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_a_mutate_tier_command_that_handles_dry_run() {
        let spec = command().spec;
        assert_eq!(spec.tier, Some(Tier::Mutate));
        assert_eq!(
            spec.metadata().scopes,
            vec![
                COMMERCE_STORE_READ.to_string(),
                COMMERCE_STORE_UPDATE.to_string()
            ]
        );
    }

    #[test]
    fn a_live_store_is_refused_with_a_fix() {
        let error = not_a_sandbox("6d1f0f4c-8a2e-4a52-9a5b-0f6a3c1d2e4b");
        let envelope = cli_engine::build_error_envelope(&error, SYSTEM);
        assert_eq!(
            envelope.error.as_ref().map(|e| e.code.as_str()),
            Some(crate::error::codes::VALIDATION_ERROR)
        );
        assert!(envelope.fix.is_some_and(|fix| fix.contains("store get")));
    }
}

mod clear;
mod create;
mod current;
mod delete;
mod get;
mod list;
mod update;
mod use_cmd;

use cli_engine::{GroupSpec, RuntimeGroupSpec};

pub(super) fn group() -> RuntimeGroupSpec {
    RuntimeGroupSpec::new(GroupSpec::new(
        "tenant",
        "Create, list, select, and manage appointments workspaces",
    ))
    .with_command(create::command())
    .with_command(list::command())
    .with_command(get::command())
    .with_command(update::command())
    .with_command(delete::command())
    .with_command(use_cmd::command())
    .with_command(current::command())
    .with_command(clear::command())
}

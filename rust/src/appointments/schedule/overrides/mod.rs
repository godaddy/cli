mod create;
mod delete;
mod get;
mod list;
mod update;

use cli_engine::{GroupSpec, RuntimeGroupSpec};

pub(super) fn group() -> RuntimeGroupSpec {
    RuntimeGroupSpec::new(GroupSpec::new(
        "overrides",
        "Create, list, and manage schedule overrides",
    ))
    .with_command(create::command())
    .with_command(crate::appointments::examples::example_command(
        crate::appointments::examples::ExampleKind::Override,
        "Print a starter JSON file for schedule override create",
    ))
    .with_command(list::command())
    .with_command(get::command())
    .with_command(update::command())
    .with_command(delete::command())
}

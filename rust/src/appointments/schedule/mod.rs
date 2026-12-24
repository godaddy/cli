mod create;
mod delete;
mod get;
mod list;
mod overrides;
mod update;

use cli_engine::{GroupSpec, RuntimeGroupSpec};

pub(super) fn group() -> RuntimeGroupSpec {
    RuntimeGroupSpec::new(GroupSpec::new(
        "schedule",
        "Create, list, and manage availability schedules",
    ))
    .with_command(create::command())
    .with_command(crate::appointments::examples::example_command(
        crate::appointments::examples::ExampleKind::Schedule,
        "Print a starter JSON file for schedule create",
    ))
    .with_command(list::command())
    .with_command(get::command())
    .with_command(update::command())
    .with_command(delete::command())
    .with_group(overrides::group())
}

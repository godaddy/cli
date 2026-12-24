mod create;
mod delete;
mod get;
mod list;
mod update;

use cli_engine::{GroupSpec, RuntimeGroupSpec};

pub(super) fn group() -> RuntimeGroupSpec {
    RuntimeGroupSpec::new(GroupSpec::new(
        "service",
        "Create, list, and manage bookable services",
    ))
    .with_command(create::command())
    .with_command(crate::appointments::examples::example_command(
        crate::appointments::examples::ExampleKind::Service,
        "Print a starter JSON file for service create",
    ))
    .with_command(list::command())
    .with_command(get::command())
    .with_command(update::command())
    .with_command(delete::command())
}

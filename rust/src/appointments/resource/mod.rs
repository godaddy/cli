mod create;
mod delete;
mod get;
mod list;
mod update;

use cli_engine::{GroupSpec, RuntimeGroupSpec};

pub(super) fn group() -> RuntimeGroupSpec {
    RuntimeGroupSpec::new(GroupSpec::new(
        "resource",
        "Create, list, and manage bookable resources",
    ))
    .with_command(create::command())
    .with_command(crate::appointments::examples::example_command(
        crate::appointments::examples::ExampleKind::Resource,
        "Print a starter JSON file for resource create",
    ))
    .with_command(list::command())
    .with_command(get::command())
    .with_command(update::command())
    .with_command(delete::command())
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::scopes::{
        APPOINTMENTS_RESOURCE_DELETE, APPOINTMENTS_RESOURCE_READ, APPOINTMENTS_RESOURCE_WRITE,
    };

    fn scopes(command: cli_engine::RuntimeCommandSpec) -> Vec<String> {
        command.spec.metadata().scopes
    }

    #[test]
    fn conditional_mutations_include_resource_read() {
        assert_eq!(
            scopes(update::command()),
            vec![
                APPOINTMENTS_RESOURCE_READ.to_owned(),
                APPOINTMENTS_RESOURCE_WRITE.to_owned()
            ]
        );
        assert_eq!(
            scopes(delete::command()),
            vec![
                APPOINTMENTS_RESOURCE_READ.to_owned(),
                APPOINTMENTS_RESOURCE_DELETE.to_owned()
            ]
        );
    }
}

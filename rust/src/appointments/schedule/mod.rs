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

#[cfg(test)]
mod tests {
    use super::*;

    use crate::scopes::{
        APPOINTMENTS_SCHEDULE_DELETE, APPOINTMENTS_SCHEDULE_READ, APPOINTMENTS_SCHEDULE_WRITE,
    };

    fn scopes(command: cli_engine::RuntimeCommandSpec) -> Vec<String> {
        command.spec.metadata().scopes
    }

    #[test]
    fn conditional_mutations_include_schedule_read() {
        assert_eq!(
            scopes(update::command()),
            vec![
                APPOINTMENTS_SCHEDULE_READ.to_owned(),
                APPOINTMENTS_SCHEDULE_WRITE.to_owned()
            ]
        );
        assert_eq!(
            scopes(delete::command()),
            vec![
                APPOINTMENTS_SCHEDULE_READ.to_owned(),
                APPOINTMENTS_SCHEDULE_DELETE.to_owned()
            ]
        );
    }
}

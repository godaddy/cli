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
        "Create, list, select, and manage appointments tenants",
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

#[cfg(test)]
mod tests {
    use super::*;
    use cli_engine::AuthRequirement;

    use crate::scopes::{
        APPOINTMENTS_TENANT_DELETE, APPOINTMENTS_TENANT_READ, APPOINTMENTS_TENANT_WRITE,
    };

    fn scopes(command: cli_engine::RuntimeCommandSpec) -> Vec<String> {
        command.spec.metadata().scopes
    }

    #[test]
    fn current_and_clear_do_not_require_auth() {
        assert_eq!(current::command().spec.auth, AuthRequirement::None);
        assert_eq!(clear::command().spec.auth, AuthRequirement::None);
    }

    #[test]
    fn conditional_mutations_include_tenant_read() {
        assert_eq!(
            scopes(update::command()),
            vec![
                APPOINTMENTS_TENANT_READ.to_owned(),
                APPOINTMENTS_TENANT_WRITE.to_owned()
            ]
        );
        assert_eq!(
            scopes(delete::command()),
            vec![
                APPOINTMENTS_TENANT_READ.to_owned(),
                APPOINTMENTS_TENANT_DELETE.to_owned()
            ]
        );
    }
}

mod activate;
mod deactivate;
mod list;
mod update;

use cli_engine::{GroupSpec, RuntimeGroupSpec, Stage};

pub(super) fn group() -> RuntimeGroupSpec {
    RuntimeGroupSpec::new(
        GroupSpec::new("plugin", "Manage WordPress plugins")
            .with_feature_flag(super::execution::FLAG, Stage::Experimental),
    )
    .with_command(list::command())
    .with_command(update::command())
    .with_command(activate::command())
    .with_command(deactivate::command())
}

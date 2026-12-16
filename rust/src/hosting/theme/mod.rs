mod list;

use cli_engine::{GroupSpec, RuntimeGroupSpec, Stage};

pub(super) fn group() -> RuntimeGroupSpec {
    RuntimeGroupSpec::new(
        GroupSpec::new("theme", "Inspect WordPress themes")
            .with_feature_flag(super::execution::FLAG, Stage::Experimental),
    )
    .with_command(list::command())
}

mod flush;

use cli_engine::{GroupSpec, RuntimeGroupSpec, Stage};

pub(super) fn group() -> RuntimeGroupSpec {
    RuntimeGroupSpec::new(
        GroupSpec::new("cache", "Manage the WordPress cache")
            .with_feature_flag(super::execution::FLAG, Stage::Experimental),
    )
    .with_command(flush::command())
}

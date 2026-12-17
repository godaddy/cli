mod version;

use cli_engine::{GroupSpec, RuntimeGroupSpec, Stage};

pub(super) fn group() -> RuntimeGroupSpec {
    RuntimeGroupSpec::new(
        GroupSpec::new("core", "Inspect WordPress core")
            .with_feature_flag(super::execution::FLAG, Stage::Experimental),
    )
    .with_command(version::command())
}

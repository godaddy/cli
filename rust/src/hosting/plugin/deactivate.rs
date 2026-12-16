use cli_engine::{RuntimeCommandSpec, Tier};

use crate::hosting::execution::{self, Action};

pub(super) fn command() -> RuntimeCommandSpec {
    execution::command(
        Action::new(
            "plugin",
            "deactivate",
            "plugin.deactivate",
            true,
            Tier::Mutate,
        ),
        "Deactivate a plugin on a live WordPress site",
    )
}

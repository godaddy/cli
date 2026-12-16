use cli_engine::{RuntimeCommandSpec, Tier};

use crate::hosting::execution::{self, Action};

pub(super) fn command() -> RuntimeCommandSpec {
    execution::command(
        Action::new("plugin", "update", "plugin.update", true, Tier::Mutate),
        "Update a plugin on a live WordPress site",
    )
}

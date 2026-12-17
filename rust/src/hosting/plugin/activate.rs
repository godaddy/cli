use cli_engine::{RuntimeCommandSpec, Tier};

use crate::hosting::execution::{self, Action};

pub(super) fn command() -> RuntimeCommandSpec {
    execution::command(
        Action::new("plugin", "activate", "plugin.activate", true, Tier::Mutate),
        "Activate a plugin on a live WordPress site",
    )
}

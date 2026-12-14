use cli_engine::{RuntimeCommandSpec, Tier};

use crate::hosting::execution::{self, Action};

pub(super) fn command() -> RuntimeCommandSpec {
    execution::command(
        Action::new("plugin", "list", "plugin.list", false, Tier::Read),
        "List plugins on a live WordPress site",
    )
}

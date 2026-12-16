use cli_engine::{RuntimeCommandSpec, Tier};

use crate::hosting::execution::{self, Action};

pub(super) fn command() -> RuntimeCommandSpec {
    execution::command(
        Action::new("core", "version", "core.version", false, Tier::Read),
        "Show the WordPress version on a live site",
    )
}

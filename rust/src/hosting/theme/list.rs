use cli_engine::{RuntimeCommandSpec, Tier};

use crate::hosting::execution::{self, Action};

pub(super) fn command() -> RuntimeCommandSpec {
    execution::command(
        Action::new("theme", "list", "theme.list", false, Tier::Read),
        "List themes on a live WordPress site",
    )
}

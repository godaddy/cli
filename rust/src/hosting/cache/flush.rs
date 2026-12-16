use cli_engine::{RuntimeCommandSpec, Tier};

use crate::hosting::execution::{self, Action};

pub(super) fn command() -> RuntimeCommandSpec {
    execution::command(
        Action::new("cache", "flush", "cache.flush", false, Tier::Mutate),
        "Flush the cache on a live WordPress site",
    )
}

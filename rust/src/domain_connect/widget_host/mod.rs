//! Widget host subcommands: list, add and delete the hostnames where the
//! Domain Connect widget works

use cli_engine::{GroupSpec, RuntimeGroupSpec};

mod add;
mod common;
mod delete;
mod list;
#[cfg(test)]
mod test_support;

pub(super) fn group() -> RuntimeGroupSpec {
    RuntimeGroupSpec::new(
        GroupSpec::new(
            "widget-host",
            "Manage the hostnames where the Domain Connect widget works",
        )
        .with_long(
            "The Domain Connect widget is the component you add to your own site, so customers \
             can connect a domain from there. It works only on a page whose hostname you \
             registered.\n\
             \n\
             Submitting a template registers its provider ID for you. Register every other \
             hostname that shows the widget with `widget-host add`. Add the provider ID the \
             same way if `widget-host list` doesn't show it.\n\
             \n\
             Run `gddy guide domain-connect` for the full walkthrough.",
        )
        .with_alias("widget-hosts"),
    )
    .with_command(list::command())
    .with_command(add::command())
    .with_command(delete::command())
}

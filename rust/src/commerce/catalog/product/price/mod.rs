//! `gddy commerce catalog product price` — the prices of a variant, one in each
//! currency it is sold in.

mod fields;
mod output;
mod remove;
mod set;

use cli_engine::{GroupSpec, RuntimeGroupSpec};

pub(super) fn group() -> RuntimeGroupSpec {
    RuntimeGroupSpec::new(
        GroupSpec::new("price", "Set or remove a variant's price").with_long(
            "A variant has one price, in one currency, and may have a \
            compare-at price beside it: the price before a sale. A variant is \
            on sale while its compare-at price is more than zero. Set the price \
            with `price set` and take it away with `price remove`.",
        ),
    )
    .with_command(set::command())
    .with_command(remove::command())
}

#[cfg(test)]
mod tests;

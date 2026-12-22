//! `gddy domain renewal` — renew a domain you own: quote, then purchase.

use cli_engine::{GroupSpec, RuntimeGroupSpec};

mod cache;
mod errors;
mod purchase;
mod quote;
#[cfg(test)]
mod wire_tests;

pub(super) fn group() -> RuntimeGroupSpec {
    RuntimeGroupSpec::new(
        GroupSpec::new("renewal", "Quote and pay to renew a domain you own")
            .with_alias("renew")
            .with_alias("renewals")
            .with_long(
                "Renew a domain you own before it expires. Renewing is a \
                two-step flow: `quote` shows the price and locks it for about 10 \
                minutes, then `purchase` charges your account. Go to \
                `gddy guide domain-renewal` for the walkthrough.\n\
                \n\
                To renew automatically instead, use `gddy domain auto-renew set`.",
            ),
    )
    .with_command(quote::command())
    .with_command(purchase::command())
}

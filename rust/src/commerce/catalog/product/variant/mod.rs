//! `gddy commerce catalog product variant` — the variants of a product: the
//! versions of it that are sold, such as a size or a colour.

mod get;
mod list;
mod output;

use cli_engine::{GroupSpec, RuntimeGroupSpec};

pub(super) fn group() -> RuntimeGroupSpec {
    RuntimeGroupSpec::new(
        GroupSpec::new("variant", "Look at a product's variants").with_long(
            "A variant is a version of a product, such as a specific size or \
            color of a shirt. List a product's variants with \
            `variant list <product-id>`, and get detailed information about an \
            individual variant with `variant get <variant-id>`.",
        ),
    )
    .with_command(list::command())
    .with_command(get::command())
}

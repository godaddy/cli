//! `gddy commerce catalog product variant` — the variants of a product: the
//! versions of it that are sold, such as a size or a colour.

mod archive;
mod create;
mod fields;
mod get;
mod list;
mod output;
mod result;
mod update;

use cli_engine::{GroupSpec, RuntimeGroupSpec};

pub(in crate::commerce::catalog::product) use get::{parse_variant_id, variant_not_found};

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
    .with_command(create::command())
    .with_command(update::command())
    .with_command(archive::command())
}

#[cfg(test)]
mod tests;

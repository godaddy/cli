//! `gddy commerce` — merchant-facing commands over the Commerce Catalog and
//! Stores APIs.
//!
//! The group is in beta until the commerce team signs off that the commands are
//! ready, so it stays hidden at the default release stage.

mod catalog;
mod client;
mod onboarding;
pub(crate) mod store;

use cli_engine::{GroupSpec, Module, RuntimeGroupSpec, Stage};

pub(crate) fn module() -> Module {
    Module::new("Commerce", |_ctx| {
        RuntimeGroupSpec::new(
            GroupSpec::new("commerce", "Manage your GoDaddy Commerce store").with_long(
                "Work with your GoDaddy Commerce store.\n\
                \n\
                Start with `gddy commerce store use <store-id>`. Your store id is \
                on the \"Your stores\" page of the GoDaddy developer portal. No store \
                yet? Create a sandbox test store with \
                `gddy commerce store create --sandbox`.",
            ),
        )
        .with_group(store::group())
    })
    .with_feature_flag("commerce", Stage::Beta)
}

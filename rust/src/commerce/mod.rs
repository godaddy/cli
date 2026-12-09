//! `gddy commerce` — merchant-facing commands over the Commerce Catalog and
//! Stores APIs.
//!
//! Only `commerce store create` exists so far. The store-context layer it sits
//! beside is not reachable from any command yet, so the module tree is allowed
//! to be unused until the commands that call it land; that allowance is removed
//! with them.

#![expect(
    dead_code,
    reason = "the store context has no caller until `commerce store use` and the catalog commands land"
)]

pub(crate) mod onboarding;
pub(crate) mod store;

use cli_engine::{GroupSpec, Module, RuntimeGroupSpec, Stage};

pub fn module() -> Module {
    Module::new("Commerce", |_ctx| {
        RuntimeGroupSpec::new(
            GroupSpec::new("commerce", "Create and manage GoDaddy Commerce stores").with_long(
                "Work with GoDaddy Commerce stores.\n\
                \n\
                • store create --sandbox — create a sandbox test store for building and testing apps",
            ),
        )
        .with_group(store::group())
    })
    .with_feature_flag("commerce", Stage::Experimental)
}

#[macro_use]
mod declare;
#[cfg(test)]
mod allowlist_tests;
mod auth_scope;
mod command_tree;
mod declarations;
mod selector;
#[cfg(test)]
mod selector_tests;
#[cfg(test)]
mod tests;

pub(crate) use auth_scope::auth_scopes_command;
pub(crate) use command_tree::{command_path_aliases, command_scopes};
pub use declarations::*;
pub use declare::ScopeInfo;
pub(crate) use selector::{expand as expand_selectors, validate_login_args};

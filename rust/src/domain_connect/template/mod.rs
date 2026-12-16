//! Template subcommands: init, validate and submit, and create, which runs
//! all three

use cli_engine::{GroupSpec, RuntimeGroupSpec};

mod common;
mod create;
mod embed;
mod init;
mod interactive;
mod parsers;
mod settings;
mod submit;
mod types;
mod validate;

pub(super) fn group() -> RuntimeGroupSpec {
    RuntimeGroupSpec::new(
        GroupSpec::new(
            "template",
            "Create, check and submit Domain Connect templates",
        )
        .with_alias("templates"),
    )
    .with_command(create::command())
    .with_command(init::command())
    .with_command(validate::command())
    .with_command(submit::command())
}

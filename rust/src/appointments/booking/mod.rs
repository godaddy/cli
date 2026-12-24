mod delete;
mod get;
mod list;
mod participants;
mod reassign;
mod reschedule;
mod reserve;
mod slots;
mod transition;

use cli_engine::{GroupSpec, RuntimeGroupSpec};

pub(super) fn group() -> RuntimeGroupSpec {
    RuntimeGroupSpec::new(GroupSpec::new(
        "booking",
        "Find slots, reserve, and manage bookings",
    ))
    .with_command(slots::command())
    .with_command(reserve::command())
    .with_command(crate::appointments::examples::booking_example_command())
    .with_command(list::command())
    .with_command(get::command())
    .with_command(delete::command())
    .with_command(transition::submit_command())
    .with_command(transition::confirm_command())
    .with_command(transition::approve_command())
    .with_command(transition::decline_command())
    .with_command(transition::cancel_command())
    .with_command(transition::complete_command())
    .with_command(transition::no_show_command())
    .with_command(reschedule::command())
    .with_command(reassign::command())
    .with_command(participants::replace_command())
}

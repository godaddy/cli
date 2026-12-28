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

#[cfg(test)]
mod tests {
    use super::*;

    use crate::scopes::{
        APPOINTMENTS_BOOKING_DELETE, APPOINTMENTS_BOOKING_EXECUTE, APPOINTMENTS_BOOKING_READ,
        APPOINTMENTS_BOOKING_WRITE,
    };

    fn scopes(command: cli_engine::RuntimeCommandSpec) -> Vec<String> {
        command.spec.metadata().scopes
    }

    #[test]
    fn etag_mutations_include_booking_read() {
        assert_eq!(
            scopes(delete::command()),
            vec![
                APPOINTMENTS_BOOKING_READ.to_owned(),
                APPOINTMENTS_BOOKING_DELETE.to_owned()
            ]
        );
        assert_eq!(
            scopes(reschedule::command()),
            vec![
                APPOINTMENTS_BOOKING_READ.to_owned(),
                APPOINTMENTS_BOOKING_WRITE.to_owned()
            ]
        );
        assert_eq!(
            scopes(reassign::command()),
            vec![
                APPOINTMENTS_BOOKING_READ.to_owned(),
                APPOINTMENTS_BOOKING_EXECUTE.to_owned()
            ]
        );
        assert_eq!(
            scopes(participants::replace_command()),
            vec![
                APPOINTMENTS_BOOKING_READ.to_owned(),
                APPOINTMENTS_BOOKING_WRITE.to_owned()
            ]
        );
        assert_eq!(
            scopes(transition::approve_command()),
            vec![
                APPOINTMENTS_BOOKING_READ.to_owned(),
                APPOINTMENTS_BOOKING_EXECUTE.to_owned()
            ]
        );
        assert_eq!(
            scopes(transition::decline_command()),
            vec![
                APPOINTMENTS_BOOKING_READ.to_owned(),
                APPOINTMENTS_BOOKING_EXECUTE.to_owned()
            ]
        );
    }

    #[test]
    fn transitions_without_auto_etag_keep_a_single_scope() {
        assert_eq!(
            scopes(transition::submit_command()),
            vec![APPOINTMENTS_BOOKING_WRITE.to_owned()]
        );
        assert_eq!(
            scopes(transition::confirm_command()),
            vec![APPOINTMENTS_BOOKING_EXECUTE.to_owned()]
        );
        assert_eq!(
            scopes(transition::cancel_command()),
            vec![APPOINTMENTS_BOOKING_WRITE.to_owned()]
        );
        assert_eq!(
            scopes(transition::complete_command()),
            vec![APPOINTMENTS_BOOKING_EXECUTE.to_owned()]
        );
        assert_eq!(
            scopes(transition::no_show_command()),
            vec![APPOINTMENTS_BOOKING_EXECUTE.to_owned()]
        );
    }
}

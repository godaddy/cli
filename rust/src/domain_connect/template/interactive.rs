//! Interactive prompts for a template's DNS records, used by `template init`
//! and `template create`. Asked through the engine's [`Prompter`] so they
//! share cancel, validation and testing behaviour with every other
//! interactive command.

use std::io::Write;
use std::sync::Arc;

use cli_engine::prompt::{Prompter, TextValidator};

use super::parsers::{self, Need};
use super::types::{Record, RecordKind, Template};
use crate::error::GddyError;

/// Said once, above the first record's questions.
const RECORDS_GUIDANCE: &str = "Add the DNS records your service needs. You can change them \
     later in the template file.\nFor a value that differs for each customer, enter a variable: a \
     name between percent signs, such as %ip%.";

/// Asked after each record.
const ANOTHER_RECORD: &str = "Add another DNS record?";

/// The entry in the record type list that ends the questions.
const NO_MORE_RECORDS: &str = "No more records";

/// Said above the questions of every record after the first.
const ESC_TIP: &str = "To leave this record out, press Esc. The records you already added stay \
     in the template.";

/// Said when a record was given up part way.
const RECORD_LEFT_OUT: &str = "Left that record out. Press Esc again to cancel without saving \
     anything.";

fn nonempty(input: &str) -> Result<(), String> {
    if input.is_empty() {
        Err("A value is required.".to_owned())
    } else {
        Ok(())
    }
}

/// Whether `err` is a question the user cancelled, with Esc or Ctrl+C. The
/// engine reports the two the same way.
fn cancelled(err: &cli_engine::CliCoreError) -> bool {
    cli_engine::exit_code_for_error(err) == cli_engine::prompt::CANCELLED_EXIT_CODE
}

/// Asks for the template's DNS records. A template is of no use without a
/// record, so the first one is asked for straight away, under a line of
/// guidance written to `notice`. After each record the user is asked whether
/// to add another.
///
/// A yes can be taken back in two ways once the template has a record. The
/// record type list has an entry that ends the questions. And cancelling any
/// question of the record being added leaves that one record out and goes
/// back to the offer, where a second cancel ends the command. While the
/// template has no record there is nothing to go back to, so a cancel ends
/// the command as it does everywhere else.
pub(super) fn prompt_records(
    prompter: &dyn Prompter,
    notice: &mut dyn Write,
    template: &mut Template,
) -> cli_engine::Result<()> {
    // A failure to write a line is ignored here and below: the questions
    // still make sense without it.
    drop(writeln!(notice, "\n{RECORDS_GUIDANCE}"));
    loop {
        let has_records = !template.records.is_empty();
        if has_records {
            drop(writeln!(notice, "{ESC_TIP}"));
        }
        match prompt_one(prompter, has_records) {
            Ok(Some(record)) => template.records.push(record),
            Ok(None) => return Ok(()),
            Err(err) if has_records && cancelled(&err) => {
                drop(writeln!(notice, "{RECORD_LEFT_OUT}"));
            }
            Err(err) => return Err(err),
        }
        if !prompter.confirm(ANOTHER_RECORD, false)? {
            return Ok(());
        }
    }
}

/// Asks for one record: its type, then its values. `None` means the user
/// chose to add no more, which is offered only when `can_finish` is set.
fn prompt_one(prompter: &dyn Prompter, can_finish: bool) -> cli_engine::Result<Option<Record>> {
    let Some(kind) = prompt_kind(prompter, can_finish)? else {
        return Ok(None);
    };
    prompt_record(prompter, kind).map(Some)
}

/// The record types the prompts offer. The two redirects and APEXCNAME are
/// not listed; a flag or an edit to the file adds one of those.
fn offered() -> impl Iterator<Item = RecordKind> {
    RecordKind::ALL.into_iter().filter(|kind| {
        !matches!(
            kind,
            RecordKind::Redir301 | RecordKind::Redir302 | RecordKind::Apexcname
        )
    })
}

/// The entries of the record type list, in the order shown. `None` is the
/// entry that ends the questions. It comes first, where the cursor starts
/// and where it shows without scrolling, so Enter takes back a yes given by
/// mistake.
fn choices(can_finish: bool) -> Vec<Option<RecordKind>> {
    can_finish
        .then_some(None)
        .into_iter()
        .chain(offered().map(Some))
        .collect()
}

/// How an entry of the record type list reads.
fn label(choice: Option<RecordKind>) -> String {
    match choice {
        Some(kind) => format!("{} ({})", kind.name(), kind.description()),
        None => NO_MORE_RECORDS.to_owned(),
    }
}

/// Asks which type of record to add. `None` means the user chose to add no
/// more, which is offered only when `can_finish` is set.
fn prompt_kind(
    prompter: &dyn Prompter,
    can_finish: bool,
) -> cli_engine::Result<Option<RecordKind>> {
    let choices = choices(can_finish);
    let options: Vec<String> = choices.iter().copied().map(label).collect();
    let index = prompter.select("Record type", &options)?;
    choices.get(index).copied().ok_or_else(|| {
        cli_engine::CliCoreError::message(format!("record type {index} is not in the list"))
    })
}

fn prompt_record(prompter: &dyn Prompter, kind: RecordKind) -> cli_engine::Result<Record> {
    let mut record = Record::new(kind);
    for field in parsers::fields(kind) {
        let default = match &field.need {
            // Not asked for: a flag sets an optional attribute, or the file
            // is edited afterward.
            Need::Optional => continue,
            Need::Required => None,
            // The prompter shows the default itself; repeating it in the
            // label printed it twice.
            Need::Default(default) => Some(*default),
        };
        let attr = field.attr;
        let check: TextValidator = Arc::new(move |input: &str| {
            nonempty(input)?;
            // Try the value on a scratch record so a bad one is explained
            // and asked again instead of ending the session.
            parsers::set(&mut Record::new(kind), kind, attr, input.to_owned())
                .map_err(|problem| problem.to_string())
        });
        let answer = prompter.text(field.label, default, Some(check))?;
        parsers::set(&mut record, kind, attr, answer).map_err(GddyError::into_cli_error)?;
    }
    Ok(record)
}

#[cfg(test)]
mod tests {
    use cli_engine::prompt::{Answer, ScriptedPrompter};

    use super::*;

    fn texts(answers: &[&str]) -> Vec<Answer> {
        answers.iter().map(|answer| Answer::text(*answer)).collect()
    }

    fn template() -> Template {
        Template::from_basic_inputs(
            "acme.com".to_owned(),
            "Acme".to_owned(),
            "email".to_owned(),
            "Email".to_owned(),
            "keys.acme.com".to_owned(),
            None,
        )
    }

    /// Runs the record prompts and returns what was written above them.
    fn ask(prompter: &ScriptedPrompter, template: &mut Template) -> cli_engine::Result<String> {
        let mut notice = Vec::new();
        prompt_records(prompter, &mut notice, template)?;
        Ok(String::from_utf8_lossy(&notice).into_owned())
    }

    fn offers(prompter: &ScriptedPrompter) -> usize {
        prompter
            .transcript()
            .iter()
            .filter(|line| line.as_str() == ANOTHER_RECORD)
            .count()
    }

    #[test]
    fn the_first_record_is_asked_for_without_an_offer() {
        // One A record taking the defaults for host and TTL, then no more.
        let mut answers = vec![Answer::Select(0)];
        answers.extend(texts(&["", "ip", ""]));
        answers.push(Answer::Confirm(false));
        let prompter = ScriptedPrompter::new(answers);

        let mut template = template();
        let notice = ask(&prompter, &mut template).expect("records");

        assert_eq!(template.records.len(), 1);
        assert_eq!(notice, format!("\n{RECORDS_GUIDANCE}\n"));
        let transcript = prompter.transcript();
        // The record type is the first thing asked: no yes/no comes before it.
        assert_eq!(transcript.first().map(String::as_str), Some("Record type"));
        assert_eq!(
            transcript.last().map(String::as_str),
            Some(ANOTHER_RECORD),
            "{transcript:?}"
        );
        assert_eq!(offers(&prompter), 1, "{transcript:?}");
        assert_eq!(prompter.remaining(), 0);
    }

    #[test]
    fn the_guidance_is_said_once_and_another_record_is_offered_after_each() {
        // An A record, yes to another, an MX record, then no more. From the
        // second record on the list starts with the entry that ends the
        // questions, so MX is the fifth entry there.
        let mut answers = vec![Answer::Select(0)];
        answers.extend(texts(&["", "ip", ""]));
        answers.extend([Answer::Confirm(true), Answer::Select(4)]);
        answers.extend(texts(&["", "mail.acme.com", "", ""]));
        answers.push(Answer::Confirm(false));
        let prompter = ScriptedPrompter::new(answers);

        let mut template = template();
        let notice = ask(&prompter, &mut template).expect("records");

        let types: Vec<&str> = template
            .records
            .iter()
            .map(|record| record.record_type.as_str())
            .collect();
        assert_eq!(types, ["A", "MX"]);
        assert_eq!(notice.matches(RECORDS_GUIDANCE).count(), 1, "{notice}");
        assert_eq!(offers(&prompter), 2, "{:?}", prompter.transcript());
        assert_eq!(prompter.remaining(), 0);
    }

    #[test]
    fn a_yes_given_by_mistake_is_taken_back_from_the_record_type_list() {
        // An A record, yes to another, then the entry that ends the
        // questions. The record already added is kept.
        let mut answers = vec![Answer::Select(0)];
        answers.extend(texts(&["www", "192.0.2.1", ""]));
        answers.extend([Answer::Confirm(true), Answer::Select(0)]);
        let prompter = ScriptedPrompter::new(answers);

        let mut template = template();
        ask(&prompter, &mut template).expect("records");

        assert_eq!(template.records.len(), 1);
        assert_eq!(template.records[0].record_type, "A");
        assert_eq!(template.records[0].host.as_deref(), Some("www"));
        assert_eq!(prompter.remaining(), 0);
        // Nothing is asked after the entry is picked.
        assert_eq!(
            prompter.transcript().last().map(String::as_str),
            Some("Record type")
        );
    }

    #[test]
    fn the_way_out_is_offered_only_after_the_first_record() {
        let first: Vec<String> = choices(false).into_iter().map(label).collect();
        assert!(!first.iter().any(|entry| entry == NO_MORE_RECORDS));
        assert_eq!(first.first().map(String::as_str), Some("A (IPv4 address)"));

        // It leads the later lists, where the cursor starts and where it
        // shows without scrolling.
        let later: Vec<String> = choices(true).into_iter().map(label).collect();
        assert_eq!(later.first().map(String::as_str), Some(NO_MORE_RECORDS));
        assert_eq!(later[1..], first[..]);
    }

    #[test]
    fn the_record_type_list_leaves_out_the_redirects_and_apexcname() {
        let names: Vec<&str> = offered().map(RecordKind::name).collect();
        assert_eq!(
            names,
            [
                "A", "AAAA", "CNAME", "MX", "TXT", "SRV", "NS", "SPFM", "CAA"
            ]
        );

        // The first list holds nine entries, so a tenth cannot be picked.
        let prompter = ScriptedPrompter::new([Answer::Select(9)]);
        let mut template = template();
        ask(&prompter, &mut template).expect_err("there is no tenth record type");
        assert!(template.records.is_empty());
    }

    #[test]
    fn a_blank_answer_to_the_offer_adds_no_more_records() {
        // The offer defaults to no, so pressing Enter ends the session.
        let mut answers = vec![Answer::Select(0)];
        answers.extend(texts(&["", "ip", "", ""]));
        let prompter = ScriptedPrompter::new(answers);

        let mut template = template();
        ask(&prompter, &mut template).expect("records");

        assert_eq!(template.records.len(), 1);
        assert_eq!(prompter.remaining(), 0);
    }

    #[test]
    fn a_record_session_takes_defaults_for_blank_answers() {
        // One MX record (the fourth kind) taking the defaults for host,
        // priority and TTL, then no more records.
        let mut answers = vec![Answer::Select(3)];
        answers.extend(texts(&["", "mail.acme.com", "", ""]));
        answers.push(Answer::Confirm(false));
        let prompter = ScriptedPrompter::new(answers);

        let mut template = template();
        ask(&prompter, &mut template).expect("records");
        assert_eq!(template.records.len(), 1);
        let record = &template.records[0];
        assert_eq!(record.record_type, "MX");
        assert_eq!(record.host.as_deref(), Some("@"));
        assert_eq!(record.points_to.as_deref(), Some("mail.acme.com"));
        assert_eq!(record.priority, Some(10));
        assert_eq!(record.ttl, Some(3600));
        assert_eq!(prompter.remaining(), 0);
    }

    #[test]
    fn no_record_type_asks_for_an_optional_attribute() {
        for (index, kind) in offered().enumerate() {
            // One answer for each attribute that is asked for: a value where
            // one is required, a blank to take the default elsewhere.
            let mut answers = vec![Answer::Select(index)];
            answers.extend(
                parsers::fields(kind)
                    .iter()
                    .filter_map(|field| match field.need {
                        // A variable is a value every record type takes.
                        Need::Required => Some(Answer::text("%value%")),
                        Need::Default(_) => Some(Answer::text("")),
                        Need::Optional => None,
                    }),
            );
            answers.push(Answer::Confirm(false));
            let prompter = ScriptedPrompter::new(answers);

            let mut template = template();
            ask(&prompter, &mut template).expect("records");

            let name = kind.name();
            assert_eq!(prompter.remaining(), 0, "{name}");
            let record = &template.records[0];
            assert_eq!(record.record_type, name);
            assert_eq!(record.group_id, None, "{name}");
            assert_eq!(record.essential, None, "{name}");
            assert_eq!(record.txt_conflict_matching_mode, None, "{name}");
            assert_eq!(record.txt_conflict_matching_prefix, None, "{name}");
            let asked = prompter.transcript().join("\n");
            for label in ["optional", "Group ID", "Essential", "Conflict matching"] {
                assert!(!asked.contains(label), "{name} asked for {label}: {asked}");
            }
        }
    }

    #[test]
    fn a_bad_record_value_is_asked_again_instead_of_ending_the_session() {
        let mut answers = vec![Answer::Select(0)];
        // An A record: host, value (a blank is refused, then an address),
        // TTL ("soon" is refused, then 600).
        answers.extend(texts(&["www", "", "192.0.2.1", "soon", "600"]));
        answers.push(Answer::Confirm(false));
        let prompter = ScriptedPrompter::new(answers);

        let mut template = template();
        ask(&prompter, &mut template).expect("records");
        let record = &template.records[0];
        assert_eq!(record.record_type, "A");
        assert_eq!(record.host.as_deref(), Some("www"));
        assert_eq!(record.points_to.as_deref(), Some("192.0.2.1"));
        assert_eq!(record.ttl, Some(600));
        assert_eq!(prompter.remaining(), 0);
        let asked = prompter.transcript().join("\n");
        assert!(asked.contains("A value is required."), "{asked}");
        assert!(asked.contains("whole number"), "{asked}");
    }

    #[test]
    fn an_address_that_is_not_one_is_asked_again() {
        // An A record: an incomplete address and a host name are refused,
        // then a variable is taken.
        let mut answers = vec![Answer::Select(0)];
        answers.extend(texts(&["", "192.0.2", "sites.acme.com", "%ip%", ""]));
        answers.push(Answer::Confirm(false));
        let prompter = ScriptedPrompter::new(answers);

        let mut template = template();
        ask(&prompter, &mut template).expect("records");

        assert_eq!(template.records[0].points_to.as_deref(), Some("%ip%"));
        assert_eq!(prompter.remaining(), 0);
        let asked = prompter.transcript().join("\n");
        assert!(
            asked.contains("'192.0.2' isn't an IPv4 address or a variable."),
            "{asked}"
        );
        assert!(
            asked.contains("'sites.acme.com' isn't an IPv4 address or a variable."),
            "{asked}"
        );
    }

    #[test]
    fn a_variable_typed_for_a_number_is_asked_again() {
        // An MX record: a variable is refused for the priority and for the
        // TTL, then a number is taken for each.
        let mut answers = vec![Answer::Select(3)];
        answers.extend(texts(&["", "%mx%", "%priority%", "20", "%ttl%", "600"]));
        answers.push(Answer::Confirm(false));
        let prompter = ScriptedPrompter::new(answers);

        let mut template = template();
        ask(&prompter, &mut template).expect("records");

        let record = &template.records[0];
        assert_eq!(record.points_to.as_deref(), Some("%mx%"));
        assert_eq!(record.priority, Some(20));
        assert_eq!(record.ttl, Some(600));
        assert_eq!(prompter.remaining(), 0);
        let asked = prompter.transcript().join("\n");
        assert_eq!(
            asked.matches("A variable isn't accepted here.").count(),
            2,
            "{asked}"
        );
    }

    #[test]
    fn only_a_record_s_main_value_is_asked_with_an_example_of_a_variable() {
        for kind in offered() {
            for field in parsers::fields(kind) {
                let main_value = matches!(
                    field.attr,
                    parsers::Attr::Value
                        | parsers::Attr::Data
                        | parsers::Attr::Rules
                        | parsers::Attr::Target
                );
                assert_eq!(
                    field.label.contains('%'),
                    main_value,
                    "{}: {}",
                    kind.name(),
                    field.label
                );
            }
        }
    }

    #[test]
    fn cancelling_the_first_record_stops_the_command() {
        // Nothing has been added yet, so there is nothing to go back to.
        let prompter =
            ScriptedPrompter::new([Answer::Select(0), Answer::text("www"), Answer::Cancel]);
        let mut template = template();
        let mut notice = Vec::new();
        let err = prompt_records(&prompter, &mut notice, &mut template).expect_err("cancelled");
        assert!(cancelled(&err), "{err}");
        assert!(template.records.is_empty());
        let notice = String::from_utf8_lossy(&notice);
        assert!(!notice.contains(ESC_TIP), "{notice}");
        assert!(!notice.contains(RECORD_LEFT_OUT), "{notice}");
    }

    /// The answers for one A record at `www`, the first entry of the first
    /// record type list.
    fn first_record() -> Vec<Answer> {
        let mut answers = vec![Answer::Select(0)];
        answers.extend(texts(&["www", "192.0.2.1", ""]));
        answers
    }

    #[test]
    fn cancelling_a_later_record_part_way_leaves_only_that_record_out() {
        // An A record, yes to another, an MX record (the fifth entry, after
        // the one that ends the questions) given up at its mail server, then
        // no to the offer that follows.
        let mut answers = first_record();
        answers.extend([
            Answer::Confirm(true),
            Answer::Select(4),
            Answer::text(""),
            Answer::Cancel,
            Answer::Confirm(false),
        ]);
        let prompter = ScriptedPrompter::new(answers);

        let mut template = template();
        let notice = ask(&prompter, &mut template).expect("the earlier record is kept");

        assert_eq!(template.records.len(), 1);
        assert_eq!(template.records[0].record_type, "A");
        assert_eq!(template.records[0].host.as_deref(), Some("www"));
        assert_eq!(prompter.remaining(), 0);
        // The user is told how before the record, and what happened after.
        assert_eq!(notice.matches(ESC_TIP).count(), 1, "{notice}");
        assert_eq!(notice.matches(RECORD_LEFT_OUT).count(), 1, "{notice}");
        // The cancel leads back to the offer, which is the last thing asked.
        let transcript = prompter.transcript();
        assert_eq!(
            transcript.last().map(String::as_str),
            Some(ANOTHER_RECORD),
            "{transcript:?}"
        );
        assert_eq!(offers(&prompter), 2, "{transcript:?}");
    }

    #[test]
    fn cancelling_at_a_later_record_type_list_goes_back_to_the_offer() {
        let mut answers = first_record();
        answers.extend([
            Answer::Confirm(true),
            Answer::Cancel,
            Answer::Confirm(false),
        ]);
        let prompter = ScriptedPrompter::new(answers);

        let mut template = template();
        let notice = ask(&prompter, &mut template).expect("the earlier record is kept");

        assert_eq!(template.records.len(), 1);
        assert_eq!(notice.matches(RECORD_LEFT_OUT).count(), 1, "{notice}");
        assert_eq!(prompter.remaining(), 0);
    }

    #[test]
    fn another_record_can_be_added_after_one_is_left_out() {
        // An A record, an MX record given up at its host, then a TXT record
        // (the sixth entry) taken to the end.
        let mut answers = first_record();
        answers.extend([
            Answer::Confirm(true),
            Answer::Select(4),
            Answer::Cancel,
            Answer::Confirm(true),
            Answer::Select(5),
        ]);
        answers.extend(texts(&["", "v=spf1 ~all", ""]));
        answers.push(Answer::Confirm(false));
        let prompter = ScriptedPrompter::new(answers);

        let mut template = template();
        let notice = ask(&prompter, &mut template).expect("records");

        let types: Vec<&str> = template
            .records
            .iter()
            .map(|record| record.record_type.as_str())
            .collect();
        assert_eq!(types, ["A", "TXT"]);
        assert_eq!(prompter.remaining(), 0);
        // The tip is said above each record after the first.
        assert_eq!(notice.matches(ESC_TIP).count(), 2, "{notice}");
        assert_eq!(notice.matches(RECORD_LEFT_OUT).count(), 1, "{notice}");
    }

    #[test]
    fn a_second_cancel_at_the_offer_stops_the_command() {
        let mut answers = first_record();
        answers.extend([
            Answer::Confirm(true),
            Answer::Select(4),
            Answer::Cancel,
            Answer::Cancel,
        ]);
        let prompter = ScriptedPrompter::new(answers);

        let mut template = template();
        let err = ask(&prompter, &mut template).expect_err("cancelled twice");
        assert!(cancelled(&err), "{err}");
        assert_eq!(prompter.remaining(), 0);
    }

    #[test]
    fn only_a_cancel_leaves_a_record_out() {
        // The answers run out part way through the second record, which is a
        // failure of another kind. It ends the questions with that error
        // instead of being taken for a record the user gave up.
        let mut answers = first_record();
        answers.extend([Answer::Confirm(true), Answer::Select(1)]);
        let prompter = ScriptedPrompter::new(answers);

        let mut template = template();
        let mut notice = Vec::new();
        let err = prompt_records(&prompter, &mut notice, &mut template).expect_err("no answers");
        assert!(!cancelled(&err), "{err}");
        assert!(err.to_string().contains("ran out of answers"), "{err}");
        let notice = String::from_utf8_lossy(&notice);
        assert!(!notice.contains(RECORD_LEFT_OUT), "{notice}");
    }

    #[test]
    fn cancelling_at_the_offer_keeps_the_records_out_of_a_finished_template() {
        // The record is complete, but the session did not end normally, so
        // the caller gets the error and writes nothing.
        let mut answers = vec![Answer::Select(0)];
        answers.extend(texts(&["", "ip", ""]));
        answers.push(Answer::Cancel);
        let prompter = ScriptedPrompter::new(answers);

        let mut template = template();
        let err = ask(&prompter, &mut template).expect_err("cancelled");
        assert!(err.to_string().contains("cancelled"), "{err}");
    }

    #[test]
    fn prompts_are_plain_text() {
        let mut answers = vec![Answer::Select(0)];
        answers.extend(texts(&["", "ip", ""]));
        answers.push(Answer::Confirm(false));
        let prompter = ScriptedPrompter::new(answers);

        let mut template = template();
        let notice = ask(&prompter, &mut template).expect("records");
        let asked = prompter.transcript().join("\n");
        assert!(asked.is_ascii(), "{asked}");
        assert!(notice.is_ascii(), "{notice}");
    }
}

//! What a cancelled question does to the record prompts.

use cli_engine::prompt::{Answer, ScriptedPrompter};

use super::tests::{a_record, ask, first, later, offers, template, texts, types, values};
use super::*;

#[test]
fn cancelling_the_first_record_stops_the_command() {
    // Nothing has been added yet, so there is nothing to go back to.
    let prompter =
        ScriptedPrompter::new([first(RecordKind::A), Answer::text("www"), Answer::Cancel]);
    let mut template = template();
    let mut notice = Vec::new();
    let err = prompt_records(&prompter, &mut notice, &mut template, false).expect_err("cancelled");
    assert!(cancelled(&err), "{err}");
    assert!(template.records.is_empty());
    let notice = String::from_utf8_lossy(&notice);
    assert!(!notice.contains(ESC_TIP), "{notice}");
    assert!(!notice.contains(RECORD_LEFT_OUT), "{notice}");
}

#[test]
fn cancelling_a_later_record_part_way_leaves_only_that_record_out() {
    // An A record, yes to another, an MX record given up after its name,
    // then no to the offer that follows.
    let mut answers = a_record("www");
    answers.extend([
        Answer::Confirm(true),
        later(RecordKind::Mx),
        Answer::text(""),
        Answer::Cancel,
        Answer::Confirm(false),
    ]);
    let prompter = ScriptedPrompter::new(answers);

    let mut template = template();
    let notice = ask(&prompter, &mut template).expect("the earlier record is kept");

    assert_eq!(types(&template), ["A"]);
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
fn a_record_given_up_after_its_variable_was_chosen_leaves_no_variable_behind() {
    // An A record, then an SRV record whose target differs for each
    // customer, given up at its weight. The A record that follows gets the
    // first variable of its kind, and the SRV record's is not in the file.
    let mut answers = a_record("www");
    answers.extend([Answer::Confirm(true), later(RecordKind::Srv)]);
    answers.extend(texts(&["_sip", "_tcp", ""]));
    answers.extend([Answer::Confirm(false), Answer::Cancel]);
    answers.extend([Answer::Confirm(true), later(RecordKind::A)]);
    answers.extend(values(RecordKind::A, false, None));
    answers.push(Answer::Confirm(false));
    let prompter = ScriptedPrompter::new(answers);

    let mut template = template();
    ask(&prompter, &mut template).expect("records");

    assert_eq!(prompter.remaining(), 0);
    assert_eq!(types(&template), ["A", "A"]);
    assert_eq!(template.records[1].points_to.as_deref(), Some("%ip%"));
    let written: Vec<&str> = template.records.iter().flat_map(record_texts).collect();
    assert!(!written.iter().any(|text| text.contains("%server%")));
}

#[test]
fn cancelling_at_a_later_record_type_list_goes_back_to_the_offer() {
    let mut answers = a_record("www");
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
    // An A record, an MX record given up at its name, then a TXT record
    // taken to the end.
    let mut answers = a_record("www");
    answers.extend([
        Answer::Confirm(true),
        later(RecordKind::Mx),
        Answer::Cancel,
        Answer::Confirm(true),
        later(RecordKind::Txt),
        Answer::text(""),
        Answer::Confirm(true),
        Answer::text("v=spf1 ~all"),
        Answer::Confirm(false),
    ]);
    let prompter = ScriptedPrompter::new(answers);

    let mut template = template();
    let notice = ask(&prompter, &mut template).expect("records");

    assert_eq!(types(&template), ["A", "TXT"]);
    assert_eq!(prompter.remaining(), 0);
    // The tip is said above each record after the first.
    assert_eq!(notice.matches(ESC_TIP).count(), 2, "{notice}");
    assert_eq!(notice.matches(RECORD_LEFT_OUT).count(), 1, "{notice}");
}

#[test]
fn a_second_cancel_at_the_offer_stops_the_command() {
    let mut answers = a_record("www");
    answers.extend([
        Answer::Confirm(true),
        later(RecordKind::Mx),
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
    let mut answers = a_record("www");
    answers.extend([Answer::Confirm(true), Answer::Select(1)]);
    let prompter = ScriptedPrompter::new(answers);

    let mut template = template();
    let mut notice = Vec::new();
    let err = prompt_records(&prompter, &mut notice, &mut template, false).expect_err("no answers");
    assert!(!cancelled(&err), "{err}");
    assert!(err.to_string().contains("ran out of answers"), "{err}");
    let notice = String::from_utf8_lossy(&notice);
    assert!(!notice.contains(RECORD_LEFT_OUT), "{notice}");
}

#[test]
fn cancelling_at_the_offer_keeps_the_records_out_of_a_finished_template() {
    // The record is complete, but the session did not end normally, so
    // the caller gets the error and writes nothing.
    let mut answers = a_record("");
    answers.push(Answer::Cancel);
    let prompter = ScriptedPrompter::new(answers);

    let mut template = template();
    let err = ask(&prompter, &mut template).expect_err("cancelled");
    assert!(err.to_string().contains("cancelled"), "{err}");
}

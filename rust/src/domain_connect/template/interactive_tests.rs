use cli_engine::prompt::{Answer, ScriptedPrompter};

use super::*;

const SAME_IP: &str = "Is the IP address the same for every customer?";

pub(super) fn texts(answers: &[&str]) -> Vec<Answer> {
    answers.iter().map(|answer| Answer::text(*answer)).collect()
}

pub(super) fn template() -> Template {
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
pub(super) fn ask(
    prompter: &ScriptedPrompter,
    template: &mut Template,
) -> cli_engine::Result<String> {
    let mut notice = Vec::new();
    prompt_records(prompter, &mut notice, template, false)?;
    Ok(String::from_utf8_lossy(&notice).into_owned())
}

/// Runs the record prompts of an `--advanced` run and returns what was
/// written above them.
fn ask_advanced(prompter: &ScriptedPrompter, template: &mut Template) -> String {
    let mut notice = Vec::new();
    prompt_records(prompter, &mut notice, template, true).expect("records");
    String::from_utf8_lossy(&notice).into_owned()
}

pub(super) fn offers(prompter: &ScriptedPrompter) -> usize {
    prompter
        .transcript()
        .iter()
        .filter(|line| line.as_str() == ANOTHER_RECORD)
        .count()
}

fn offered() -> impl Iterator<Item = RecordKind> {
    OFFERED.into_iter().map(|(kind, _)| kind)
}

/// Picks `kind` from the first record type list.
pub(super) fn first(kind: RecordKind) -> Answer {
    let entry = offered().position(|offered| offered == kind);
    Answer::Select(entry.expect("an offered record type"))
}

/// Picks `kind` from a later list, which starts with the entry that ends
/// the questions.
pub(super) fn later(kind: RecordKind) -> Answer {
    match first(kind) {
        Answer::Select(entry) => Answer::Select(entry + 1),
        other => other,
    }
}

/// Whether a plain run asks if this value is the same for every customer.
fn asks_whether_it_differs(kind: RecordKind, attr: Attr) -> bool {
    matches!(
        plain(kind, attr),
        Some(Plain::Value {
            differs: Some(_),
            ..
        })
    )
}

/// The lines a plain run shows for an attribute in place of its label.
fn plain_wording(kind: RecordKind, attr: Attr) -> Vec<&'static str> {
    match plain(kind, attr) {
        Some(Plain::Name) => vec![WHICH_NAME],
        Some(Plain::Value { label, differs }) => std::iter::once(label)
            .chain(differs.map(|differs| differs.same))
            .collect(),
        None => Vec::new(),
    }
}

/// A value the required attribute of a record takes.
fn sample(kind: RecordKind, attr: Attr) -> &'static str {
    match (kind, attr) {
        (RecordKind::A, Attr::Value) => "192.0.2.1",
        (RecordKind::Aaaa, Attr::Value) => "2001:db8::1",
        _ => "value.acme.com",
    }
}

/// The answers a plain run takes for the values of one record: a value where
/// one is required, Enter where there is a default. `same` answers the yes
/// or no about the value being the same for every customer, and `priority`
/// is typed where a priority is asked for.
pub(super) fn values(kind: RecordKind, same: bool, priority: Option<&str>) -> Vec<Answer> {
    let mut answers = Vec::new();
    for field in parsers::fields(kind) {
        match field.need {
            Need::Required if asks_whether_it_differs(kind, field.attr) => {
                answers.push(Answer::Confirm(same));
                if same {
                    answers.push(Answer::text(sample(kind, field.attr)));
                }
            }
            Need::Required => answers.push(Answer::text(sample(kind, field.attr))),
            Need::Default(_) => answers.push(Answer::text("")),
            Need::Preset(_) if field.attr == Attr::Priority => {
                answers.extend(priority.map(Answer::text));
            }
            Need::Preset(_) | Need::Optional => {}
        }
    }
    answers
}

/// The answers for one A record picked from the first list: `host` for its
/// name, yes to the same address for every customer, then the address.
pub(super) fn a_record(host: &str) -> Vec<Answer> {
    vec![
        first(RecordKind::A),
        Answer::text(host),
        Answer::Confirm(true),
        Answer::text("192.0.2.1"),
    ]
}

/// The main value of a record, whichever attribute holds it.
fn main_value(record: &Record) -> Option<&str> {
    [
        &record.points_to,
        &record.target,
        &record.data,
        &record.spf_rules,
    ]
    .into_iter()
    .find_map(|value| value.as_deref())
}

pub(super) fn types(template: &Template) -> Vec<&str> {
    template
        .records
        .iter()
        .map(|record| record.record_type.as_str())
        .collect()
}

#[test]
fn the_first_record_is_asked_for_without_an_offer() {
    // One A record taking the default for its name, then no more.
    let mut answers = a_record("");
    answers.push(Answer::Confirm(false));
    let prompter = ScriptedPrompter::new(answers);

    let mut template = template();
    let notice = ask(&prompter, &mut template).expect("records");

    assert_eq!(template.records.len(), 1);
    assert_eq!(notice, format!("\n{RECORDS_GUIDANCE}\n"));
    let transcript = prompter.transcript();
    // The record type is the first thing asked: no yes/no comes before it.
    assert_eq!(transcript.first().map(String::as_str), Some(WHAT_FOR));
    assert_eq!(
        transcript.last().map(String::as_str),
        Some(ANOTHER_RECORD),
        "{transcript:?}"
    );
    assert_eq!(offers(&prompter), 1, "{transcript:?}");
    assert_eq!(prompter.remaining(), 0);
}

#[test]
fn a_plain_run_asks_in_plain_words() {
    // One A record: Enter for the name, yes to the same address for every
    // customer, then the address.
    let mut answers = a_record("");
    answers.push(Answer::Confirm(false));
    let prompter = ScriptedPrompter::new(answers);

    let mut template = template();
    ask(&prompter, &mut template).expect("records");

    assert_eq!(
        prompter.transcript(),
        [
            "What is this record for?",
            "Which name is this for? Press Enter for the domain itself, or enter a subdomain \
             such as www",
            SAME_IP,
            "IP address, such as 192.0.2.1",
            "Add another DNS record?",
        ]
    );
    // Enter at the name stands for the domain itself, which is written @.
    let record = &template.records[0];
    assert_eq!(record.host.as_deref(), Some("@"));
    assert_eq!(record.points_to.as_deref(), Some("192.0.2.1"));
}

#[test]
fn an_advanced_run_asks_in_dns_terms_with_one_question_for_the_value() {
    // An A record: Enter keeps @, a word is taken as a variable, and Enter
    // again for the TTL, the group ID and essential.
    let mut answers = vec![first(RecordKind::A)];
    answers.extend(texts(&["", "ip", "", "", ""]));
    answers.push(Answer::Confirm(false));
    let prompter = ScriptedPrompter::new(answers);

    let mut template = template();
    let notice = ask_advanced(&prompter, &mut template);

    assert_eq!(prompter.remaining(), 0);
    let transcript = prompter.transcript();
    assert_eq!(
        transcript[..3],
        [
            "What is this record for?",
            "Host (@ is the root of the domain)",
            "IPv4 address, or a variable such as %ip%",
        ]
    );
    assert!(
        !transcript
            .iter()
            .any(|line| line.ends_with("for every customer?")),
        "{transcript:?}"
    );
    assert_eq!(template.records[0].host.as_deref(), Some("@"));
    assert_eq!(template.records[0].points_to.as_deref(), Some("%ip%"));
    // The variable is the user's to type here, so the syntax is explained.
    assert_eq!(notice.matches(VARIABLES_GUIDANCE).count(), 1, "{notice}");
}

#[test]
fn the_guidance_is_said_once_and_another_record_is_offered_after_each() {
    // An A record, yes to another, an MX record, then no more.
    let mut answers = a_record("");
    answers.extend([Answer::Confirm(true), later(RecordKind::Mx)]);
    answers.extend(values(RecordKind::Mx, true, None));
    answers.push(Answer::Confirm(false));
    let prompter = ScriptedPrompter::new(answers);

    let mut template = template();
    let notice = ask(&prompter, &mut template).expect("records");

    assert_eq!(types(&template), ["A", "MX"]);
    assert_eq!(notice.matches(RECORDS_GUIDANCE).count(), 1, "{notice}");
    assert_eq!(offers(&prompter), 2, "{:?}", prompter.transcript());
    assert_eq!(prompter.remaining(), 0);
}

#[test]
fn a_yes_given_by_mistake_is_taken_back_from_the_record_type_list() {
    // An A record, yes to another, then the entry that ends the questions.
    // The record already added is kept.
    let mut answers = a_record("www");
    answers.extend([Answer::Confirm(true), Answer::Select(0)]);
    let prompter = ScriptedPrompter::new(answers);

    let mut template = template();
    ask(&prompter, &mut template).expect("records");

    assert_eq!(types(&template), ["A"]);
    assert_eq!(template.records[0].host.as_deref(), Some("www"));
    assert_eq!(prompter.remaining(), 0);
    // Nothing is asked after the entry is picked.
    assert_eq!(
        prompter.transcript().last().map(String::as_str),
        Some(WHAT_FOR)
    );
}

#[test]
fn the_record_type_list_says_what_each_record_is_for() {
    // Each entry ends with its type, so typing the type still finds it.
    let first: Vec<String> = choices(false).into_iter().map(label).collect();
    assert_eq!(
        first,
        [
            "Point a name at a server's IPv4 address (A)",
            "Point a name at another host name (CNAME)",
            "Receive email (MX)",
            "Prove who owns the domain, or hold other text (TXT)",
            "Send email from the domain (SPFM)",
            "Point a name at a server's IPv6 address (AAAA)",
            "Tell apps where a service runs (SRV)",
            "Hand a subdomain to other name servers (NS)",
            "Choose who can issue certificates for the domain (CAA)",
        ]
    );

    // The way out is offered only after the first record. It leads the
    // later lists, where the cursor starts and where it shows without
    // scrolling.
    let later: Vec<String> = choices(true).into_iter().map(label).collect();
    assert_eq!(later.first().map(String::as_str), Some(NO_MORE_RECORDS));
    assert_eq!(later[1..], first[..]);
}

#[test]
fn the_record_type_list_leaves_out_the_redirects_and_apexcname() {
    let left_out: Vec<&str> = RecordKind::ALL
        .into_iter()
        .filter(|kind| !offered().any(|offered| offered == *kind))
        .map(RecordKind::name)
        .collect();
    assert_eq!(left_out, ["REDIR301", "REDIR302", "APEXCNAME"]);

    // The first list holds nine entries, so a tenth cannot be picked.
    let prompter = ScriptedPrompter::new([Answer::Select(9)]);
    let mut template = template();
    ask(&prompter, &mut template).expect_err("there is no tenth record type");
    assert!(template.records.is_empty());
}

#[test]
fn a_blank_answer_to_the_offer_adds_no_more_records() {
    // The offer defaults to no, so pressing Enter ends the session.
    let mut answers = a_record("");
    answers.push(Answer::text(""));
    let prompter = ScriptedPrompter::new(answers);

    let mut template = template();
    ask(&prompter, &mut template).expect("records");

    assert_eq!(template.records.len(), 1);
    assert_eq!(prompter.remaining(), 0);
}

#[test]
fn a_record_session_takes_defaults_for_blank_answers() {
    // One MX record taking the default for its name, then no more records.
    // Enter at the yes or no means the mail server is the same for every
    // customer. The priority and the TTL are set without a question.
    let mut answers = vec![first(RecordKind::Mx)];
    answers.extend(texts(&["", "", "mail.acme.com"]));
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
fn a_plain_run_asks_for_no_optional_attribute_ttl_or_priority() {
    for kind in offered() {
        let mut answers = vec![first(kind)];
        answers.extend(values(kind, true, None));
        answers.push(Answer::Confirm(false));
        let prompter = ScriptedPrompter::new(answers);

        let mut template = template();
        let notice = ask(&prompter, &mut template).expect("records");

        let name = kind.name();
        assert_eq!(prompter.remaining(), 0, "{name}");
        let record = &template.records[0];
        assert_eq!(record.record_type, name);
        // The TTL is written without a question and without a mention,
        // and so is the priority of a record type that has one.
        assert_eq!(record.ttl, Some(3600), "{name}");
        let has_priority = matches!(kind, RecordKind::Mx | RecordKind::Srv);
        assert_eq!(record.priority, has_priority.then_some(10), "{name}");
        assert!(!notice.contains("TTL"), "{name}: {notice}");
        assert!(!notice.contains("priority"), "{name}: {notice}");
        assert_eq!(record.group_id, None, "{name}");
        assert_eq!(record.essential, None, "{name}");
        assert_eq!(record.txt_conflict_matching_mode, None, "{name}");
        assert_eq!(record.txt_conflict_matching_prefix, None, "{name}");
        let asked = prompter.transcript().join("\n");
        for label in [
            "optional",
            "Group ID",
            "Essential",
            "Conflict matching",
            "TTL",
            "Priority",
        ] {
            assert!(!asked.contains(label), "{name} asked for {label}: {asked}");
        }
        // Nor is a variable shown or mentioned: the command writes one for
        // a value that differs, so this user has no syntax to learn.
        for text in [asked.as_str(), notice.as_str()] {
            assert!(!text.contains('%'), "{name}: {text}");
            assert!(!text.contains("variable"), "{name}: {text}");
        }
    }
}

#[test]
fn a_plain_run_asks_for_a_priority_once_the_template_has_a_record_of_the_type() {
    let with_priority: Vec<RecordKind> = offered()
        .filter(|kind| {
            parsers::fields(*kind)
                .iter()
                .any(|field| field.attr == Attr::Priority)
        })
        .collect();
    // The guidance of an advanced run names these two types.
    let names: Vec<&str> = with_priority.iter().map(|kind| kind.name()).collect();
    assert_eq!(names, ["MX", "SRV"]);

    for kind in with_priority {
        // The record, then two more of its type: one given priority 20,
        // one where Enter keeps the default.
        let mut answers = vec![first(kind)];
        answers.extend(values(kind, true, None));
        answers.extend([Answer::Confirm(true), later(kind)]);
        answers.extend(values(kind, true, Some("20")));
        answers.extend([Answer::Confirm(true), later(kind)]);
        answers.extend(values(kind, true, Some("")));
        answers.push(Answer::Confirm(false));
        let prompter = ScriptedPrompter::new(answers);

        let mut template = template();
        ask(&prompter, &mut template).expect("records");

        let name = kind.name();
        assert_eq!(prompter.remaining(), 0, "{name}");
        let priorities: Vec<Option<i32>> = template
            .records
            .iter()
            .map(|record| record.priority)
            .collect();
        assert_eq!(priorities, [Some(10), Some(20), Some(10)], "{name}");
        let transcript = prompter.transcript();
        let asked = transcript
            .iter()
            .filter(|line| line.as_str() == "Priority (the lowest number is tried first)")
            .count();
        assert_eq!(asked, 2, "{name}: {transcript:?}");
        // A second record of a type is no reason to ask for its TTL.
        assert!(
            !transcript.iter().any(|line| line.contains("TTL")),
            "{name}: {transcript:?}"
        );
    }
}

#[test]
fn a_record_of_another_type_brings_no_priority_question() {
    // An SRV record, then an MX record. Neither is the second of its type.
    let mut answers = vec![first(RecordKind::Srv)];
    answers.extend(values(RecordKind::Srv, true, None));
    answers.extend([Answer::Confirm(true), later(RecordKind::Mx)]);
    answers.extend(values(RecordKind::Mx, true, None));
    answers.push(Answer::Confirm(false));
    let prompter = ScriptedPrompter::new(answers);

    let mut template = template();
    ask(&prompter, &mut template).expect("records");

    assert_eq!(prompter.remaining(), 0);
    let asked = prompter.transcript().join("\n");
    assert!(!asked.contains("Priority"), "{asked}");
    assert_eq!(template.records[0].priority, Some(10));
    assert_eq!(template.records[1].priority, Some(10));
}

#[test]
fn a_value_that_differs_for_each_customer_is_written_as_a_variable() {
    let expected = [
        (RecordKind::A, "%ip%"),
        (RecordKind::Aaaa, "%ip6%"),
        (RecordKind::Cname, "%target%"),
        (RecordKind::Mx, "%mx%"),
        (RecordKind::Ns, "%ns%"),
        (RecordKind::Txt, "%text%"),
        (RecordKind::Srv, "%server%"),
    ];
    for (kind, variable) in expected {
        // No to the yes or no, and no question for the value follows it.
        let mut answers = vec![first(kind)];
        answers.extend(values(kind, false, None));
        answers.push(Answer::Confirm(false));
        let prompter = ScriptedPrompter::new(answers);

        let mut template = template();
        let notice = ask(&prompter, &mut template).expect("records");

        let name = kind.name();
        assert_eq!(prompter.remaining(), 0, "{name}");
        assert_eq!(main_value(&template.records[0]), Some(variable), "{name}");
        assert!(parsers::has_variables(variable), "{name}");
        // The user is told the name the command chose.
        assert_eq!(
            notice.matches(&variable_written(variable)).count(),
            1,
            "{name}: {notice}"
        );
        let transcript = prompter.transcript();
        let asked = transcript
            .iter()
            .filter(|line| line.ends_with("for every customer?"))
            .count();
        assert_eq!(asked, 1, "{name}: {transcript:?}");
        assert!(
            !transcript.iter().any(|line| line.contains('%')),
            "{name}: {transcript:?}"
        );
    }
}

#[test]
fn a_value_that_is_the_provider_s_own_is_asked_for_without_a_yes_or_no() {
    // The rules of an SPFM record and the value of a CAA record say what the
    // provider allows, so neither is offered as a variable.
    let asking: Vec<&str> = offered()
        .filter(|kind| {
            parsers::fields(*kind)
                .iter()
                .any(|field| asks_whether_it_differs(*kind, field.attr))
        })
        .map(RecordKind::name)
        .collect();
    assert_eq!(asking, ["A", "CNAME", "MX", "TXT", "AAAA", "SRV", "NS"]);

    let mut answers = vec![first(RecordKind::Spfm)];
    answers.extend(texts(&["", "include:_spf.acme.com"]));
    answers.push(Answer::Confirm(false));
    let prompter = ScriptedPrompter::new(answers);

    let mut template = template();
    ask(&prompter, &mut template).expect("records");

    assert_eq!(
        template.records[0].spf_rules.as_deref(),
        Some("include:_spf.acme.com")
    );
    assert_eq!(
        prompter.transcript()[1..],
        [
            WHICH_NAME,
            "SPF rules, such as include:_spf.example.com",
            ANOTHER_RECORD,
        ]
    );
}

#[test]
fn each_record_whose_value_differs_gets_a_variable_of_its_own() {
    // Three A records and a CNAME record, each with a value that differs.
    // Two addresses need not be the same one, so each has its own variable.
    let mut answers = vec![first(RecordKind::A)];
    answers.extend(values(RecordKind::A, false, None));
    for kind in [RecordKind::A, RecordKind::A, RecordKind::Cname] {
        answers.extend([Answer::Confirm(true), later(kind)]);
        answers.extend(values(kind, false, None));
    }
    answers.push(Answer::Confirm(false));
    let prompter = ScriptedPrompter::new(answers);

    let mut template = template();
    let notice = ask(&prompter, &mut template).expect("records");

    assert_eq!(prompter.remaining(), 0);
    let written: Vec<Option<&str>> = template.records.iter().map(main_value).collect();
    assert_eq!(
        written,
        [Some("%ip%"), Some("%ip2%"), Some("%ip3%"), Some("%target%")]
    );
    assert!(notice.contains(&variable_written("%ip2%")), "{notice}");
}

#[test]
fn a_variable_a_record_already_uses_is_not_written_again() {
    // A variable counts wherever it is: inside a longer value, and in an
    // attribute other than the one being written.
    let mut alias = Record::new(RecordKind::Cname);
    alias.points_to = Some("%region%.sites.%target%.acme.com".to_owned());
    let mut text = Record::new(RecordKind::Txt);
    text.data = Some("acme=%target2%".to_owned());
    let records = [alias, text];

    assert_eq!(free_variable("target", &[]), "%target%");
    assert_eq!(free_variable("target", &records[..1]), "%target2%");
    assert_eq!(free_variable("target", &records), "%target3%");
    assert_eq!(free_variable("ip", &records), "%ip%");
}

#[test]
fn a_plain_run_has_its_own_words_for_every_name_and_main_value() {
    for kind in offered() {
        for field in parsers::fields(kind) {
            let reworded = matches!(
                field.attr,
                Attr::Host | Attr::Name | Attr::Value | Attr::Data | Attr::Rules | Attr::Target
            );
            let wording = plain_wording(kind, field.attr);
            let context = format!("{}: {}", kind.name(), field.label);
            assert_eq!(!wording.is_empty(), reworded, "{context}");
            for line in wording {
                assert!(!line.contains('%'), "{context}: {line}");
                assert!(!line.contains('@'), "{context}: {line}");
                assert!(!line.contains("variable"), "{context}: {line}");
                assert!(line.is_ascii(), "{context}: {line}");
            }
        }
    }
}

#[test]
fn an_advanced_run_asks_for_the_ttl_priority_and_every_optional_attribute() {
    for kind in offered() {
        // A value where one is required, a blank everywhere else.
        let mut answers = vec![first(kind)];
        answers.extend(parsers::fields(kind).iter().map(|field| match field.need {
            Need::Required => Answer::text("%value%"),
            Need::Default(_) | Need::Preset(_) | Need::Optional => Answer::text(""),
        }));
        answers.push(Answer::Confirm(false));
        let prompter = ScriptedPrompter::new(answers);

        let mut template = template();
        let notice = ask_advanced(&prompter, &mut template);

        let name = kind.name();
        assert_eq!(prompter.remaining(), 0, "{name}");
        let record = &template.records[0];
        // The TTL and the priority are asked for, under a line that says
        // what Enter keeps, and Enter keeps it.
        assert_eq!(notice.matches(&defaults_guidance()).count(), 1, "{notice}");
        assert!(notice.contains("defaults to 3600 seconds"), "{notice}");
        assert!(notice.contains("defaults to 10."), "{notice}");
        assert!(notice.is_ascii(), "{notice}");
        assert_eq!(record.ttl, Some(3600), "{name}");
        let has_priority = matches!(kind, RecordKind::Mx | RecordKind::Srv);
        assert_eq!(record.priority, has_priority.then_some(10), "{name}");
        for field in parsers::fields(kind) {
            if matches!(field.need, Need::Preset(_)) {
                assert!(
                    prompter.transcript().iter().any(|line| line == field.label),
                    "{name}: {}",
                    field.label
                );
            }
        }
        assert_eq!(record.group_id, None, "{name}");
        assert_eq!(record.essential, None, "{name}");
        assert_eq!(record.txt_conflict_matching_mode, None, "{name}");
        assert_eq!(record.txt_conflict_matching_prefix, None, "{name}");
        // Each optional attribute is asked once, marked as optional, and
        // nothing else carries the mark.
        let transcript = prompter.transcript();
        let marked: Vec<&str> = transcript
            .iter()
            .map(String::as_str)
            .filter(|line| line.ends_with(" (optional)"))
            .collect();
        let optional: Vec<String> = parsers::fields(kind)
            .iter()
            .filter(|field| matches!(field.need, Need::Optional))
            .map(|field| format!("{} (optional)", field.label))
            .collect();
        assert_eq!(marked, optional, "{name}");
        assert!(!optional.is_empty(), "{name}");
    }
}

#[test]
fn an_advanced_run_writes_the_optional_attributes_it_is_given() {
    // A TXT record: host and TTL take their defaults, "sometimes" is
    // refused for essential, then OnApply is taken.
    let mut answers = vec![first(RecordKind::Txt)];
    answers.extend(texts(&[
        "",
        "%verification%",
        "",
        "Prefix",
        "acme-verification=",
        "mail",
        "sometimes",
        "OnApply",
    ]));
    answers.push(Answer::Confirm(false));
    let prompter = ScriptedPrompter::new(answers);

    let mut template = template();
    ask_advanced(&prompter, &mut template);

    assert_eq!(prompter.remaining(), 0);
    let record = &template.records[0];
    assert_eq!(record.record_type, "TXT");
    assert_eq!(record.host.as_deref(), Some("@"));
    assert_eq!(record.ttl, Some(3600));
    assert_eq!(
        record.txt_conflict_matching_mode,
        Some(crate::domain_connect::template::types::TxtConflictMode::Prefix)
    );
    assert_eq!(
        record.txt_conflict_matching_prefix.as_deref(),
        Some("acme-verification=")
    );
    assert_eq!(record.group_id.as_deref(), Some("mail"));
    assert_eq!(
        record.essential,
        Some(crate::domain_connect::template::types::Essential::OnApply)
    );
    let asked = prompter.transcript().join("\n");
    assert!(
        asked.contains("'sometimes' is not a valid essential value"),
        "{asked}"
    );
}

#[test]
fn an_advanced_run_still_needs_a_record_s_required_value() {
    // An A record: a blank address is refused, as it is in a plain run.
    let mut answers = vec![first(RecordKind::A)];
    answers.extend(texts(&["", "", "192.0.2.1", "", "", ""]));
    answers.push(Answer::Confirm(false));
    let prompter = ScriptedPrompter::new(answers);

    let mut template = template();
    ask_advanced(&prompter, &mut template);

    assert_eq!(prompter.remaining(), 0);
    assert_eq!(template.records[0].points_to.as_deref(), Some("192.0.2.1"));
    let asked = prompter.transcript().join("\n");
    assert_eq!(asked.matches("A value is required.").count(), 1, "{asked}");
}

#[test]
fn a_bad_record_value_is_asked_again_instead_of_ending_the_session() {
    // An SRV record: service, protocol, Enter for the name, yes to the same
    // target for every customer, the target (a blank is refused, then a host
    // name), weight ("soon" is refused, then 5) and port.
    let mut answers = vec![first(RecordKind::Srv)];
    answers.extend(texts(&["_sip", "_tcp", ""]));
    answers.push(Answer::Confirm(true));
    answers.extend(texts(&["", "sip.acme.com", "soon", "5", "5060"]));
    answers.push(Answer::Confirm(false));
    let prompter = ScriptedPrompter::new(answers);

    let mut template = template();
    ask(&prompter, &mut template).expect("records");
    let record = &template.records[0];
    assert_eq!(record.record_type, "SRV");
    assert_eq!(record.name.as_deref(), Some("@"));
    assert_eq!(record.target.as_deref(), Some("sip.acme.com"));
    assert_eq!(record.weight, Some(5));
    assert_eq!(record.port, Some(5060));
    assert_eq!(prompter.remaining(), 0);
    let asked = prompter.transcript().join("\n");
    assert!(asked.contains("A value is required."), "{asked}");
    assert!(asked.contains("whole number"), "{asked}");
}

#[test]
fn an_address_that_is_not_one_is_asked_again_without_a_word_about_variables() {
    // An A record whose address is the same for every customer: an
    // incomplete address, a host name and a word are refused, then an
    // address is taken. A flag takes the word as a variable. Here the user
    // has just said the value doesn't differ, so it is a slip.
    let mut answers = vec![
        first(RecordKind::A),
        Answer::text(""),
        Answer::Confirm(true),
    ];
    answers.extend(texts(&["192.0.2", "sites.acme.com", "ip", "192.0.2.1"]));
    answers.push(Answer::Confirm(false));
    let prompter = ScriptedPrompter::new(answers);

    let mut template = template();
    ask(&prompter, &mut template).expect("records");

    assert_eq!(template.records[0].points_to.as_deref(), Some("192.0.2.1"));
    assert_eq!(prompter.remaining(), 0);
    let asked = prompter.transcript().join("\n");
    for refused in ["192.0.2", "sites.acme.com", "ip"] {
        let why = format!("'{refused}' isn't an IPv4 address. Enter one such as 192.0.2.1.");
        assert!(asked.contains(&why), "{asked}");
    }
    assert!(!asked.contains("variable"), "{asked}");
    assert!(!asked.contains('%'), "{asked}");

    // An AAAA record takes an address of its own family only.
    assert_eq!(
        check_fixed_address(RecordKind::Aaaa, "192.0.2.1"),
        Err("'192.0.2.1' isn't an IPv6 address. Enter one such as 2001:db8::1.".to_owned())
    );
    assert_eq!(check_fixed_address(RecordKind::Aaaa, "2001:db8::1"), Ok(()));
    // A value written with a variable is still taken from someone who knows
    // the syntax.
    assert_eq!(check_fixed_address(RecordKind::A, "%ip%"), Ok(()));
}

#[test]
fn a_variable_typed_for_a_number_is_asked_again() {
    // An MX record in an advanced run, which asks for the TTL: a
    // variable is refused for the priority and for the TTL, then a
    // number is taken for each, which replaces the TTL's default. The
    // group ID and essential are skipped.
    let mut answers = vec![first(RecordKind::Mx)];
    answers.extend(texts(&[
        "",
        "%mx%",
        "%priority%",
        "20",
        "%ttl%",
        "600",
        "",
        "",
    ]));
    answers.push(Answer::Confirm(false));
    let prompter = ScriptedPrompter::new(answers);

    let mut template = template();
    ask_advanced(&prompter, &mut template);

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
fn an_advanced_run_asks_only_for_a_record_s_main_value_with_an_example_of_a_variable() {
    for kind in offered() {
        for field in parsers::fields(kind) {
            let main_value = matches!(
                field.attr,
                Attr::Value | Attr::Data | Attr::Rules | Attr::Target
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
fn prompts_are_plain_text() {
    // A record with a fixed value, then one whose value differs, which adds
    // the line that names its variable.
    let mut answers = a_record("");
    answers.extend([Answer::Confirm(true), later(RecordKind::Cname)]);
    answers.extend(values(RecordKind::Cname, false, None));
    answers.push(Answer::Confirm(false));
    let prompter = ScriptedPrompter::new(answers);

    let mut template = template();
    let notice = ask(&prompter, &mut template).expect("records");
    let asked = prompter.transcript().join("\n");
    assert!(asked.is_ascii(), "{asked}");
    assert!(notice.is_ascii(), "{notice}");
    for entry in choices(true).into_iter().map(label) {
        assert!(entry.is_ascii(), "{entry}");
    }
}

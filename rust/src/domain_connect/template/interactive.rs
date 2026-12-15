//! Interactive prompts for a template's DNS records, used by `template init`
//! and `template create`. Asked through the engine's [`Prompter`] so they
//! share cancel, validation and testing behaviour with every other
//! interactive command.
//!
//! A plain run is worded for someone who knows their service and not DNS: the
//! record types are listed by what each one does, the host is asked for as a
//! name, and a value that differs for each customer is a yes or no instead of
//! a variable to type. An `--advanced` run asks in DNS terms.

use std::io::Write;
use std::sync::Arc;

use cli_engine::prompt::{Prompter, TextValidator};

use super::parsers::{self, Attr, Need};
use super::types::{Record, RecordKind, Template};
use crate::error::GddyError;

/// Said once, above the first record's questions.
const RECORDS_GUIDANCE: &str = "Add the DNS records your service needs. You can change them \
     later in the template file.";

/// Said under it in an `--advanced` run, which takes each value in one
/// question. A plain run asks whether the value differs and writes the
/// variable itself, so it has no need of this.
const VARIABLES_GUIDANCE: &str = "For a value that differs for each customer, enter a variable: \
     a name between percent signs, such as %ip%.";

/// Asked above the list of record types.
const WHAT_FOR: &str = "What is this record for?";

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

/// How a plain run asks for a record's host. Enter takes `@`, which the
/// question describes instead of showing.
const WHICH_NAME: &str = "Which name is this for? Press Enter for the domain itself, or enter a \
     subdomain such as www";

/// Said under the guidance in an `--advanced` run, which asks for the TTL
/// and the priority of every record that has one.
fn defaults_guidance() -> String {
    format!(
        "Each record's TTL defaults to {} seconds, and the priority of an MX or SRV record \
         defaults to {}. Press Enter at either question to keep the default, or enter another \
         value.",
        parsers::DEFAULT_TTL,
        parsers::DEFAULT_PRIORITY
    )
}

/// Said in a plain run when the command writes `variable` as a record's
/// value, so the name is no surprise in the file or on the provider's page.
fn variable_written(variable: &str) -> String {
    format!(
        "Written as {variable}. Your site supplies each customer's own value in its place when \
         they connect their domain."
    )
}

/// Whether an attribute with a preset value is asked for. An advanced run
/// asks for each. A plain run asks only for a priority, and only once the
/// template has another record of the type: priority puts the records of one
/// type in order, so it means nothing on the first.
fn asks_preset(attr: Attr, advanced: bool, repeated: bool) -> bool {
    advanced || (repeated && attr == Attr::Priority)
}

/// Checks an address typed in a plain run, after the user has said it is
/// the same for every customer. A flag takes a word as shorthand for a
/// variable, but here a word is more likely a host name typed by mistake, so
/// it is refused. The message leaves variables out: this user was not asked
/// to learn them. A value written with them is still taken.
fn check_fixed_address(kind: RecordKind, input: &str) -> Result<(), String> {
    if parsers::is_address(kind, input) || parsers::has_variables(input) {
        return Ok(());
    }
    let (family, example) = match kind {
        RecordKind::Aaaa => ("IPv6", "2001:db8::1"),
        _ => ("IPv4", "192.0.2.1"),
    };
    Err(format!(
        "'{input}' isn't an {family} address. Enter one such as {example}."
    ))
}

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
/// to add another. A record's TTL and priority are set without a question,
/// except the priority of a record whose type the template already has. With
/// `advanced` set, both are asked for, and so is each record's optional
/// attributes.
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
    advanced: bool,
) -> cli_engine::Result<()> {
    // A failure to write a line is ignored here and below: the questions
    // still make sense without it.
    drop(writeln!(notice, "\n{RECORDS_GUIDANCE}"));
    if advanced {
        drop(writeln!(notice, "{VARIABLES_GUIDANCE}"));
        drop(writeln!(notice, "{}", defaults_guidance()));
    }
    loop {
        let has_records = !template.records.is_empty();
        if has_records {
            drop(writeln!(notice, "{ESC_TIP}"));
        }
        match prompt_one(prompter, notice, &template.records, advanced) {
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
/// chose to add no more, which is offered only once `records`, the ones
/// already added, has an entry.
fn prompt_one(
    prompter: &dyn Prompter,
    notice: &mut dyn Write,
    records: &[Record],
    advanced: bool,
) -> cli_engine::Result<Option<Record>> {
    let Some(kind) = prompt_kind(prompter, !records.is_empty())? else {
        return Ok(None);
    };
    prompt_record(prompter, notice, kind, records, advanced).map(Some)
}

/// One record type the prompts offer, and what a record of it is for.
type Offer = (RecordKind, &'static str);

/// The record types the prompts offer, in the order listed: the ones most
/// services need come first, where they show without scrolling. Each is
/// listed by what it does, since that is what its user knows. The two
/// redirects and APEXCNAME are not listed; a flag or an edit to the file adds
/// one of those.
const OFFERED: [Offer; 9] = [
    (RecordKind::A, "Point a name at a server's IPv4 address"),
    (RecordKind::Cname, "Point a name at another host name"),
    (RecordKind::Mx, "Receive email"),
    (
        RecordKind::Txt,
        "Prove who owns the domain, or hold other text",
    ),
    (RecordKind::Spfm, "Send email from the domain"),
    (RecordKind::Aaaa, "Point a name at a server's IPv6 address"),
    (RecordKind::Srv, "Tell apps where a service runs"),
    (RecordKind::Ns, "Hand a subdomain to other name servers"),
    (
        RecordKind::Caa,
        "Choose who can issue certificates for the domain",
    ),
];

/// The entries of the record type list, in the order shown. `None` is the
/// entry that ends the questions. It comes first, where the cursor starts
/// and where it shows without scrolling, so Enter takes back a yes given by
/// mistake.
fn choices(can_finish: bool) -> Vec<Option<Offer>> {
    can_finish
        .then_some(None)
        .into_iter()
        .chain(OFFERED.into_iter().map(Some))
        .collect()
}

/// How an entry of the record type list reads. The type comes last, so
/// someone who knows it can still type it to find the entry.
fn label(choice: Option<Offer>) -> String {
    match choice {
        Some((kind, purpose)) => format!("{purpose} ({})", kind.name()),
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
    let index = prompter.select(WHAT_FOR, &options)?;
    let choice = choices.get(index).ok_or_else(|| {
        cli_engine::CliCoreError::message(format!("record type {index} is not in the list"))
    })?;
    Ok(choice.map(|(kind, _)| kind))
}

/// How a plain run asks for an attribute, where it uses other words than the
/// field's label, which is what an `--advanced` run shows.
enum Plain {
    /// The name the record is for.
    Name,
    /// The record's main value. `label` asks for it with an example and no
    /// mention of a variable. `differs` is set where the whole value can
    /// differ for each customer.
    Value {
        label: &'static str,
        differs: Option<Differs>,
    },
}

/// The yes or no asked before a record's main value, and the name of the
/// variable written in its place when the answer is no.
struct Differs {
    same: &'static str,
    variable: &'static str,
}

const fn varying(label: &'static str, same: &'static str, variable: &'static str) -> Option<Plain> {
    Some(Plain::Value {
        label,
        differs: Some(Differs { same, variable }),
    })
}

/// A value that is the provider's own, such as the rules of an SPFM record.
/// One that is a variable from end to end would let each customer's value
/// say anything, so the yes or no is not asked.
const fn fixed(label: &'static str) -> Option<Plain> {
    Some(Plain::Value {
        label,
        differs: None,
    })
}

fn plain(kind: RecordKind, attr: Attr) -> Option<Plain> {
    match (kind, attr) {
        (_, Attr::Host | Attr::Name) => Some(Plain::Name),
        (RecordKind::A, Attr::Value) => varying(
            "IP address, such as 192.0.2.1",
            "Is the IP address the same for every customer?",
            "ip",
        ),
        (RecordKind::Aaaa, Attr::Value) => varying(
            "IPv6 address, such as 2001:db8::1",
            "Is the IPv6 address the same for every customer?",
            "ip6",
        ),
        (RecordKind::Cname, Attr::Value) => varying(
            "Host name it points to, such as sites.example.com",
            "Does it point to the same host name for every customer?",
            "target",
        ),
        (RecordKind::Mx, Attr::Value) => varying(
            "Mail server host name, such as mail.example.com",
            "Is the mail server the same for every customer?",
            "mx",
        ),
        (RecordKind::Ns, Attr::Value) => varying(
            "Name server host name, such as ns1.example.com",
            "Is the name server the same for every customer?",
            "ns",
        ),
        (RecordKind::Txt, Attr::Data) => varying(
            "Text, such as v=DMARC1; p=none",
            "Is the text the same for every customer?",
            "text",
        ),
        (RecordKind::Srv, Attr::Target) => varying(
            "Target host name, such as sip.example.com",
            "Is the target host name the same for every customer?",
            "server",
        ),
        (RecordKind::Caa, Attr::Data) => fixed("Value, such as 0 issue \"letsencrypt.org\""),
        (RecordKind::Spfm, Attr::Rules) => fixed("SPF rules, such as include:_spf.example.com"),
        _ => None,
    }
}

/// Every text of a record that can hold a variable.
fn record_texts(record: &Record) -> impl Iterator<Item = &str> {
    [
        &record.host,
        &record.name,
        &record.points_to,
        &record.target,
        &record.data,
        &record.spf_rules,
        &record.service,
        &record.protocol,
        &record.txt_conflict_matching_prefix,
    ]
    .into_iter()
    .filter_map(|text| text.as_deref())
}

/// A variable no record in `records` uses: `%name%`, or `name` followed by
/// the first number from 2 that is free. Two records whose values differ for
/// each customer need not hold the same value, so each gets its own.
fn free_variable(name: &str, records: &[Record]) -> String {
    let taken = |variable: &String| {
        records
            .iter()
            .flat_map(record_texts)
            .any(|text| text.contains(variable.as_str()))
    };
    std::iter::once(format!("%{name}%"))
        .chain((2..).map(|number| format!("%{name}{number}%")))
        .find(|variable| !taken(variable))
        .unwrap_or_else(|| format!("%{name}%"))
}

/// Asks for the values of one record of `kind`. `records` holds the ones
/// already added.
fn prompt_record(
    prompter: &dyn Prompter,
    notice: &mut dyn Write,
    kind: RecordKind,
    records: &[Record],
    advanced: bool,
) -> cli_engine::Result<Record> {
    let repeated = records
        .iter()
        .any(|record| record.record_type == kind.name());
    let mut record = Record::new(kind);
    for field in parsers::fields(kind) {
        let attr = field.attr;
        // What a blank answer becomes.
        let default = match &field.need {
            // Asked for only in an advanced run. Otherwise a flag sets an
            // optional attribute, or the file is edited afterward.
            Need::Optional if !advanced => continue,
            Need::Preset(value) if !asks_preset(attr, advanced, repeated) => {
                parsers::set(&mut record, kind, attr, (*value).to_owned())
                    .map_err(GddyError::into_cli_error)?;
                continue;
            }
            Need::Optional | Need::Required => None,
            Need::Default(default) | Need::Preset(default) => Some(*default),
        };
        let optional = matches!(field.need, Need::Optional);
        // The prompter shows the default it is given; repeating it in the
        // label printed it twice.
        let (label, shown) = match plain(kind, attr).filter(|_| !advanced) {
            Some(Plain::Name) => (WHICH_NAME.to_owned(), None),
            Some(Plain::Value { label, differs }) => {
                if let Some(differs) = differs
                    && !prompter.confirm(differs.same, true)?
                {
                    let variable = free_variable(differs.variable, records);
                    drop(writeln!(notice, "{}", variable_written(&variable)));
                    parsers::set(&mut record, kind, attr, variable)
                        .map_err(GddyError::into_cli_error)?;
                    continue;
                }
                (label.to_owned(), default)
            }
            None if optional => (format!("{} (optional)", field.label), default),
            None => (field.label.to_owned(), default),
        };
        // A blank answer leaves an optional attribute out, or takes a default
        // the question describes instead of showing.
        let blank = optional || (default.is_some() && shown.is_none());
        let fixed_address =
            !advanced && attr == Attr::Value && matches!(kind, RecordKind::A | RecordKind::Aaaa);
        let check: TextValidator = Arc::new(move |input: &str| {
            if input.is_empty() && blank {
                return Ok(());
            }
            nonempty(input)?;
            if fixed_address {
                return check_fixed_address(kind, input);
            }
            // Try the value on a scratch record so a bad one is explained
            // and asked again instead of ending the session.
            parsers::set(&mut Record::new(kind), kind, attr, input.to_owned())
                .map_err(|problem| problem.to_string())
        });
        let answer = prompter.text(&label, shown, Some(check))?;
        let value = match (answer.is_empty(), default) {
            (false, _) => answer,
            (true, Some(default)) => default.to_owned(),
            (true, None) => continue,
        };
        parsers::set(&mut record, kind, attr, value).map_err(GddyError::into_cli_error)?;
    }
    Ok(record)
}

#[cfg(test)]
#[path = "interactive_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "interactive_cancel_tests.rs"]
mod cancel_tests;

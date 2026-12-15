//! Turns record attributes into template records. Attributes arrive either as
//! an `--add-<type>` flag value (`host=www,value=ip`) or one at a time as
//! prompt answers; both share the per-type field lists and value checks here.

use std::collections::HashMap;

use clap::ValueEnum;

use super::types::{Essential, Record, RecordKind};
use crate::error::GddyError;

const SYSTEM: &str = "domain-connect";

/// An attribute a record can be given, written `key=value` in a flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Attr {
    Host,
    Value,
    Data,
    Rules,
    Target,
    Service,
    Protocol,
    Name,
    Priority,
    Weight,
    Port,
    Ttl,
    Mode,
    Prefix,
    Group,
    Essential,
}

impl Attr {
    pub(super) const fn key(self) -> &'static str {
        match self {
            Self::Host => "host",
            Self::Value => "value",
            Self::Data => "data",
            Self::Rules => "rules",
            Self::Target => "target",
            Self::Service => "service",
            Self::Protocol => "protocol",
            Self::Name => "name",
            Self::Priority => "priority",
            Self::Weight => "weight",
            Self::Port => "port",
            Self::Ttl => "ttl",
            Self::Mode => "mode",
            Self::Prefix => "prefix",
            Self::Group => "group",
            Self::Essential => "essential",
        }
    }
}

/// Whether a field can be left out, and what it then becomes.
pub(super) enum Need {
    Required,
    /// Set by a flag. The prompts ask for it only in an `--advanced` run.
    Optional,
    Default(&'static str),
    /// Takes this value when left out, as `Default` does, but the prompts
    /// write it without asking. An `--advanced` run asks for it, and so does
    /// a plain run for the priority of a record whose type the template
    /// already has.
    Preset(&'static str),
}

/// One attribute of a record type, in the order it is asked for.
pub(super) struct Field {
    pub(super) attr: Attr,
    pub(super) label: &'static str,
    pub(super) need: Need,
}

const fn required(attr: Attr, label: &'static str) -> Field {
    Field {
        attr,
        label,
        need: Need::Required,
    }
}

const fn optional(attr: Attr, label: &'static str) -> Field {
    Field {
        attr,
        label,
        need: Need::Optional,
    }
}

const fn defaulted(attr: Attr, label: &'static str, default: &'static str) -> Field {
    Field {
        attr,
        label,
        need: Need::Default(default),
    }
}

const fn preset(attr: Attr, label: &'static str, value: &'static str) -> Field {
    Field {
        attr,
        label,
        need: Need::Preset(value),
    }
}

/// The TTL, in seconds, of a record that is not given one.
pub(super) const DEFAULT_TTL: &str = "3600";

/// The priority of an MX or SRV record that is not given one.
pub(super) const DEFAULT_PRIORITY: &str = "10";

const HOST: Field = defaulted(Attr::Host, "Host (@ is the root of the domain)", "@");
const TTL: Field = preset(Attr::Ttl, "TTL in seconds", DEFAULT_TTL);
const PRIORITY: Field = preset(
    Attr::Priority,
    "Priority (the lowest number is tried first)",
    DEFAULT_PRIORITY,
);
const GROUP: Field = optional(Attr::Group, "Group ID, to group related records");
const ESSENTIAL: Field = optional(Attr::Essential, "Essential (Always or OnApply)");

// A label is the question an `--advanced` run asks in a terminal. A plain run
// has its own words for the host and for a record's main value.
//
// A record's main value is where a variable belongs, so its label gives an
// example of one. No other label does: a variable in a host is discouraged,
// and a number does not take one.
const A_FIELDS: &[Field] = &[
    HOST,
    required(Attr::Value, "IPv4 address, or a variable such as %ip%"),
    TTL,
    GROUP,
    ESSENTIAL,
];
const AAAA_FIELDS: &[Field] = &[
    HOST,
    required(Attr::Value, "IPv6 address, or a variable such as %ip6%"),
    TTL,
    GROUP,
    ESSENTIAL,
];
const ALIAS_FIELDS: &[Field] = &[
    HOST,
    required(
        Attr::Value,
        "Host name it points to, or a variable such as %target%",
    ),
    TTL,
    GROUP,
    ESSENTIAL,
];
const NS_FIELDS: &[Field] = &[
    HOST,
    required(
        Attr::Value,
        "Name server host name, or a variable such as %ns1%",
    ),
    TTL,
    GROUP,
    ESSENTIAL,
];
const MX_FIELDS: &[Field] = &[
    HOST,
    required(
        Attr::Value,
        "Mail server host name, or a variable such as %mx%",
    ),
    PRIORITY,
    TTL,
    GROUP,
    ESSENTIAL,
];
const TXT_FIELDS: &[Field] = &[
    HOST,
    required(
        Attr::Data,
        "Text, with a variable such as %verification% for any part that differs per customer",
    ),
    TTL,
    optional(Attr::Mode, "Conflict matching mode (None, All or Prefix)"),
    optional(Attr::Prefix, "Conflict matching prefix"),
    GROUP,
    ESSENTIAL,
];
const CAA_FIELDS: &[Field] = &[
    HOST,
    required(
        Attr::Data,
        "Value, such as 0 issue \"letsencrypt.org\" or 0 issue \"%issuer%\"",
    ),
    TTL,
    GROUP,
    ESSENTIAL,
];
const SPFM_FIELDS: &[Field] = &[
    HOST,
    required(
        Attr::Rules,
        "SPF rules, such as include:_spf.example.com or %spfRules%",
    ),
    TTL,
    GROUP,
    ESSENTIAL,
];
const SRV_FIELDS: &[Field] = &[
    required(Attr::Service, "Service, such as _sip"),
    required(Attr::Protocol, "Protocol, such as _tcp"),
    defaulted(Attr::Name, "Name (@ is the root of the domain)", "@"),
    required(
        Attr::Target,
        "Target host name, or a variable such as %server%",
    ),
    PRIORITY,
    defaulted(Attr::Weight, "Weight", "1"),
    defaulted(Attr::Port, "Port", "80"),
    TTL,
    GROUP,
    ESSENTIAL,
];
const REDIRECT_FIELDS: &[Field] = &[
    HOST,
    required(Attr::Target, "URL to redirect to"),
    GROUP,
    ESSENTIAL,
];

pub(super) const fn fields(kind: RecordKind) -> &'static [Field] {
    match kind {
        RecordKind::A => A_FIELDS,
        RecordKind::Aaaa => AAAA_FIELDS,
        RecordKind::Cname | RecordKind::Apexcname => ALIAS_FIELDS,
        RecordKind::Ns => NS_FIELDS,
        RecordKind::Mx => MX_FIELDS,
        RecordKind::Txt => TXT_FIELDS,
        RecordKind::Caa => CAA_FIELDS,
        RecordKind::Spfm => SPFM_FIELDS,
        RecordKind::Srv => SRV_FIELDS,
        RecordKind::Redir301 | RecordKind::Redir302 => REDIRECT_FIELDS,
    }
}

/// Stores one attribute on `record`, checking numbers and fixed choices.
pub(super) fn set(
    record: &mut Record,
    kind: RecordKind,
    attr: Attr,
    value: String,
) -> Result<(), GddyError> {
    match attr {
        Attr::Host => record.host = Some(value),
        Attr::Name => record.name = Some(value),
        Attr::Value => {
            record.points_to = Some(match kind {
                RecordKind::A | RecordKind::Aaaa => address(kind, value)?,
                _ => value,
            });
        }
        Attr::Target => record.target = Some(value),
        Attr::Data => record.data = Some(value),
        Attr::Rules => record.spf_rules = Some(value),
        Attr::Service => record.service = Some(value),
        Attr::Protocol => record.protocol = Some(value),
        Attr::Prefix => record.txt_conflict_matching_prefix = Some(value),
        Attr::Group => record.group_id = Some(value),
        Attr::Ttl => record.ttl = Some(number(attr, &value)?),
        Attr::Priority => record.priority = Some(number(attr, &value)?),
        Attr::Weight => record.weight = Some(number(attr, &value)?),
        Attr::Port => record.port = Some(number(attr, &value)?),
        Attr::Essential => record.essential = Some(choice(attr, &value)?),
        Attr::Mode => record.txt_conflict_matching_mode = Some(choice(attr, &value)?),
    }
    Ok(())
}

/// Whether `value` is written with `%variables%`: it has at least one, each
/// has a name, and no percent sign is left without its pair.
pub(super) fn has_variables(value: &str) -> bool {
    // The names are the pieces at odd positions, and an odd number of pieces
    // means every sign is paired.
    let pieces: Vec<&str> = value.split('%').collect();
    pieces.len() >= 3
        && pieces.len() % 2 == 1
        && pieces
            .iter()
            .skip(1)
            .step_by(2)
            .all(|name| !name.is_empty() && !name.contains(char::is_whitespace))
}

/// Whether `value` can stand for a variable without its percent signs: a
/// word that starts with a letter, so no part of an address is taken for one.
fn is_plain_name(value: &str) -> bool {
    let mut characters = value.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && characters.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Whether `value` is an address of the family an A or AAAA record takes.
pub(super) fn is_address(kind: RecordKind, value: &str) -> bool {
    match kind {
        RecordKind::Aaaa => value.parse::<std::net::Ipv6Addr>().is_ok(),
        _ => value.parse::<std::net::Ipv4Addr>().is_ok(),
    }
}

/// The value of an A or AAAA record: an address of the record's own kind, or
/// a value written with `%variables%`, kept as given. A plain name is
/// shorthand for a variable, so `ip` becomes `%ip%`. Anything else, such as
/// an incomplete address or a host name, is refused instead of being written
/// as a variable nobody meant.
fn address(kind: RecordKind, value: String) -> Result<String, GddyError> {
    if is_address(kind, &value) || has_variables(&value) {
        return Ok(value);
    }
    if is_plain_name(&value) {
        return Ok(format!("%{value}%"));
    }
    let (family, example, variable) = match kind {
        RecordKind::Aaaa => ("IPv6", "2001:db8::1", "%ip6%"),
        _ => ("IPv4", "192.0.2.1", "%ip%"),
    };
    Err(GddyError::validation(format!(
        "'{value}' isn't an {family} address or a variable. Enter an address such as \
         {example}, or a variable such as {variable}."
    ))
    .with_fix(format!(
        "Set value to an {family} address, for example {example}, or to a variable name \
         between percent signs, for example {variable}."
    ))
    .with_system(SYSTEM))
}

/// A whole number. A variable is not accepted for a TTL, priority, weight or
/// port: each is fixed when the template is written.
fn number(attr: Attr, value: &str) -> Result<i32, GddyError> {
    value.parse().map_err(|_| {
        let key = attr.key();
        let no_variable = if value.contains('%') {
            " A variable isn't accepted here."
        } else {
            ""
        };
        GddyError::validation(format!(
            "{key} must be a whole number, got '{value}'.{no_variable}"
        ))
        .with_fix(format!("Give {key} as digits only."))
        .with_system(SYSTEM)
    })
}

fn choice<T: ValueEnum>(attr: Attr, value: &str) -> Result<T, GddyError> {
    T::from_str(value, true).map_err(|_| {
        let allowed: Vec<String> = T::value_variants()
            .iter()
            .filter_map(T::to_possible_value)
            .map(|possible| possible.get_name().to_owned())
            .collect();
        GddyError::validation(format!("'{value}' is not a valid {} value", attr.key()))
            .with_fix(format!(
                "Set {} to one of: {}.",
                attr.key(),
                allowed.join(", ")
            ))
            .with_system(SYSTEM)
    })
}

/// Parses every value of one `--add-<type>` flag. `group` and `essential`
/// apply to records that do not set their own.
pub(super) fn parse_records(
    kind: RecordKind,
    inputs: &[String],
    group: Option<&str>,
    essential: Option<Essential>,
) -> cli_engine::Result<Vec<Record>> {
    inputs
        .iter()
        .map(|input| {
            let mut record = parse_record(kind, input)?;
            if record.group_id.is_none() {
                record.group_id = group.map(str::to_owned);
            }
            record.essential = record.essential.or(essential);
            Ok(record)
        })
        .collect()
}

pub(super) fn parse_record(kind: RecordKind, input: &str) -> cli_engine::Result<Record> {
    let mut given = split(kind, input)?;
    let mut record = Record::new(kind);
    for field in fields(kind) {
        // An empty value counts as left out, except where it replaces a default.
        let given = given.remove(&field.attr).filter(|value| {
            !value.is_empty() || matches!(field.need, Need::Default(_) | Need::Preset(_))
        });
        let value = match (given, &field.need) {
            (Some(value), _) => value,
            (None, Need::Default(default) | Need::Preset(default)) => (*default).to_owned(),
            (None, Need::Optional) => continue,
            (None, Need::Required) => {
                return Err(invalid(
                    kind,
                    format!("{} record requires '{}'", kind.name(), field.attr.key()),
                ));
            }
        };
        set(&mut record, kind, field.attr, value).map_err(GddyError::into_cli_error)?;
    }
    Ok(record)
}

fn split(kind: RecordKind, input: &str) -> cli_engine::Result<HashMap<Attr, String>> {
    let mut given: HashMap<Attr, String> = HashMap::new();
    let mut last: Option<Attr> = None;
    for part in input.split(',') {
        let named = part.split_once('=').and_then(|(key, value)| {
            fields(kind)
                .iter()
                .find(|field| field.attr.key() == key.trim())
                .map(|field| (field.attr, value))
        });
        match (named, last) {
            (Some((attr, value)), _) => {
                if given.insert(attr, value.to_owned()).is_some() {
                    return Err(invalid(
                        kind,
                        format!("'{}' is given more than once", attr.key()),
                    ));
                }
                last = Some(attr);
            }
            // `data` is free text, so a part that names no attribute is the
            // rest of a value that contains a comma.
            (None, Some(Attr::Data)) => {
                let text = given.entry(Attr::Data).or_default();
                text.push(',');
                text.push_str(part);
            }
            (None, _) => {
                return Err(invalid(
                    kind,
                    format!(
                        "'{}' is not an attribute of {} records",
                        part.trim(),
                        kind.name()
                    ),
                ));
            }
        }
    }
    for value in given.values_mut() {
        *value = value.trim().to_owned();
    }
    Ok(given)
}

fn invalid(kind: RecordKind, message: String) -> cli_engine::CliCoreError {
    let accepted: Vec<&str> = fields(kind).iter().map(|field| field.attr.key()).collect();
    GddyError::validation(message)
        .with_fix(format!(
            "Write --add-{} as key=value pairs separated by commas, using: {}.",
            kind.name().to_ascii_lowercase(),
            accepted.join(", ")
        ))
        .with_system(SYSTEM)
        .into_cli_error()
}

#[cfg(test)]
#[path = "parsers_tests.rs"]
mod tests;

use super::*;
use crate::domain_connect::template::types::TxtConflictMode;

fn one(kind: RecordKind, input: &str) -> Record {
    parse_record(kind, input).expect("record parses")
}

fn fix_of(err: &cli_engine::CliCoreError) -> String {
    cli_engine::build_error_envelope(err, SYSTEM)
        .fix
        .unwrap_or_default()
}

#[test]
fn txt_data_keeps_its_commas() {
    let record = one(
        RecordKind::Txt,
        "host=_dmarc,data=v=DMARC1; p=none; rua=mailto:a@x.com,mailto:b@x.com,ttl=600",
    );

    assert_eq!(record.host.as_deref(), Some("_dmarc"));
    assert_eq!(
        record.data.as_deref(),
        Some("v=DMARC1; p=none; rua=mailto:a@x.com,mailto:b@x.com")
    );
    assert_eq!(record.ttl, Some(600));
}

#[test]
fn a_literal_address_is_not_turned_into_a_variable() {
    assert_eq!(
        one(RecordKind::A, "value=192.0.2.1").points_to.as_deref(),
        Some("192.0.2.1")
    );
    assert_eq!(
        one(RecordKind::Aaaa, "value=2001:db8::1")
            .points_to
            .as_deref(),
        Some("2001:db8::1")
    );
}

#[test]
fn a_bare_word_in_an_address_is_a_variable_name() {
    assert_eq!(
        one(RecordKind::A, "value=ip").points_to.as_deref(),
        Some("%ip%")
    );
    assert_eq!(
        one(RecordKind::A, "value=%IP4%").points_to.as_deref(),
        Some("%IP4%")
    );
    assert_eq!(
        one(RecordKind::Cname, "host=www,value=ip")
            .points_to
            .as_deref(),
        Some("ip")
    );
}

#[test]
fn apexcname_honors_host_and_ttl() {
    let given = one(
        RecordKind::Apexcname,
        "host=www,value=target.example.com,ttl=600",
    );
    assert_eq!(given.record_type, "APEXCNAME");
    assert_eq!(given.host.as_deref(), Some("www"));
    assert_eq!(given.points_to.as_deref(), Some("target.example.com"));
    assert_eq!(given.ttl, Some(600));

    let defaults = one(RecordKind::Apexcname, "value=target.example.com");
    assert_eq!(defaults.host.as_deref(), Some("@"));
    assert_eq!(defaults.ttl, Some(3600));
}

#[test]
fn defaults_fill_in_what_is_left_out() {
    let record = one(RecordKind::Mx, "value=mail.test.com");

    assert_eq!(record.record_type, "MX");
    assert_eq!(record.host.as_deref(), Some("@"));
    assert_eq!(record.points_to.as_deref(), Some("mail.test.com"));
    assert_eq!(record.priority, Some(10));
    assert_eq!(record.ttl, Some(3600));
    assert_eq!(record.group_id, None);
    assert_eq!(record.essential, None);
}

#[test]
fn srv_reads_every_field() {
    let record = one(
        RecordKind::Srv,
        "service=_sip,protocol=_tcp,target=sip.test.com,priority=20,weight=5,port=5060,ttl=7200",
    );

    assert_eq!(record.service.as_deref(), Some("_sip"));
    assert_eq!(record.protocol.as_deref(), Some("_tcp"));
    assert_eq!(record.name.as_deref(), Some("@"));
    assert_eq!(record.target.as_deref(), Some("sip.test.com"));
    assert_eq!(record.priority, Some(20));
    assert_eq!(record.weight, Some(5));
    assert_eq!(record.port, Some(5060));
    assert_eq!(record.ttl, Some(7200));
    assert_eq!(record.host, None);
}

#[test]
fn redirects_have_a_target_and_no_ttl() {
    let record = one(RecordKind::Redir301, "target=https://new.example.com");
    assert_eq!(record.host.as_deref(), Some("@"));
    assert_eq!(record.target.as_deref(), Some("https://new.example.com"));
    assert_eq!(record.ttl, None);

    let err = parse_record(RecordKind::Redir301, "target=https://new.example.com,ttl=5")
        .expect_err("redirects take no ttl");
    assert!(err.to_string().contains("'ttl=5'"), "{err}");
}

#[test]
fn a_required_attribute_must_be_given() {
    let missing = parse_record(RecordKind::Srv, "service=_sip").expect_err("no protocol");
    assert!(
        missing.to_string().contains("requires 'protocol'"),
        "{missing}"
    );

    let empty = parse_record(RecordKind::Mx, "value=").expect_err("empty value");
    assert!(empty.to_string().contains("requires 'value'"), "{empty}");
}

#[test]
fn an_unknown_attribute_is_rejected_and_the_fix_lists_what_is_accepted() {
    let err = parse_record(RecordKind::A, "host=www,tll=600").expect_err("typo");

    assert!(err.to_string().contains("'tll=600'"), "{err}");
    let fix = fix_of(&err);
    assert!(fix.contains("--add-a"), "{fix}");
    assert!(fix.contains("host, value, ttl, group, essential"), "{fix}");
}

#[test]
fn a_part_without_a_key_is_rejected_outside_free_text() {
    let err = parse_record(RecordKind::A, "host=www,oops,value=ip").expect_err("no key");
    assert!(err.to_string().contains("'oops'"), "{err}");
}

#[test]
fn a_repeated_attribute_is_rejected() {
    let err = parse_record(RecordKind::A, "host=a,host=b,value=ip").expect_err("repeated");
    assert!(err.to_string().contains("more than once"), "{err}");
}

#[test]
fn spaces_around_keys_and_values_are_ignored() {
    let record = one(RecordKind::A, "host = www , value = 192.0.2.1");
    assert_eq!(record.host.as_deref(), Some("www"));
    assert_eq!(record.points_to.as_deref(), Some("192.0.2.1"));
}

#[test]
fn an_empty_host_is_kept_as_the_root() {
    let record = one(RecordKind::A, "host=,value=ip");
    assert_eq!(record.host.as_deref(), Some(""));
}

#[test]
fn essential_accepts_only_its_documented_values() {
    let record = one(RecordKind::Mx, "value=mail.test.com,essential=OnApply");
    assert_eq!(record.essential, Some(Essential::OnApply));

    let err =
        parse_record(RecordKind::Mx, "value=mail.test.com,essential=No").expect_err("not a value");
    assert!(err.to_string().contains("'No'"), "{err}");
    assert!(fix_of(&err).contains("Always, OnApply"), "{}", fix_of(&err));
}

#[test]
fn txt_conflict_mode_accepts_only_its_documented_values() {
    let record = one(
        RecordKind::Txt,
        "data=v=spf1 ~all,mode=Prefix,prefix=v=spf1",
    );
    assert_eq!(record.data.as_deref(), Some("v=spf1 ~all"));
    assert_eq!(
        record.txt_conflict_matching_mode,
        Some(TxtConflictMode::Prefix)
    );
    assert_eq!(
        record.txt_conflict_matching_prefix.as_deref(),
        Some("v=spf1")
    );

    let err = parse_record(RecordKind::Txt, "data=x,mode=Append").expect_err("not a mode");
    assert!(
        fix_of(&err).contains("None, All, Prefix"),
        "{}",
        fix_of(&err)
    );
}

#[test]
fn numbers_must_be_whole_numbers() {
    let err = parse_record(RecordKind::A, "value=ip,ttl=soon").expect_err("not a number");
    assert!(
        err.to_string().contains("ttl must be a whole number"),
        "{err}"
    );
    assert_eq!(fix_of(&err), "Give ttl as digits only.");
    // Only an answer written as a variable is told that one is not accepted.
    assert!(!err.to_string().contains("variable"), "{err}");

    for malformed in ["ttl=%", "ttl=%%", "ttl=%a%b%", "ttl=600s"] {
        parse_record(RecordKind::A, &format!("value=ip,{malformed}"))
            .expect_err("not a whole number");
    }
}

#[test]
fn a_number_cannot_be_a_variable() {
    for (key, given) in [
        ("ttl", "ttl=%ttl%"),
        ("priority", "priority=%priority%"),
        ("weight", "weight=%weight%"),
        ("port", "port=%port%"),
    ] {
        let input = format!("service=_sip,protocol=_tcp,target=sip.test.com,{given}");
        let err = parse_record(RecordKind::Srv, &input).expect_err(given);
        let message = err.to_string();
        assert!(
            message.contains(&format!("{key} must be a whole number, got '%{key}%'.")),
            "{message}"
        );
        assert!(
            message.contains("A variable isn't accepted here."),
            "{message}"
        );
        assert_eq!(fix_of(&err), format!("Give {key} as digits only."));
    }
}

#[test]
fn numbers_are_written_to_the_file_as_numbers() {
    let record = one(
        RecordKind::Srv,
        "service=_sip,protocol=_tcp,target=%server%,port=5060",
    );

    let written = serde_json::to_value(&record).expect("serialize");
    assert_eq!(written["port"], 5060);
    assert_eq!(written["priority"], 10);
    assert_eq!(written["weight"], 1);
    assert_eq!(written["ttl"], 3600);
    assert_eq!(written["target"], "%server%");
}

#[test]
fn an_address_record_takes_an_address_of_its_own_kind_or_a_variable() {
    // Kept as given: an address, or a value written with variables, which
    // can be the whole value or a part of it.
    for (kind, kept) in [
        (RecordKind::A, "192.0.2.1"),
        (RecordKind::A, "%ip%"),
        (RecordKind::A, "192.0.2.%last%"),
        (RecordKind::A, "%a%.%b%.%c%.%d%"),
        (RecordKind::Aaaa, "2001:db8::1"),
        (RecordKind::Aaaa, "%ip6%"),
    ] {
        let record = one(kind, &format!("value={kept}"));
        assert_eq!(record.points_to.as_deref(), Some(kept), "{}", kind.name());
    }

    // A plain name is shorthand for a variable.
    for (plain, variable) in [
        ("ip", "%ip%"),
        ("server_ip", "%server_ip%"),
        ("ip-4", "%ip-4%"),
    ] {
        let record = one(RecordKind::A, &format!("value={plain}"));
        assert_eq!(record.points_to.as_deref(), Some(variable));
    }
}

#[test]
fn a_value_that_is_neither_an_address_nor_a_variable_is_refused() {
    for bad in [
        // An incomplete address was once written as the variable %192.0.2%.
        "192.0.2",
        "192.0.2.256",
        "sites.acme.com",
        // The other kind of address.
        "2001:db8::1",
        // A percent sign without its pair, or a variable without a name.
        "%ip",
        "ip%",
        "%%",
        "%a%b%",
        "% %",
    ] {
        let err = parse_record(RecordKind::A, &format!("value={bad}")).expect_err(bad);
        let message = err.to_string();
        assert!(
            message.contains(&format!("'{bad}' isn't an IPv4 address or a variable.")),
            "{message}"
        );
        assert!(message.contains("192.0.2.1"), "{message}");
        assert!(message.contains("%ip%"), "{message}");
        assert!(fix_of(&err).contains("percent signs"), "{}", fix_of(&err));
    }

    for bad in ["192.0.2.1", "2001:db8", "ip6.acme.com"] {
        let err = parse_record(RecordKind::Aaaa, &format!("value={bad}")).expect_err(bad);
        let message = err.to_string();
        assert!(
            message.contains(&format!("'{bad}' isn't an IPv6 address or a variable.")),
            "{message}"
        );
        assert!(message.contains("2001:db8::1"), "{message}");
        assert!(message.contains("%ip6%"), "{message}");
    }
}

#[test]
fn other_record_types_keep_a_value_as_typed() {
    // Only A and AAAA values are checked: a host name, text or rule can be
    // anything, with or without a variable.
    assert_eq!(
        one(RecordKind::Cname, "host=www,value=%target%")
            .points_to
            .as_deref(),
        Some("%target%")
    );
    assert_eq!(
        one(RecordKind::Mx, "value=feedback-smtp.%region%.acme.com")
            .points_to
            .as_deref(),
        Some("feedback-smtp.%region%.acme.com")
    );
    assert_eq!(
        one(RecordKind::Txt, "data=v=spf1 include:%spf% ~all 50%")
            .data
            .as_deref(),
        Some("v=spf1 include:%spf% ~all 50%")
    );
}

#[test]
fn flag_wide_group_and_essential_apply_unless_a_record_sets_its_own() {
    let inputs = [
        "value=ip".to_owned(),
        "value=ip,group=own,essential=OnApply".to_owned(),
    ];

    let records = parse_records(
        RecordKind::A,
        &inputs,
        Some("shared"),
        Some(Essential::Always),
    )
    .expect("records parse");

    assert_eq!(records.len(), 2);
    assert_eq!(records[0].group_id.as_deref(), Some("shared"));
    assert_eq!(records[0].essential, Some(Essential::Always));
    assert_eq!(records[1].group_id.as_deref(), Some("own"));
    assert_eq!(records[1].essential, Some(Essential::OnApply));
}

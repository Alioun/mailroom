use super::super::{Placement, compose};
use super::*;

const HOST: &str = "Open-Xchange";
/// A rule by subject, one that marks mail as read, and one that files another list.
const OWN: &str = "require [\"fileinto\",\"imap4flags\"];\r\n## Flag: |UniqueId:0|Rulename: Rechnungen\r\nif header :contains \"subject\" \"rechnung\"\r\n{\r\n    fileinto \"Belege\";\r\n    stop;\r\n}\r\n## Flag: |UniqueId:4|Rulename: Gelesen\r\nif address :is \"from\" \"noreply@example.test\"\r\n{\r\n    addflag \"\\\\Seen\";\r\n}\r\n## Flag: |UniqueId:5|Rulename: Verein\r\nif header :contains \"list-id\" \"verein.example.test\"\r\n{\r\n    fileinto \"Verein\";\r\n    stop;\r\n}\r\n";

fn rule(folder: &str, exception: bool) -> ListRule {
    ListRule {
        id: "user.file.offers".into(),
        list_id: "<offers.shop.example>".into(),
        recipient: "me@example.test".into(),
        folder: folder.into(),
        exception,
    }
}
fn change(from: Option<ListRule>, to: Option<ListRule>) -> Change {
    Change {
        id: "user.file.offers".into(),
        from,
        to,
        existing: None,
    }
}
fn mail(list: &str, address: &str, subject: &str) -> HeaderRecord {
    crate::census::parse_headers(
        format!("From: Shop <news@shop.example>\r\nTo: {address}\r\nDelivered-To: {address}\r\nSubject: {subject}\r\nList-Id: {list}\r\n\r\n").as_bytes(),
        crate::census::Direction::Received,
    )
    .unwrap()
}
fn existing(script: &str) -> Existing {
    let first = mail("Offers <offers.shop.example>", "me@example.test", "One");
    let second = mail("Offers <offers.shop.example>", "me@example.test", "Two");
    parse_foreign(script, HOST)
        .unwrap()
        .existing(&[&first, &second])
}

#[test]
fn a_rule_matches_one_list_at_one_address_and_leaves_the_mail_unread() {
    let rule = rule("INBOX/Newsletters", false);
    assert!(rule.matches(&mail(
        "Offers <offers.shop.example>",
        "me@example.test",
        "x"
    )));
    for other in [
        mail("<updates.shop.example>", "me@example.test", "x"),
        mail("<offers.shop.example>", "other@example.test", "x"),
        mail("<more-offers.shop.example>", "me@example.test", "x"),
    ] {
        assert!(!rule.matches(&other));
    }
    let text = rule.text();
    assert!(text.contains("fileinto \"INBOX/Newsletters\";\n  stop;"));
    assert!(!text.contains("addflag") && !text.contains("setflag"));
}

#[test]
fn only_the_delivery_record_says_which_address_received_the_mail() {
    let headers = "To: me@example.test, other@example.test\r\nList-Id: <offers.shop.example>\r\n";
    let to_both = |delivery: &str| {
        crate::census::parse_headers(
            format!("From: news@shop.example\r\n{delivery}{headers}\r\n").as_bytes(),
            crate::census::Direction::Received,
        )
        .unwrap()
    };
    let rule = rule("Newsletters", false);
    assert!(rule.matches(&to_both("Delivered-To: me@example.test\r\n")));
    assert!(!rule.matches(&to_both("Delivered-To: other@example.test\r\n")));
    assert!(!rule.matches(&to_both("")), "To names both addresses");
    // Mail forwarded on to another address keeps the earlier record.
    let forwarded = "Delivered-To: other@example.test\r\nDelivered-To: me@example.test\r\n";
    assert!(!rule.matches(&to_both(forwarded)));
}

#[test]
fn a_rule_reads_the_identifier_at_the_end_of_the_header_only() {
    let quoted = "\"Re: <offers.shop.example>\" <updates.shop.example>";
    let named = "\"Re: <updates.shop.example>\" <offers.shop.example>";
    let offers = rule("Newsletters", false);
    assert!(!offers.matches(&mail(quoted, "me@example.test", "x")));
    assert!(offers.matches(&mail(named, "me@example.test", "x")));

    let starred = ListRule {
        list_id: "<of*er?.shop.example>".into(),
        ..offers
    };
    assert!(starred.text().contains(r#""*<of\\*er\\?.shop.example>""#));
    assert!(starred.matches(&mail("Shop <of*er?.shop.example>", "me@example.test", "x")));
    assert!(!starred.matches(&mail("<offers.shop.example>", "me@example.test", "x")));
}

#[test]
fn filing_rules_come_and_go_without_touching_another_byte() {
    let to = rule("Newsletters", false);
    let with = apply(OWN.as_bytes(), HOST, &change(None, Some(to.clone()))).unwrap();
    assert!(with.find("Rulename: Verein").unwrap() < with.find("user.file.offers").unwrap());
    assert!(with.contains("|UniqueId:6|"));
    assert!(
        find(with.as_bytes(), HOST, &to.id)
            .unwrap()
            .unwrap()
            .is(&to)
    );

    let moved = rule("Angebote", true);
    let first = apply(
        with.as_bytes(),
        HOST,
        &change(Some(to.clone()), Some(moved.clone())),
    )
    .unwrap();
    assert!(first.find("user.file.offers").unwrap() < first.find("Rulename: Rechnungen").unwrap());
    assert!(!first.contains("Newsletters"));

    let without = apply(first.as_bytes(), HOST, &change(Some(moved), None)).unwrap();
    assert_eq!(without, OWN);
}

#[test]
fn an_edited_rule_and_changed_existing_rules_stay_as_they_are() {
    let to = rule("Newsletters", false);
    let with = apply(OWN.as_bytes(), HOST, &change(None, Some(to.clone()))).unwrap();
    let edited = with.replace("fileinto \"Newsletters\"", "fileinto \"Elsewhere\"");
    assert!(matches!(
        apply(edited.as_bytes(), HOST, &change(Some(to.clone()), None)),
        Err(Refusal::FilingEdited { .. })
    ));
    assert!(
        find(edited.as_bytes(), HOST, &to.id)
            .unwrap()
            .unwrap()
            .text
            .contains("Elsewhere")
    );
    let reviewed = Change {
        existing: Some(digest("other rules")),
        ..change(None, Some(to))
    };
    assert!(matches!(
        apply(OWN.as_bytes(), HOST, &reviewed),
        Err(Refusal::ExistingRulesChanged { .. })
    ));
}

#[test]
fn workspace_rules_are_written_and_removed_around_the_filing_rules() {
    const WORKSPACE: &str = "# Local proof artifact. Provider deployment remains locked.\nrequire [\"fileinto\", \"relational\"];\n\n#@ system.unmatched\nif true {\n  keep;\n  stop;\n}\n";
    let to = rule("Newsletters", false);
    let host = apply(OWN.as_bytes(), HOST, &change(None, Some(to.clone()))).unwrap();
    let (foreign, found) = strip(host.as_bytes(), HOST).unwrap();
    assert_eq!(foreign, OWN);
    let script = parse_foreign(&foreign, HOST).unwrap();
    let block = Placement::Block {};
    let both = compose(&foreign, &script, &block, WORKSPACE, HOST, &found)
        .unwrap()
        .host;
    let text = std::str::from_utf8(&both).unwrap();
    assert!(text.find("user.file.offers").unwrap() < text.find("system.unmatched").unwrap());
    assert!(find(&both, HOST, &to.id).unwrap().unwrap().is(&to));
    // Taking the filing rule out leaves the workspace rules alone.
    let without = apply(&both, HOST, &change(Some(to), None)).unwrap();
    assert!(without.contains("system.unmatched") && !without.contains("user.file"));
    assert_eq!(strip(without.as_bytes(), HOST).unwrap().0, OWN);
}

#[test]
fn existing_rules_are_judged_for_this_list_only() {
    assert_eq!(
        existing(OWN),
        Existing::Passes {
            may_act: vec!["Rechnungen".into()]
        }
    );
    let rule = |test: &str, action: &str| {
        format!(
            "require [\"fileinto\",\"imap4flags\",\"copy\"];\n## Flag: |UniqueId:0|Rulename: Shop\nif {test} {{ {action} stop; }}\n"
        )
    };
    let list = "header :contains \"list-id\" \"offers.shop.example\"";
    assert_eq!(
        existing(&rule(list, "fileinto \"Shop\";")),
        Existing::Files {
            rule: "Shop".into(),
            to: ForeignDest::Folder {
                name: "Shop".into()
            }
        }
    );
    // A flag would stay on the message that Mailroom's rule files next. One on mail
    // that the user's rule files itself does not.
    let flags = rule(list, "addflag \"\\\\Seen\";").replace(" stop;", "");
    assert_eq!(
        existing(&flags),
        Existing::Unclear {
            rule: "Shop".into()
        }
    );
    assert_eq!(
        existing(&rule(
            "size :over 1M",
            "addflag \"\\\\Seen\"; fileinto \"Big\";"
        )),
        Existing::Passes {
            may_act: vec!["Shop".into()]
        }
    );
    // More than filing, mail of unknown extent, and mail that is gone.
    for (test, action) in [
        (list, "addflag \"\\\\Seen\"; fileinto \"Shop\";"),
        (list, "fileinto :flags [\"\\\\Seen\"] \"Shop\";"),
        (list, "redirect \"other@example.test\";"),
        (list, "discard;"),
    ] {
        let found = existing(&rule(test, action));
        assert!(
            !matches!(found, Existing::Passes { .. })
                && !matches!(
                    found,
                    Existing::Files {
                        to: ForeignDest::Inbox | ForeignDest::Folder { .. },
                        ..
                    }
                ),
            "{action}: {found:?}"
        );
    }
    assert_eq!(
        existing(&rule("size :over 1M", "fileinto \"Big\";")),
        Existing::Passes {
            may_act: vec!["Shop".into()]
        }
    );
}

#[test]
fn a_rule_behind_is_harmless_only_when_the_new_rule_proves_it() {
    let new = rule("Newsletters", false);
    let acts = |test: &str| {
        let script = format!(
            "require [\"fileinto\",\"relational\",\"comparator-i;ascii-numeric\"];\n## Flag: |UniqueId:0|Rulename: Shop\nif {test} {{ fileinto \"Shop\"; stop; }}\n"
        );
        !(parse_foreign(&script, HOST).unwrap().acting(0, &new)).is_empty()
    };
    for harmless in [
        "header :is \"list-id\" \"<updates.shop.example>\"",
        "header :matches \"list-id\" \"*<updates.shop.example>\"",
        "header :matches \"list-id\" \"*shop.example\"",
        "address :is \"delivered-to\" \"other@example.test\"",
        "address :domain :is \"delivered-to\" \"other.test\"",
        "header :is \"delivered-to\" \"other@example.test\"",
        "not exists \"list-id\"",
        "not header :contains \"list-id\" \"offers.shop.example\"",
        "allof (header :contains \"subject\" \"x\", header :is \"list-id\" \"<a.example>\")",
        "false",
    ] {
        assert!(!acts(harmless), "{harmless}");
    }
    for acting in [
        "address :is \"from\" \"alice@example.test\"",
        "header :contains \"subject\" \"x\"",
        "header :contains \"to\" \"other@example.test\"",
        "header :contains \"list-id\" \"OFFERS.shop\"",
        // The name in front of the identifier can say anything.
        "header :contains \"list-id\" \"Weekly\"",
        "header :matches \"list-id\" \"Weekly*\"",
        "header :is \"list-id\" \"Weekly <offers.shop.example>\"",
        "address :is \"delivered-to\" \"me@example.test\"",
        "anyof (header :is \"list-id\" \"<a.example>\", size :over 1M)",
        // An earlier test can have put any text into the variable.
        "address :domain :is \"delivered-to\" \"${1}\"",
        "not header :contains \"list-id\" \"${shop}\"",
        "true",
    ] {
        assert!(acts(acting), "{acting}");
    }
}

#[test]
fn no_value_of_a_rule_can_get_another_meaning_in_the_script() {
    // The user's own rules use variables, so `${shop}` would stand for other text.
    let own = format!("require [\"variables\"];\r\n{OWN}set \"shop\" \"other\";\r\n");
    let plain = rule("Newsletters", false);
    let odd = [
        ListRule {
            list_id: "<${shop}.shop.example>".into(),
            ..plain.clone()
        },
        ListRule {
            list_id: "<${hex:2a}.shop.example>".into(),
            ..plain.clone()
        },
        ListRule {
            recipient: "${shop}@example.test".into(),
            ..plain.clone()
        },
        ListRule {
            folder: "${shop}".into(),
            ..plain.clone()
        },
    ];
    for rule in odd {
        for script in [OWN, own.as_str()] {
            let written = apply(script.as_bytes(), HOST, &change(None, Some(rule.clone())));
            assert!(written.is_err(), "{rule:?}");
        }
    }
    assert!(apply(OWN.as_bytes(), HOST, &change(None, Some(plain))).is_ok());
}

#[test]
fn workspace_rules_with_a_value_that_a_script_can_reinterpret_are_never_written() {
    let block = |name: &str| {
        let mute = ListRule {
            id: "user.mute.offers".into(),
            list_id: format!("<{name}.shop.example>"),
            ..rule("Muted", false)
        };
        let head = "# Local proof artifact. Provider deployment remains locked.";
        format!("{head}\n{REQUIRED}\n{}", mute.text())
    };
    let script = parse_foreign(OWN, HOST).unwrap();
    let included = Placement::Include {
        script: "mailroom".into(),
    };
    for placement in [Placement::Block {}, included] {
        let written = |name: &str| {
            let found = strip(OWN.as_bytes(), HOST).unwrap().1;
            compose(OWN, &script, &placement, &block(name), HOST, &found).map(|_| ())
        };
        assert_eq!(written("offers"), Ok(()));
        assert_eq!(written("${shop}"), Err(Refusal::MailroomContentInvalid));
    }
}

#[test]
fn a_rule_goes_only_to_the_place_that_was_reviewed() {
    let offers = rule("Newsletters", false);
    let updates = ListRule {
        id: "user.file.updates".into(),
        list_id: "<updates.shop.example>".into(),
        ..offers.clone()
    };
    let with = apply(OWN.as_bytes(), HOST, &change(None, Some(offers))).unwrap();
    let reviewed = place(with.as_bytes(), HOST, Some(false)).unwrap();
    assert_eq!(reviewed.before, Some(3));
    let add = Change {
        id: updates.id.clone(),
        from: None,
        to: Some(updates),
        existing: Some(reviewed.digest()),
    };
    assert!(apply(with.as_bytes(), HOST, &add).is_ok());

    // Mailroom's rules move, and every rule of the user stays the same.
    let at = with.find(FILING.0).unwrap();
    let first = with.find("## Flag: |UniqueId:0|").unwrap();
    let moved = format!("{}{}{}", &with[..first], &with[at..], &with[first..at]);
    assert_eq!(strip(moved.as_bytes(), HOST).unwrap().0, OWN);
    assert!(matches!(
        apply(moved.as_bytes(), HOST, &add),
        Err(Refusal::ExistingRulesChanged { .. })
    ));
}

#[test]
fn mail_that_names_two_lists_belongs_to_neither() {
    let two = crate::census::parse_headers(
        b"From: news@shop.example\r\nDelivered-To: me@example.test\r\nList-Id: <updates.shop.example>\r\nList-Id: <offers.shop.example>\r\n\r\n",
        crate::census::Direction::Received,
    )
    .unwrap();
    let rule = rule("Newsletters", false);
    assert!(!rule.matches(&two));
    let count = "header :count \"eq\" :comparator \"i;ascii-numeric\" \"list-id\" \"1\"";
    assert!(rule.text().contains(count), "{}", rule.text());
}

#[test]
fn a_change_leaves_every_filing_rule_where_it_stands_among_the_users_rules() {
    const LATER: &str = "## Flag: |UniqueId:9|Rulename: Shop\r\nif address :is \"from\" \"news@shop.example\"\r\n{\r\n    fileinto \"Shop\";\r\n    stop;\r\n}\r\n";
    let offers = rule("Newsletters", false);
    let updates = ListRule {
        id: "user.file.updates".into(),
        list_id: "<updates.shop.example>".into(),
        ..offers.clone()
    };
    let add = |rule: &ListRule| Change {
        id: rule.id.clone(),
        from: None,
        to: Some(rule.clone()),
        existing: None,
    };
    let first = apply(OWN.as_bytes(), HOST, &add(&offers)).unwrap();
    let appended = first + LATER;
    let ordered = |text: &str| {
        let place = |needle: &str| text.find(needle).unwrap();
        assert!(place("Rulename: Verein") < place("user.file.offers"));
        assert!(
            place("user.file.offers") < place("Rulename: Shop"),
            "{text}"
        );
    };
    let both = apply(appended.as_bytes(), HOST, &add(&updates)).unwrap();
    ordered(&both);
    let without = Change {
        from: Some(updates.clone()),
        to: None,
        ..add(&updates)
    };
    let one = apply(both.as_bytes(), HOST, &without).unwrap();
    ordered(&one);
    assert!(!one.contains("user.file.updates"));

    // Writing the rules of the workspace keeps the place as well.
    let (foreign, found) = strip(both.as_bytes(), HOST).unwrap();
    let script = parse_foreign(&foreign, HOST).unwrap();
    let workspace = "# Local proof artifact. Provider deployment remains locked.\nrequire [\"fileinto\", \"relational\"];\n\n#@ system.unmatched\nif true {\n  keep;\n  stop;\n}\n";
    let block = Placement::Block {};
    let host = compose(&foreign, &script, &block, workspace, HOST, &found)
        .unwrap()
        .host;
    ordered(std::str::from_utf8(&host).unwrap());
}

#[test]
fn an_exception_is_refused_while_a_rule_of_the_user_stands_before_the_others() {
    let first = rule("Newsletters", true);
    let with = apply(OWN.as_bytes(), HOST, &change(None, Some(first.clone()))).unwrap();
    let own = "if address :is \"from\" \"news@shop.example\" { discard; stop; }\r\n";
    let at = with.find(EXCEPTION.0).unwrap();
    let moved = format!("{}{own}{}", &with[..at], &with[at..]);
    let another = ListRule {
        id: "user.file.updates".into(),
        list_id: "<updates.shop.example>".into(),
        ..first
    };
    let add = |to: ListRule| Change {
        id: to.id.clone(),
        from: None,
        to: Some(to),
        existing: None,
    };
    assert!(apply(with.as_bytes(), HOST, &add(another.clone())).is_ok());
    assert!(matches!(
        apply(moved.as_bytes(), HOST, &add(another)),
        Err(Refusal::FilingEdited { .. })
    ));
}

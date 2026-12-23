//! What the macOS dialog says about a batch, in English and German.
use super::{
    ActionPlan, Method,
    events::{AccountName, Reach},
    filing::{FilingPlan, PlanStep},
    is_request,
};
use crate::{
    confirmation::dialog::{Summary, Wording},
    rules::composition::filing::ListRule,
};

/// Shows every character that is invisible or reorders text as its code, because the
/// sender chose some of these texts.
pub(crate) fn plain(text: &str) -> String {
    let mut shown = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '"' | '\'' | '\\' => shown.push(c),
            _ => shown.extend(c.escape_debug()),
        }
    }
    shown
}

/// What the dialog says about `actions`, each with the login of its account. `None`
/// when every action stays on this Mac.
pub(crate) fn summary(actions: &[(&str, &ActionPlan)]) -> Option<Summary> {
    // Accounts that share a request each hold a copy, but it goes out once.
    let actions: Vec<_> = actions.iter().filter(|(_, a)| !a.is_copy()).collect();
    if !actions.iter().any(|(_, a)| a.runs()) {
        return None;
    }
    let (en, de) = actions.iter().map(|(login, a)| line(login, a)).unzip();
    let (en_count, de_count) = match actions.len() {
        1 => ("this action".into(), "Diese Aktion".into()),
        n => (format!("these {n} actions"), format!("Diese {n} Aktionen")),
    };
    let mut en_detail = "Mailroom starts right after you approve.".to_owned();
    let mut de_detail = "Mailroom beginnt sofort nach deiner Freigabe.".to_owned();
    if actions.iter().any(|(_, a)| is_request(&a.method)) {
        en_detail += " A sent request cannot be taken back.";
        de_detail += " Eine gesendete Anfrage lässt sich nicht zurücknehmen.";
    }
    if actions.iter().any(|(_, a)| a.filing.is_some() && a.runs()) {
        en_detail += " A changed rule runs at your mail provider. Mail that is already there \
                      stays where it is.";
        de_detail += " Eine geänderte Regel läuft bei deinem Mailanbieter. Mails, die schon da \
                      sind, bleiben, wo sie sind.";
    }
    Some(Summary {
        en: Wording {
            title: format!("Approve {en_count} for your subscriptions?"),
            detail: en_detail,
            actions: en,
        },
        de: Wording {
            title: format!("{de_count} für deine Abonnements freigeben?"),
            detail: de_detail,
            actions: de,
        },
    })
}

/// What the dialog says about the message that tests sending from an alias.
pub(crate) fn test_summary(mail: &super::Mail) -> Summary {
    let [from, to, subject] = [&mail.from, &mail.to, mail.subject.as_str()].map(plain);
    Summary {
        en: Wording {
            title: "Send this test message?".into(),
            detail: "It shows whether your mail provider lets you send from this address.".into(),
            actions: vec![format!(
                "Send an email from {from} to {to}. Subject: {subject}"
            )],
        },
        de: Wording {
            title: "Diese Testnachricht senden?".into(),
            detail: "Sie zeigt, ob dein Mailanbieter dich von dieser Adresse senden lässt.".into(),
            actions: vec![format!(
                "Eine E-Mail von {from} an {to} senden. Betreff: {subject}"
            )],
        },
    }
}

/// The sender with the list's identifier.
fn named(a: &ActionPlan) -> String {
    let sender = plain(&a.sender);
    match a.list().identifier() {
        Some(id) => format!("{sender} ({})", plain(id)),
        None => sender,
    }
}
/// One action in English and German. A subject goes last, so it cannot pass for the
/// rest of the sentence.
fn line(login: &str, a: &ActionPlan) -> (String, String) {
    if let Some(filing) = &a.filing {
        return filing_line(login, a, filing);
    }
    let login = plain(login);
    let to = plain(a.address());
    let list = named(a);
    let host = plain(a.host.as_deref().unwrap_or("?"));
    let folder = plain(a.destination.as_deref().unwrap_or("?"));
    let field = |value: Option<&String>| plain(value.map_or("?", |v| v));
    let card = a.copy_card.as_ref();
    let mail_to = field(card.and_then(|c| c.to.as_ref()));
    let mail_from = field(card.and_then(|c| c.from.as_ref()));
    let subject = field(card.and_then(|c| c.subject.as_ref()));
    let (en, de) = match a.method {
        Method::OneClick => (
            format!("Ask {host} with one click to stop the mail from {list} to {to}."),
            format!(
                "{host} mit einem Klick bitten, keine Mails von {list} mehr an {to} zu schicken."
            ),
        ),
        Method::LocalMail => (
            format!(
                "Send an email from {mail_from} to {mail_to} that asks to stop the mail from {list} to {to}. Subject: {subject}"
            ),
            format!(
                "Eine E-Mail von {mail_from} an {mail_to} senden, die darum bittet, keine Mails von {list} mehr an {to} zu schicken. Betreff: {subject}"
            ),
        ),
        Method::MailAppPreparation => (
            format!(
                "Open a draft from {mail_from} to {mail_to} in Mail, about the mail from {list} to {to}. Subject: {subject}"
            ),
            format!(
                "In Mail einen Entwurf von {mail_from} an {mail_to} öffnen. Es geht um die Mails von {list} an {to}. Betreff: {subject}"
            ),
        ),
        Method::BrowserPreparation => (
            format!("Show the unsubscribe link of {list} on {host}. Mailroom does not open it."),
            format!("Den Abmeldelink von {list} auf {host} anzeigen. Mailroom öffnet ihn nicht."),
        ),
        Method::Mute => (
            format!(
                "Save a rule in {login}: once your provider runs it, new mail from {list} to {to} goes to {folder} and is marked read."
            ),
            format!(
                "In {login} eine Regel speichern: Sobald dein Anbieter sie ausführt, kommen neue Mails von {list} an {to} nach {folder} und werden als gelesen markiert."
            ),
        ),
        Method::RemoveMute => (
            format!("Delete the rule for {list} to {to} in {login}."),
            format!("In {login} die Regel für {list} an {to} löschen."),
        ),
        Method::Keep => (
            format!("Keep the mail from {list} to {to} in {login}."),
            format!("Die Mails von {list} an {to} in {login} behalten."),
        ),
        Method::RetirementPreparation => (
            format!("Note in {login} that you want to give up {to}."),
            format!("In {login} notieren, dass du {to} aufgeben willst."),
        ),
        Method::File | Method::StopFiling => unreachable!("a filing action has its plan"),
    };
    let (reach_en, reach_de) = reach(a, &to);
    (reach_en + &en, reach_de + &de)
}

/// A change to a filing rule: the rule, its folder and the account, and what stays on
/// this Mac.
fn filing_line(login: &str, a: &ActionPlan, filing: &FilingPlan) -> (String, String) {
    let login = plain(login);
    let to = plain(a.address());
    let list = named(a);
    let folder_of = |rule: Option<&ListRule>| rule.map(|r| plain(&r.folder));
    let before = folder_of(filing.installed.as_ref());
    let after = folder_of(filing.rule.as_ref())
        .or_else(|| (filing.choice.as_ref()).map(|c| plain(&c.destination)));
    let folder = after.as_ref().or(before.as_ref());
    let folder = folder.map_or("?", String::as_str);
    let stops = filing.choice.is_none();
    match filing.step {
        PlanStep::Activate => {
            let (mut en, mut de) = (String::new(), String::new());
            if filing.create_folder {
                en += &format!("Create the folder {folder} in {login}. ");
                de += &format!("In {login} den Ordner {folder} anlegen. ");
            }
            let mail_en = format!("new mail from {list} to {to} goes to {folder} and stays unread");
            let mail_de =
                format!("Neue Mails von {list} an {to} kommen nach {folder} und bleiben ungelesen");
            match &before {
                None => {
                    en += &format!("Add a rule at the provider of {login}: {mail_en}.");
                    de += &format!("Beim Anbieter von {login} eine Regel anlegen: {mail_de}.");
                }
                Some(before) => {
                    en += &format!("Change the rule at the provider of {login}: {mail_en}.");
                    de += &format!("Beim Anbieter von {login} die Regel ändern: {mail_de}.");
                    if before != folder {
                        en += &format!(" Until now it went to {before}.");
                        de += &format!(" Bisher kamen sie nach {before}.");
                    }
                }
            }
            if filing.rule.as_ref().is_some_and(|r| r.exception) {
                en += " The rule runs before your own rules, as an exception for this list.";
                de += " Die Regel läuft vor deinen eigenen Regeln, als Ausnahme für diese Liste.";
            }
            (en, de)
        }
        PlanStep::Remove => (
            format!(
                "Remove the rule at the provider of {login} that files mail from {list} to {to} in {folder}."
            ),
            format!(
                "Beim Anbieter von {login} die Regel entfernen, die Mails von {list} an {to} unter {folder} ablegt."
            ),
        ),
        PlanStep::Save if stops => (
            format!(
                "Save on this Mac that the rule for {list} to {to} in {login} should go. The rule itself stays for now."
            ),
            format!(
                "Auf diesem Mac speichern, dass die Regel für {list} an {to} in {login} weg soll. Die Regel selbst bleibt vorerst."
            ),
        ),
        PlanStep::Save => (
            format!(
                "Save on this Mac that new mail from {list} to {to} in {login} should go to {folder}. No rule changes yet."
            ),
            format!(
                "Auf diesem Mac speichern, dass neue Mails von {list} an {to} in {login} nach {folder} sollen. Noch ändert sich keine Regel."
            ),
        ),
        PlanStep::Guide if stops => (
            format!(
                "Show how you delete the filter for {list} to {to} in {login}. Mailroom does not change it."
            ),
            format!(
                "Zeigen, wie du den Filter für {list} an {to} in {login} löschst. Mailroom ändert ihn nicht."
            ),
        ),
        PlanStep::Guide => (
            format!(
                "Show how you set up a filter in {login} that files mail from {list} to {to} in {folder}. Mailroom does not change it."
            ),
            format!(
                "Zeigen, wie du in {login} einen Filter einrichtest, der Mails von {list} an {to} unter {folder} ablegt. Mailroom ändert ihn nicht."
            ),
        ),
        PlanStep::Discard => (
            format!(
                "Delete the saved choice for {list} to {to} in {login}. There is no rule to change."
            ),
            format!(
                "In {login} die gespeicherte Auswahl für {list} an {to} löschen. Es gibt keine Regel, die sich ändert."
            ),
        ),
    }
}

/// Whom a request concerns beyond the account that sends it, as whole sentences.
fn reach(a: &ActionPlan, to: &str) -> (String, String) {
    let logins =
        |accounts: &[AccountName]| -> Vec<_> { accounts.iter().map(|a| plain(&a.login)).collect() };
    let (mut en, mut de) = (String::new(), String::new());
    if a.reaches.as_ref().is_some_and(Reach::nobody) {
        en += &format!("{to} currently forwards to nobody. ");
        de += &format!("{to} leitet zurzeit an niemanden weiter. ");
    } else if let Some(reaches) = a.reaches.as_ref().filter(|r| r.beyond(&a.account)) {
        let accounts = logins(&reaches.accounts);
        let (mut all_en, mut all_de) = (accounts.clone(), accounts);
        if !reaches.other_mailboxes.is_empty() {
            let others: Vec<_> = reaches.other_mailboxes.iter().map(|o| plain(o)).collect();
            all_en.push(format!("everyone who reads {}", others.join(" and ")));
            all_de.push(format!("für alle, die {} lesen", others.join(" und ")));
        }
        let (what_en, what_de) = match a.method {
            Method::BrowserPreparation => ("The unsubscribe link", "Der Abmeldelink"),
            _ => ("One request", "Eine Anfrage"),
        };
        let all_de = all_de.join(" und ");
        let all_de = all_de.strip_prefix("für ").unwrap_or(&all_de);
        en += &format!("{what_en} covers {}. ", all_en.join(" and "));
        de += &format!("{what_de} gilt für {all_de}. ");
    }
    if !a.lifted_keeps.is_empty() {
        let kept = logins(&a.lifted_keeps);
        en += &format!(
            "You keep this list in {}, but {to} no longer forwards there. ",
            kept.join(" and ")
        );
        de += &format!(
            "Du behältst diese Liste in {}, aber {to} leitet dorthin nichts mehr weiter. ",
            kept.join(" und ")
        );
    }
    (en, de)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::unsubscribe::CopyCard;

    fn action(method: Method) -> ActionPlan {
        ActionPlan {
            subscription: "s".into(),
            account: "a".into(),
            sender: "news@shop.example".into(),
            recipient: "team@home.example".into(),
            list_id: Some("<offers.shop.example>".into()),
            relayed: None,
            source: String::new(),
            header_digest: String::new(),
            method,
            host: Some("shop.example".into()),
            payload_digest: String::new(),
            role: String::new(),
            destination: Some("Muted".into()),
            effect: String::new(),
            copy_card: Some(CopyCard {
                uri: None,
                to: Some("leave@shop.example".into()),
                from: Some("team@home.example".into()),
                subject: Some("stop\u{202e}me\nnow".into()),
                body: None,
            }),
            mute_rule: None,
            source_ids: Vec::new(),
            target: None,
            shared: None,
            lifted_keeps: Vec::new(),
            reaches: None,
            proven_until: None,
            filing: None,
        }
    }

    #[test]
    fn the_dialog_names_a_shared_request_once_with_everyone_it_reaches() {
        let name = |id: &str| AccountName {
            account: id.into(),
            login: format!("{id}@home.example"),
        };
        let shared = crate::unsubscribe::shared::Part {
            id: "request".into(),
            request: crate::unsubscribe::events::Shared {
                alias: "team@home.example".into(),
                list_id: "offers.shop.example".into(),
                accounts: vec![name("a"), name("b")],
                sent_by: name("a"),
            },
        };
        let mut sent = action(Method::OneClick);
        sent.shared = Some(shared);
        sent.reaches = Some(Reach {
            accounts: vec![name("a"), name("b")],
            other_mailboxes: vec!["family\u{202e}@home.example".into()],
        });
        sent.lifted_keeps = vec![name("c")];
        let mut copy = sent.clone();
        copy.account = "b".into();
        let said = summary(&[("a@home.example", &sent), ("b@home.example", &copy)]).unwrap();
        assert_eq!(said.en.title, "Approve this action for your subscriptions?");
        assert_eq!((said.en.actions.len(), said.de.actions.len()), (1, 1));
        let family = r"family\u{202e}@home.example";
        for (line, texts) in [
            (
                &said.en.actions[0],
                [
                    "a@home.example and b@home.example",
                    "everyone who reads",
                    "You keep this list in c@home.example",
                ],
            ),
            (
                &said.de.actions[0],
                [
                    "a@home.example und b@home.example",
                    "für alle, die",
                    "Du behältst diese Liste in c@home.example",
                ],
            ),
        ] {
            for text in texts.into_iter().chain([family]) {
                assert!(line.contains(text), "{text}: {line}");
            }
        }
    }

    #[test]
    fn the_dialog_names_the_other_mailboxes_of_an_alias_for_one_account_too() {
        let family = r"family\u{202e}@home.example";
        let said = |method, accounts| {
            let mut stop = action(method);
            stop.reaches = Some(Reach {
                accounts,
                other_mailboxes: vec!["family\u{202e}@home.example".into()],
            });
            let request = action(Method::LocalMail);
            let batch = [("me@home.example", &stop), ("me@home.example", &request)];
            let said = summary(&batch).unwrap();
            [&said.en, &said.de].map(|w| w.actions[0].clone())
        };
        let me = || AccountName {
            account: "a".into(),
            login: "me@home.example".into(),
        };
        for (method, en, de) in [
            (Method::OneClick, "One request", "Eine Anfrage"),
            (Method::MailAppPreparation, "One request", "Eine Anfrage"),
            (
                Method::BrowserPreparation,
                "The unsubscribe link",
                "Der Abmeldelink",
            ),
        ] {
            let [in_en, in_de] = said(method.clone(), vec![me()]);
            let start = format!("{en} covers me@home.example and everyone who reads {family}. ");
            assert!(in_en.starts_with(&start), "{in_en}");
            let start = format!("{de} gilt für me@home.example und für alle, die {family} lesen. ");
            assert!(in_de.starts_with(&start), "{in_de}");
            let [in_en, in_de] = said(method, Vec::new());
            let start = format!("{en} covers everyone who reads {family}. ");
            assert!(in_en.starts_with(&start), "{in_en}");
            let start = format!("{de} gilt für alle, die {family} lesen. ");
            assert!(in_de.starts_with(&start), "{in_de}");
        }
    }

    #[test]
    fn the_dialog_says_when_an_alias_forwards_to_nobody_and_not_when_only_to_this_account() {
        let said = |reaches: Option<Reach>| {
            let mut stop = action(Method::OneClick);
            stop.reaches = reaches;
            let said = summary(&[("me@home.example", &stop)]).unwrap();
            [&said.en, &said.de].map(|w| w.actions[0].clone())
        };
        let only = |accounts| {
            Some(Reach {
                accounts,
                other_mailboxes: Vec::new(),
            })
        };
        let me = AccountName {
            account: "a".into(),
            login: "me@home.example".into(),
        };
        let plain = said(None);
        assert_eq!(said(only(vec![me])), plain);
        let [en, de] = said(only(Vec::new()));
        assert_eq!(
            en,
            format!(
                "team@home.example currently forwards to nobody. {}",
                plain[0]
            )
        );
        assert_eq!(
            de,
            format!(
                "team@home.example leitet zurzeit an niemanden weiter. {}",
                plain[1]
            )
        );
    }

    #[test]
    fn the_dialog_names_every_action_of_a_batch_with_a_request() {
        let (keep, mail) = (action(Method::Keep), action(Method::LocalMail));
        assert_eq!(summary(&[("me@home.example", &keep)]), None);
        let said = summary(&[("me@home.example", &keep), ("me@home.example", &mail)]).unwrap();
        assert_eq!(
            said.en.title,
            "Approve these 2 actions for your subscriptions?"
        );
        assert_eq!(
            said.de.title,
            "Diese 2 Aktionen für deine Abonnements freigeben?"
        );
        assert_eq!((said.en.actions.len(), said.de.actions.len()), (2, 2));
        let sent = &said.en.actions[1];
        for text in [
            "from team@home.example to leave@shop.example",
            "news@shop.example (offers.shop.example)",
        ] {
            assert!(sent.contains(text), "{sent}");
        }
        assert!(
            sent.ends_with(r"Subject: stop\u{202e}me\nnow"),
            "a subject cannot reorder or break the line: {sent}"
        );
    }

    #[test]
    fn the_dialog_names_the_rule_the_folder_and_the_account() {
        let list_rule = |folder: &str| ListRule {
            id: "user.file.1".into(),
            list_id: "<offers.shop.example>".into(),
            recipient: "team@home.example".into(),
            folder: folder.into(),
            exception: false,
        };
        let change = |step, installed: Option<&str>, rule: Option<&str>| {
            let mut a = action(Method::File);
            a.filing = Some(FilingPlan {
                id: "user.file.1".into(),
                step,
                choice: rule.map(|folder| crate::unsubscribe::filing::Choice {
                    destination: folder.into(),
                    create: true,
                    exception: false,
                }),
                rule: rule.map(list_rule),
                installed: installed.map(list_rule),
                create_folder: installed.is_none(),
                may_act_first: Vec::new(),
                replaces_mute: false,
                next_mail: None,
                guide: None,
                existing: None,
            });
            a
        };
        let me = "me@home.example";
        let saved = change(PlanStep::Save, None, Some("News"));
        assert_eq!(summary(&[(me, &saved)]), None);

        let added = change(PlanStep::Activate, None, Some("News\u{202e}"));
        let moved = change(PlanStep::Activate, Some("News"), Some("Offers"));
        let removed = change(PlanStep::Remove, Some("News"), None);
        let said = summary(&[(me, &added), (me, &moved), (me, &removed)]).unwrap();
        let expected = [
            (
                [
                    r"Create the folder News\u{202e} in",
                    "Add a rule",
                    "goes to News",
                ],
                [
                    r"den Ordner News\u{202e} anlegen",
                    "eine Regel anlegen",
                    "nach News",
                ],
            ),
            (
                ["Change the rule", "goes to Offers", "went to News"],
                ["die Regel ändern", "nach Offers", "sie nach News"],
            ),
            (
                ["Remove the rule", "in News", "team@home.example"],
                ["die Regel entfernen", "unter News", "team@home.example"],
            ),
        ];
        for (i, (en, de)) in expected.into_iter().enumerate() {
            for (line, texts) in [(&said.en.actions[i], en), (&said.de.actions[i], de)] {
                for text in texts.into_iter().chain([me, "offers.shop.example"]) {
                    assert!(line.contains(text), "{text}: {line}");
                }
            }
        }
        assert!(!said.en.detail.contains("request"), "{}", said.en.detail);
        assert!(!said.de.detail.contains("Anfrage"), "{}", said.de.detail);
        let mail = action(Method::LocalMail);
        let both = summary(&[(me, &moved), (me, &mail)]).unwrap();
        assert!(both.en.detail.contains("request") && both.en.detail.contains("rule"));
    }
}

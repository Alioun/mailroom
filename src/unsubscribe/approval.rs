//! What the macOS dialog says about a batch, in English and German.
use super::{ActionPlan, Method, is_request, list_identifier};
use crate::confirmation::dialog::{Summary, Wording};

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
/// when every action only changes something on this Mac.
pub(crate) fn summary(actions: &[(&str, &ActionPlan)]) -> Option<Summary> {
    if !actions.iter().any(|(_, a)| is_request(&a.method)) {
        return None;
    }
    let (en, de) = actions.iter().map(|(login, a)| line(login, a)).unzip();
    let (en_count, de_count) = match actions.len() {
        1 => ("this action".into(), "Diese Aktion".into()),
        n => (format!("these {n} actions"), format!("Diese {n} Aktionen")),
    };
    Some(Summary {
        en: Wording {
            title: format!("Approve {en_count} for your subscriptions?"),
            detail: "Mailroom starts right after you approve. A sent request cannot be taken back."
                .into(),
            actions: en,
        },
        de: Wording {
            title: format!("{de_count} für deine Abonnements freigeben?"),
            detail: "Mailroom beginnt sofort nach deiner Freigabe. Eine gesendete Anfrage lässt \
                     sich nicht zurücknehmen."
                .into(),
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

/// One action in English and German. A subject goes last, so it cannot pass for the
/// rest of the sentence.
fn line(login: &str, a: &ActionPlan) -> (String, String) {
    let login = plain(login);
    let to = plain(&a.recipient);
    let sender = plain(&a.sender);
    let list = match a.list_id.as_deref().and_then(list_identifier) {
        Some(id) => format!("{sender} ({})", plain(id)),
        None => sender,
    };
    let host = plain(a.host.as_deref().unwrap_or("?"));
    let folder = plain(a.destination.as_deref().unwrap_or("?"));
    let field = |value: Option<&String>| plain(value.map_or("?", |v| v));
    let card = a.copy_card.as_ref();
    let mail_to = field(card.and_then(|c| c.to.as_ref()));
    let mail_from = field(card.and_then(|c| c.from.as_ref()));
    let subject = field(card.and_then(|c| c.subject.as_ref()));
    match a.method {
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
    }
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
        }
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
}

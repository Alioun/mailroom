use super::*;
use crate::{
    census::{AccountId, CensusKeys, EncryptedStore, LocalSecret},
    engine::{self, PreviewInput},
    rules::workspace::{Workspace, WorkspaceInput},
};
const AS_OF: i64 = 1792886400;
/// What the made-up provider in these messages proves.
const TRUST: Trust<'static> = Trust {
    recipients: true,
    authserv: Some("mx.fake.test"),
    filing: filing::Access::MadeUp,
};
fn confirm(
    state: &mut AccountState,
    preview: &Preview,
    receipt: &str,
    action: &str,
    mail_action: Option<&str>,
    now: i64,
) -> Result<Vec<String>, String> {
    super::confirm(
        state,
        "batch",
        "whole",
        preview,
        receipt,
        action,
        mail_action,
        now,
    )
}
fn fixture() -> (tempfile::TempDir, EncryptedStore, AccountState) {
    let dir = tempfile::tempdir().unwrap();
    let sample: serde_json::Value =
        serde_json::from_str(include_str!("../../examples/sample.json")).unwrap();
    let mut input: PreviewInput = serde_json::from_value(sample.clone()).unwrap();
    input.context.account = "unsubscribe-fixture".into();
    input.messages.clear();
    for i in 1..=6 {
        input.messages.push(engine::Fixture { delivery: Default::default(), observed_flags: Some(Default::default()), id: format!("message-{i}"), headers: format!("From: News <news@shop.example>\nDelivered-To: team@home.example.test\nTo: team@home.example.test\nDate: 20 Oct 2026 10:00:00 +0000\nMessage-ID: <unsubscribe-{i}@example.test>\nList-Id: <offers.shop.example>\nList-Unsubscribe: <https://shop.example/remove?token=synthetic-private-token>, <mailto:leave@shop.example?subject=unsubscribe&body=synthetic-mail-token>\nList-Unsubscribe-Post: List-Unsubscribe=One-Click\nAuthentication-Results: mx.fake.test; dkim=pass header.d=shop.example header.s=fixture header.b=synthetic\nDKIM-Signature: v=1; d=shop.example; s=fixture; h=list-unsubscribe:list-unsubscribe-post; b=synthetic-signature\n"), current_folder: "INBOX".into() });
    }
    let mut census = engine::synthetic_census(&input).unwrap();
    census.last_completed_at = Some(AS_OF);
    for (uid, m) in &mut census.folders.get_mut("INBOX").unwrap().messages {
        m.internal_date = format!("{}-Oct-2026 00:00:00 +0000", 18 + uid);
    }
    let store = EncryptedStore::new(
        dir.path().join("journal"),
        CensusKeys::derive(
            &LocalSecret::random(),
            &AccountId::new("unsubscribe-fixture").unwrap(),
        ),
    )
    .unwrap();
    store.save(&census).unwrap();
    let mut state = store.load_state().unwrap();
    setup::tests::prove(
        &mut state,
        Provider::MailboxOrg,
        &["team@home.example.test"],
    );
    state.workspace = Some(Workspace {
        revision: 1,
        input: WorkspaceInput {
            documents: input.documents,
            pins: vec![],
            as_of: 1792886400,
            baseline: crate::rules::proof::Baseline::Current,
        },
    });
    store.save_state(&mut state).unwrap();
    (dir, store, state)
}
fn propose(
    state: &AccountState,
    store: &EncryptedStore,
    input: &ReviewInput,
) -> Result<Preview, String> {
    preview(state, Provider::MailboxOrg, store.keys(), input, TRUST, &[])
}
fn review(state: &AccountState, keys: &CensusKeys, method: Method) -> ReviewInput {
    let r = report(state, Provider::MailboxOrg, keys, 1792886400, TRUST).unwrap();
    ReviewInput {
        as_of: 1792886400,
        selections: vec![Selection {
            filing: None,
            subscription: r.rows[0].id.clone(),
            method,
        }],
        folders: Folders {
            personal: "Muted".into(),
            business: "Quiet".into(),
        },
    }
}
#[test]
fn a_row_reports_its_counts_and_the_inbox_mail_behind_its_suggestion() {
    use subscription_rules::{Gap, Verdict};
    let (_dir, store, original) = fixture();
    let rows = |state: &AccountState, trust| {
        report(state, Provider::MailboxOrg, store.keys(), AS_OF, trust)
            .unwrap()
            .rows
    };
    let row = rows(&original, TRUST).remove(0);
    assert_eq!(row.count_12_months, 6);
    assert_eq!(row.read_share, Some(0.0));
    assert_eq!(row.rank, 1);
    assert!(row.methods.contains(&Method::OneClick));
    assert_eq!(
        serde_json::to_value(&row.suggestion).unwrap(),
        serde_json::json!({
            "state": "suggested",
            "count": 6,
            "dates": ["2026-10-19", "2026-10-20", "2026-10-21", "2026-10-22", "2026-10-23", "2026-10-24"],
        })
    );
    let nothing = Trust {
        recipients: false,
        authserv: None,
        filing: filing::Access::User,
    };
    let unproven = rows(&original, nothing).remove(0);
    assert!(!unproven.methods.contains(&Method::OneClick));
    assert_eq!(
        unproven.suggestion.verdict,
        Verdict::EvidenceMissing(Gap::ListUnproven)
    );

    type Change = fn(&mut crate::census::Census);
    fn first(census: &mut crate::census::Census) -> &mut crate::census::MessageRecord {
        let folder = census.folders.get_mut("INBOX").unwrap();
        folder.messages.get_mut(&1).unwrap()
    }
    fn header(census: &mut crate::census::Census, name: &str, value: &str) {
        for m in census
            .folders
            .get_mut("INBOX")
            .unwrap()
            .messages
            .values_mut()
        {
            m.headers.evidence.insert(name.into(), vec![value.into()]);
        }
    }
    let cases: [(Verdict, Change); 7] = [
        (Verdict::NotSuggested, |c| {
            first(c).flags.insert("\\Seen".into());
        }),
        (Verdict::EvidenceMissing(Gap::ReadStateUnknown), |c| {
            first(c).flags_observed = false;
        }),
        (Verdict::EvidenceMissing(Gap::DeliveryDateUnknown), |c| {
            first(c).internal_date.clear();
        }),
        (Verdict::Suggested, |c| {
            // Only the delivery date counts, never the sender's own Date header.
            first(c).headers.date = Some("24 Apr 2020 00:00:00 +0000".into());
        }),
        (Verdict::NotSuggested, |c| {
            header(c, "list-post", "<mailto:people@example.test>");
        }),
        (Verdict::EvidenceMissing(Gap::ScanTooOld), |c| {
            c.last_completed_at = Some(AS_OF - 20 * 60);
        }),
        (Verdict::EvidenceMissing(Gap::ScanIncomplete), |c| {
            c.acquisition_state = crate::census::ScanState::Cancelled;
        }),
    ];
    for (i, (expected, change)) in cases.into_iter().enumerate() {
        let mut state = original.clone();
        change(&mut state.census);
        let judged = rows(&state, TRUST).remove(0).suggestion.verdict;
        assert_eq!(judged, expected, "case {i}");
    }

    let mut state = original.clone();
    first(&mut state.census)
        .headers
        .evidence
        .insert("list-id".into(), vec!["<other.shop.example>".into()]);
    assert_eq!(
        rows(&state, TRUST).len(),
        2,
        "same domain is not same subscription"
    );
}
/// Gives a message of the made-up list a new sender address.
fn rename_sender(m: &mut crate::census::MessageRecord) {
    for address in [
        m.headers.effective_sender.as_mut().unwrap(),
        &mut m.headers.from[0],
    ] {
        address.address = "hello@shop.example".into();
    }
}
#[test]
fn every_row_of_one_list_shares_the_suggestion_of_that_list() {
    use subscription_rules::Verdict;
    let (_dir, store, mut state) = fixture();
    let judge = |state: &AccountState| {
        let report = report(state, Provider::MailboxOrg, store.keys(), AS_OF, TRUST);
        let rows = report.unwrap().rows.into_iter();
        rows.map(|r| (r.suggestion.verdict, r.suggestion.count))
            .collect::<Vec<_>>()
    };
    // Another list of the same sender says nothing about this one.
    let mut both = state.clone();
    let folder = both.census.folders.get_mut("INBOX").unwrap();
    let mut other = folder.messages[&1].clone();
    other.uid = 90;
    other.headers.message_id_hash = Some("talk".into());
    let evidence = &mut other.headers.evidence;
    evidence.insert("list-id".into(), vec!["<talk.shop.example>".into()]);
    evidence.insert(
        "list-post".into(),
        vec!["<mailto:talk@shop.example>".into()],
    );
    folder.live_uids.insert(90);
    folder.messages.insert(90, other);
    let mut judged = judge(&both);
    judged.sort_by_key(|(_, count)| *count);
    assert_eq!(
        judged,
        [(Verdict::NotSuggested, 1), (Verdict::Suggested, 6)]
    );
    // Nor does a message from an imported archive.
    let mut archived = state.clone();
    let mut old = archived.census.folders["INBOX"].clone();
    old.messages.retain(|uid, _| *uid == 1);
    old.live_uids = [1].into();
    let headers = &mut old.messages.get_mut(&1).unwrap().headers;
    headers.message_id_hash = Some("archived".into());
    headers.evidence.insert(
        "list-post".into(),
        vec!["<mailto:people@example.test>".into()],
    );
    let folder = crate::acquisition::takeout::TAKEOUT_FOLDER;
    archived.census.folders.insert(folder.into(), old);
    assert_eq!(judge(&archived), [(Verdict::Suggested, 6)]);
    // A read message that names the list prevents the suggestion, even when its
    // headers leave the address or the list open.
    for open in ["delivered-to", "list-id"] {
        let mut unclear = state.clone();
        let folder = unclear.census.folders.get_mut("INBOX").unwrap();
        let m = folder.messages.get_mut(&1).unwrap();
        m.flags.insert("\\Seen".into());
        let values = m.headers.evidence.get_mut(open).unwrap();
        if open == "list-id" {
            values.push("<other.shop.example>".into());
        } else {
            values.push("other@me.example".into());
            let mut other = m.headers.delivered_to[0].clone();
            other.address = "other@me.example".into();
            m.headers.delivered_to.push(other);
        }
        let judged = judge(&unclear);
        assert!(
            judged.iter().all(|(v, _)| *v != Verdict::Suggested),
            "{open}: {judged:?}"
        );
    }
    // So does one without a sender, which has no row of its own.
    let mut nameless = state.clone();
    let folder = nameless.census.folders.get_mut("INBOX").unwrap();
    let m = folder.messages.get_mut(&1).unwrap();
    m.flags.insert("\\Seen".into());
    m.headers.effective_sender = None;
    m.headers.from.clear();
    let judged = judge(&nameless);
    assert!(
        judged.iter().all(|(v, _)| *v != Verdict::Suggested),
        "{judged:?}"
    );
    // A header with a second, empty identifier proves no list.
    let mut malformed = state.clone();
    let folder = malformed.census.folders.get_mut("INBOX").unwrap();
    for m in folder.messages.values_mut() {
        let values = m.headers.evidence.get_mut("list-id").unwrap();
        values[0].push_str(" <>");
    }
    let judged = judge(&malformed);
    assert!(
        judged.iter().all(|(v, _)| *v != Verdict::Suggested),
        "{judged:?}"
    );
    // One message that people can answer shows a list where people write, even
    // when it leaves the address open and is unread.
    let mut people = state.clone();
    let folder = people.census.folders.get_mut("INBOX").unwrap();
    let m = folder.messages.get_mut(&1).unwrap();
    let mut other = m.headers.delivered_to[0].clone();
    other.address = "other@me.example".into();
    m.headers.delivered_to.push(other);
    let values = m.headers.evidence.get_mut("delivered-to").unwrap();
    values.push("other@me.example".into());
    let post = vec!["<mailto:news@shop.example>".into()];
    m.headers.evidence.insert("list-post".into(), post);
    let judged = judge(&people);
    assert!(
        judged.iter().all(|(v, _)| *v != Verdict::Suggested),
        "{judged:?}"
    );
    let folder = state.census.folders.get_mut("INBOX").unwrap();
    for uid in 4..=6 {
        rename_sender(folder.messages.get_mut(&uid).unwrap());
    }
    assert_eq!(judge(&state), [(Verdict::Suggested, 6); 2]);
    // One message people can answer makes the whole list a discussion.
    let mut discussion = state.clone();
    let folder = discussion.census.folders.get_mut("INBOX").unwrap();
    let headers = &mut folder.messages.get_mut(&1).unwrap().headers;
    headers.evidence.insert(
        "list-post".into(),
        vec!["<mailto:people@example.test>".into()],
    );
    assert_eq!(judge(&discussion), [(Verdict::NotSuggested, 6); 2]);
    let folder = state.census.folders.get_mut("INBOX").unwrap();
    let old = folder.messages.get_mut(&1).unwrap();
    old.flags.insert("\\Seen".into());
    assert_eq!(judge(&state), [(Verdict::NotSuggested, 6); 2]);
}
#[test]
fn only_messages_that_prove_their_own_address_count_toward_a_suggestion() {
    use subscription_rules::{Gap, Verdict};
    let (_dir, store, mut state) = fixture();
    let judge = |state: &AccountState| {
        let report = report(state, Provider::MailboxOrg, store.keys(), AS_OF, TRUST);
        let row = report.unwrap().rows.remove(0);
        (row.suggestion.verdict, row.suggestion.count)
    };
    let message = |state: &mut AccountState, uid, change: fn(&mut crate::census::HeaderRecord)| {
        let folder = state.census.folders.get_mut("INBOX").unwrap();
        change(&mut folder.messages.get_mut(&uid).unwrap().headers);
    };
    message(&mut state, 1, |h| h.delivered_to.clear());
    assert_eq!(judge(&state), (Verdict::Suggested, 5));
    message(&mut state, 2, |h| {
        h.evidence
            .insert("x-simplelogin-type".into(), vec!["Forward".into()]);
    });
    assert_eq!(
        judge(&state),
        (Verdict::EvidenceMissing(Gap::ListUnproven), 4)
    );
}
/// Turns the mail into mail as SimpleLogin forwards it from `news@alias.example`. It
/// keeps what the sender wrote under its own names.
fn relay(state: &mut AccountState) {
    const LOGIN: &str = "me@example.test";
    state.census.account_login = Some(LOGIN.into());
    let documents = &mut state.workspace.as_mut().unwrap().input.documents;
    documents.override_yaml = (documents.override_yaml).replace(
        "addresses:\n",
        "addresses:\n    me@example.test: personal\n",
    );
    for m in (state.census.folders.get_mut("INBOX").unwrap().messages).values_mut() {
        let h = &mut m.headers;
        h.delivered_to[0].address = LOGIN.into();
        let list = h.evidence.remove("list-id").unwrap();
        let link = h.evidence["list-unsubscribe"].clone();
        let offer = h.evidence["list-unsubscribe-post"].clone();
        let own = |name: &str| format!("x-simplelogin-{name}");
        h.evidence.extend([
            (own("envelope-to"), vec!["news@alias.example".into()]),
            (own("original-list-id"), list),
            (own("original-list-unsubscribe"), link),
            (own("original-list-unsubscribe-post"), offer),
        ]);
    }
}
#[test]
fn relayed_mail_offers_the_senders_link_and_never_the_relays_own() {
    let (_dir, store, mut state) = fixture();
    relay(&mut state);
    let mut headers = |change: fn(&mut crate::census::HeaderRecord)| {
        for m in (state.census.folders.get_mut("INBOX").unwrap().messages).values_mut() {
            change(&mut m.headers);
        }
        let mut rows = report(&state, Provider::MailboxOrg, store.keys(), AS_OF, TRUST)
            .unwrap()
            .rows;
        assert_eq!(rows.len(), 1);
        (rows.remove(0), state.clone())
    };
    // SimpleLogin put its own link in, and the sender's is still known.
    let (row, both) = headers(|h| {
        let link = "<https://relay.example/disable>".into();
        h.evidence.insert("list-unsubscribe".into(), vec![link]);
    });
    assert!(row.methods.contains(&Method::BrowserPreparation));
    assert!(!row.relay_link_only);
    let input = review(&both, store.keys(), Method::BrowserPreparation);
    let preview = propose(&both, &store, &input).unwrap();
    assert_eq!(preview.actions[0].host.as_deref(), Some("shop.example"));

    // Only the relay's link is known. A rule files this list and no other.
    let (row, mut one) = headers(|h| {
        h.evidence.remove("x-simplelogin-original-list-unsubscribe");
    });
    assert_eq!(row.methods, [Method::Mute, Method::Keep]);
    assert!(row.relay_link_only);
    let input = review(&one, store.keys(), Method::Mute);
    let preview = propose(&one, &store, &input).unwrap();
    let proof = preview.proof.as_ref().unwrap();
    assert!(
        proof
            .artifact
            .executable()
            .contains("\"x-simplelogin-original-list-id\" \"<offers.shop.example>\"")
    );
    confirm(&mut one, &preview, &preview.receipt, CONFIRM, None, AS_OF).unwrap();
    store.save_state(&mut one).unwrap();
}
/// Saves a mute of the first list.
fn muted(state: &mut AccountState, store: &EncryptedStore) {
    let preview = propose(state, store, &review(state, store.keys(), Method::Mute)).unwrap();
    confirm(state, &preview, &preview.receipt, CONFIRM, None, AS_OF).unwrap();
}
/// The values of the relay's header `name` in the mail that a mute files.
fn filed(state: &AccountState, name: &str) -> Vec<Option<String>> {
    let proof = mute::proof(state, Provider::MailboxOrg, AS_OF, true).unwrap();
    let messages = &state.census.folders["INBOX"].messages;
    assert_eq!(proof.decisions.len(), messages.len());
    (messages.values().zip(&proof.decisions))
        .filter(|(_, d)| (d.matched_rule.as_ref()).is_some_and(|r| r.starts_with("user.mute.")))
        .map(|(m, _)| m.headers.evidence.get(name).map(|v| v[0].clone()))
        .collect()
}
#[test]
fn a_mute_never_files_in_a_folder_that_a_script_can_reinterpret() {
    let (_dir, store, state) = fixture();
    let mut input = review(&state, store.keys(), Method::Mute);
    input.folders.personal = "${shop}".into();
    assert!(propose(&state, &store, &input).is_err());
}
#[test]
fn a_mute_files_only_the_mail_of_its_own_alias() {
    const ALIAS: &str = "x-simplelogin-envelope-to";
    let (_dir, store, mut state) = fixture();
    relay(&mut state);
    let inbox = &mut state.census.folders.get_mut("INBOX").unwrap().messages;
    for (_, m) in inbox.range_mut(4..) {
        let other = vec!["<Other@alias.example>".into()];
        m.headers.evidence.insert(ALIAS.into(), other);
    }
    let first = report(&state, Provider::MailboxOrg, store.keys(), AS_OF, TRUST);
    let first = first.unwrap().rows.remove(0).relayed.unwrap().alias;
    muted(&mut state, &store);
    let filed = filed(&state, ALIAS);
    assert_eq!(filed.len(), 3);
    for alias in filed {
        let alias = alias.unwrap().to_lowercase();
        assert_eq!(alias.trim_matches(['<', '>']), first);
    }
}
#[test]
fn a_mute_of_relayed_mail_without_a_list_leaves_a_later_list_alone() {
    const LIST: &str = "x-simplelogin-original-list-id";
    let (_dir, store, mut state) = fixture();
    relay(&mut state);
    let inbox = |state: &mut AccountState, change: fn(&mut crate::census::HeaderRecord)| {
        let messages = &mut state.census.folders.get_mut("INBOX").unwrap().messages;
        messages.values_mut().for_each(|m| change(&mut m.headers));
    };
    inbox(&mut state, |h| {
        h.evidence.remove(LIST);
    });
    muted(&mut state, &store);
    assert_eq!(filed(&state, LIST), vec![None; 6]);
    inbox(&mut state, |h| {
        let list = vec!["<later.shop.example>".into()];
        h.evidence.insert(LIST.into(), list);
    });
    assert_eq!(filed(&state, LIST), []);
}
#[test]
fn a_keep_from_before_mailroom_told_relayed_lists_apart_still_holds() {
    let (_dir, store, mut state) = fixture();
    relay(&mut state);
    let input = review(&state, store.keys(), Method::Keep);
    let preview = propose(&state, &store, &input).unwrap();
    confirm(&mut state, &preview, &preview.receipt, CONFIRM, None, AS_OF).unwrap();
    let row = |state: &AccountState| {
        let report = report(state, Provider::MailboxOrg, store.keys(), AS_OF, TRUST);
        report.unwrap().rows.remove(0)
    };
    // As an earlier version saved it: the list had no name and another ID.
    let former = row(&state).former.unwrap();
    let keep = &mut state.unsubscribe.actions[0];
    keep.relayed = None;
    keep.subscription = former;
    assert_eq!(row(&state).follow_up, subscription_rules::FollowUp::Kept);
}
#[test]
fn relayed_mail_allows_a_shared_request_only_with_the_senders_own_link_and_offer() {
    let (_dir, store, mut state) = fixture();
    const POST: &str = "x-simplelogin-original-list-unsubscribe-post";
    relay(&mut state);
    let look = |state: &AccountState| {
        let report = report(state, Provider::MailboxOrg, store.keys(), AS_OF, TRUST).unwrap();
        let through = report.rows.into_iter().next().unwrap().through.unwrap();
        (through.alias, through.list_id, through.requests)
    };
    let list = |requests: &[Method]| {
        let (alias, list) = ("news@alias.example", "offers.shop.example");
        (alias.into(), list.into(), requests.to_vec())
    };
    assert_eq!(look(&state), list(&[Method::OneClick]));

    let changed = |change: fn(&mut crate::census::HeaderRecord)| {
        let mut state = state.clone();
        for m in (state.census.folders.get_mut("INBOX").unwrap().messages).values_mut() {
            change(&mut m.headers);
        }
        look(&state)
    };
    // SimpleLogin adds the one-click offer to every link.
    let unoffered = changed(|h| drop(h.evidence.remove(POST)));
    // Its own link can switch the alias off.
    let replaced = changed(|h| {
        let link = "<https://relay.example/disable>".into();
        h.evidence.insert("list-unsubscribe".into(), vec![link]);
    });
    let unsigned = changed(|h| drop(h.evidence.remove("authentication-results")));
    for look in [unoffered, replaced, unsigned] {
        assert_eq!(look, list(&[]));
    }
}
#[test]
fn gmail_mail_counts_as_inbox_mail_by_its_label() {
    let (_dir, store, mut state) = fixture();
    let folder = state.census.folders.remove("INBOX").unwrap();
    state
        .census
        .folders
        .insert("[Gmail]/All Mail".into(), folder);
    let count = |state: &AccountState| {
        let report = report(state, Provider::Gmail, store.keys(), AS_OF, TRUST).unwrap();
        report.rows[0].suggestion.count
    };
    assert_eq!(count(&state), 0);
    let folder = state.census.folders.get_mut("[Gmail]/All Mail").unwrap();
    for m in folder.messages.values_mut() {
        m.gmail_labels.insert("\\Inbox".into());
    }
    assert_eq!(count(&state), 6);
}
#[test]
fn https_dns_and_checked_peer_refuse_ambiguous_private_and_mapped_destinations() {
    for raw in [
        "http://shop.example/x",
        "https://user:password@shop.example/x",
        "https://shop.example:444/x",
        "https://shop.example:/x",
        "https://shop.example:garbage/x",
        "https://shop.example/x%",
        "https://shop.example/x%zz",
        "https://shop.example/x#fragment",
        "https://shop.example\\@127.0.0.1/x",
        "https://127.0.0.1/x",
        "https://10.0.0.1/x",
        "https://[::1]/x",
        "https://[::ffff:8.8.8.8]/x",
        "https://[fe80::1]/x",
        "https://[fc00::1]/x",
        "https://2130706433/x",
        "https://0177.0.0.1/x",
        "https://0x7f000001/x",
        "https://shop.example/%0d\n",
    ] {
        assert!(safety::Endpoint::parse(raw).is_err(), "Rejected unsafe URL");
    }
    for ip in [
        "0.0.0.0",
        "10.1.2.3",
        "100.64.0.1",
        "127.1.2.3",
        "169.254.1.1",
        "172.31.1.1",
        "192.168.1.1",
        "198.18.0.1",
        "224.1.1.1",
        "::",
        "::1",
        "::ffff:127.0.0.1",
        "64:ff9b::a00:1",
        "2001:db8::1",
        "2002:7f00:1::",
        "3fff:1::1",
    ] {
        assert!(
            !safety::public(ip.parse().unwrap()),
            "Nonpublic or transition IP"
        );
    }
    let raw = "https://shop.example/remove?token=synthetic-private-token";
    assert!(safety::Endpoint::parse(raw).unwrap().bind(&[]).is_err());
    assert!(
        safety::Endpoint::parse(raw)
            .unwrap()
            .bind(&["8.8.8.8".parse().unwrap(), "127.0.0.1".parse().unwrap()])
            .is_err()
    );
    let post = safety::Endpoint::parse(raw)
        .unwrap()
        .bind(&["8.8.8.8".parse().unwrap()])
        .unwrap();
    assert!(post.verify_peer("1.1.1.1".parse().unwrap()).is_err());
    assert!(post.verify_peer("8.8.8.8".parse().unwrap()).is_ok());
    assert_eq!(post.headers().len(), 1);
    assert!(
        !format!("{:?}", safety::Endpoint::parse(raw).unwrap()).contains("synthetic-private-token")
    );
}
fn first(state: &AccountState) -> Entry {
    state.unsubscribe.records()[0].entry.clone()
}
#[test]
fn an_approved_request_runs_once_and_its_record_leaves_out_every_token() {
    let (_dir, store, mut state) = fixture();
    let input = review(&state, store.keys(), Method::OneClick);
    let p = propose(&state, &store, &input).unwrap();
    assert_eq!(p.receipt.len(), 64);
    assert!(
        confirm(
            &mut state.clone(),
            &p,
            &"x".repeat(64),
            CONFIRM,
            None,
            1792886400
        )
        .is_err()
    );
    let ids = confirm(&mut state, &p, &p.receipt, CONFIRM, None, 1792886400).unwrap();
    store.save_state(&mut state).unwrap();
    assert_eq!(
        first(&store.load_state().unwrap()).status,
        Status::Uncertain,
        "a saved approval without an answer reloads as unknown"
    );
    carry_out(&mut state, &ids[0], &p.actions[0], AS_OF, &Synthetic).unwrap();
    assert!(
        carry_out(&mut state, &ids[0], &p.actions[0], AS_OF, &Synthetic).is_err(),
        "never repeated"
    );
    store.save_state(&mut state).unwrap();
    let mut recovered = store.load_state().unwrap();
    assert_eq!(first(&recovered).status, Status::HttpObserved);
    assert_eq!(first(&recovered).success, "unknown");
    assert!(
        !serde_json::to_string(&recovered.unsubscribe)
            .unwrap()
            .contains("synthetic-mail-token"),
        "A message body is never kept, even in the encrypted account"
    );
    let encoded = serde_json::to_string(&recovered.unsubscribe.records()).unwrap();
    assert!(!encoded.contains("synthetic-private-token"));
    assert!(!encoded.contains("synthetic-mail-token"));
    assert!(!encoded.contains("https://"));
    let fresh = propose(&recovered, &store, &input).unwrap();
    assert_ne!(fresh.receipt, p.receipt);
    assert!(
        confirm(
            &mut recovered,
            &fresh,
            &p.receipt,
            CONFIRM,
            None,
            1792886400
        )
        .is_err()
    );
    let mail = review(&recovered, store.keys(), Method::LocalMail);
    let p = propose(&recovered, &store, &mail).unwrap();
    assert!(
        confirm(
            &mut recovered.clone(),
            &p,
            &p.receipt,
            CONFIRM,
            None,
            1792886400
        )
        .is_err()
    );
    assert!(
        confirm(
            &mut recovered,
            &p,
            &p.receipt,
            CONFIRM,
            Some(MAIL_CONFIRM),
            1792886400
        )
        .is_ok()
    );
    assert!(
        safety::Mail::parse(
            "mailto:leave@shop.example?subject=x%0d%0aBcc:evil@example.test",
            "team@home.example.test"
        )
        .is_err()
    );
    assert!(
        safety::Mail::parse(
            "mailto:leave@shop.example?bcc=evil@example.test",
            "team@home.example.test"
        )
        .is_err()
    );
}
#[test]
fn mute_compiles_exact_list_before_bulk_marks_seen_and_preserves_user_edits() {
    let (_dir, store, mut state) = fixture();
    let input = review(&state, store.keys(), Method::Mute);
    let p = propose(&state, &store, &input).unwrap();
    let proof = p.proof.as_ref().unwrap();
    assert!(proof.artifact.executable().contains(
        "header :is :comparator \"i;ascii-casemap\" \"list-id\" \"<offers.shop.example>\""
    ));
    assert!(
        proof
            .decisions
            .iter()
            .all(|d| d.mark_read && d.destination.label() == "Personal/Muted")
    );
    confirm(&mut state, &p, &p.receipt, CONFIRM, None, 1792886400).unwrap();
    store.save_state(&mut state).unwrap();
    let remove = ReviewInput {
        selections: vec![Selection {
            filing: None,
            subscription: input.selections[0].subscription.clone(),
            method: Method::RemoveMute,
        }],
        ..input.clone()
    };
    let p = propose(&state, &store, &remove).unwrap();
    assert!(
        p.proof
            .as_ref()
            .unwrap()
            .decisions
            .iter()
            .all(|d| !d.mark_read)
    );
    state
        .workspace
        .as_mut()
        .unwrap()
        .input
        .documents
        .override_yaml = state
        .workspace
        .as_ref()
        .unwrap()
        .input
        .documents
        .override_yaml
        .replace("folder: Muted", "folder: Edited");
    assert!(propose(&state, &store, &remove).is_err());
}
#[test]
fn follow_up_requires_a_new_message_and_judges_its_arrival_date() {
    use subscription_rules::FollowUp;
    let (_dir, store, mut state) = fixture();
    let input = review(&state, store.keys(), Method::OneClick);
    let p = propose(&state, &store, &input).unwrap();
    let time = 1792886400;
    confirm(&mut state, &p, &p.receipt, CONFIRM, None, time).unwrap();
    let id = first(&state).id;
    let answer = Event::now(Source::ListOperator, Step::Answered { code: 202 });
    state.unsubscribe.append(&id, answer).unwrap();
    let look = |s: &AccountState| {
        report(
            s,
            Provider::MailboxOrg,
            store.keys(),
            time + 20 * 86400,
            TRUST,
        )
        .unwrap()
        .rows
        .remove(0)
        .follow_up
    };
    let edit = |s: &mut AccountState, change: &dyn Fn(&mut crate::census::MessageRecord)| {
        let folder = s.census.folders.get_mut("INBOX").unwrap();
        change(folder.messages.get_mut(&70).unwrap());
    };
    assert_eq!(look(&state), FollowUp::NoNewArrival);
    let f = state.census.folders.get_mut("INBOX").unwrap();
    let mut m = f.messages[&1].clone();
    m.uid = 70;
    m.gmail_message_id = Some("70".into());
    m.internal_date = "09-Nov-2026 10:00:00 +0000".into();
    f.messages.insert(70, m);
    f.live_uids.insert(70);
    assert_eq!(
        look(&state),
        FollowUp::NoNewArrival,
        "Another copy cannot make a known Message-ID new"
    );
    edit(&mut state, &|m| {
        m.headers.message_id_hash = Some(digest(b"new-message-identity"))
    });
    assert_eq!(look(&state), FollowUp::NeedsAttention);
    edit(&mut state, &|m| {
        m.internal_date = "07-Nov-2026 10:00:00 +0000".into()
    });
    assert_eq!(
        look(&state),
        FollowUp::ExpectedArrival,
        "Looking on day 20 leaves a day 13 message expected"
    );
    let lost = Event::now(Source::Mailroom, Step::NoReply);
    state.unsubscribe.append(&id, lost).unwrap();
    assert_eq!(look(&state), FollowUp::OutcomeUnknown);
}

#[test]
fn a_saved_filing_rule_settles_late_mail_unless_new_mail_reaches_the_inbox() {
    use subscription_rules::FollowUp;
    const DAY: i64 = 86400;
    let (_dir, store, mut state) = fixture();
    let time = AS_OF;
    let approve = |state: &mut AccountState, method, at| {
        let mut input = review(state, store.keys(), method);
        input.as_of = AS_OF;
        let p = propose(state, &store, &input).unwrap();
        confirm(state, &p, &p.receipt, CONFIRM, None, at).unwrap();
    };
    approve(&mut state, Method::OneClick, time);
    let id = first(&state).id;
    let answer = Event::now(Source::ListOperator, Step::Answered { code: 202 });
    state.unsubscribe.append(&id, answer).unwrap();
    let deliver = |state: &mut AccountState, uid: u32, folder: &str, at: i64| {
        let mut m = state.census.folders["INBOX"].messages[&1].clone();
        let at = chrono::DateTime::from_timestamp(at, 0).unwrap();
        m.uid = uid;
        m.internal_date = at.format("%d-%b-%Y %H:%M:%S +0000").to_string();
        m.headers.message_id_hash = Some(digest(&uid.to_be_bytes()));
        let empty = crate::census::FolderCensus {
            messages: Default::default(),
            live_uids: Default::default(),
            ..state.census.folders["INBOX"].clone()
        };
        let folder = state.census.folders.entry(folder.into()).or_insert(empty);
        folder.live_uids.insert(uid);
        folder.messages.insert(uid, m);
    };
    let look = |state: &AccountState| {
        let now = time + 30 * DAY;
        let report = report(state, Provider::MailboxOrg, store.keys(), now, TRUST);
        report.unwrap().rows.remove(0).follow_up
    };
    deliver(&mut state, 70, "INBOX", time + 15 * DAY);
    assert_eq!(look(&state), FollowUp::NeedsAttention);
    approve(&mut state, Method::Mute, time + 16 * DAY);
    assert_eq!(look(&state), FollowUp::Filed);
    deliver(&mut state, 71, "Muted", time + 17 * DAY);
    assert_eq!(look(&state), FollowUp::Filed);
    deliver(&mut state, 72, "INBOX", time + 18 * DAY);
    assert_eq!(look(&state), FollowUp::ReachedInbox);
}
#[test]
fn a_list_shows_its_name_as_the_newest_message_writes_it() {
    let (_dir, store, mut state) = fixture();
    let mut look = |header: &str| {
        for m in (state.census.folders.get_mut("INBOX").unwrap().messages).values_mut() {
            let headers = vec![header.to_owned()];
            m.headers.evidence.insert("list-id".into(), headers);
        }
        let report = report(&state, Provider::MailboxOrg, store.keys(), AS_OF, TRUST);
        let row = report.unwrap().rows.remove(0);
        (row.list_name, row.list_id.unwrap())
    };
    let named = |name: &str, id: &str| (Some(name.to_owned()), id.to_owned());
    assert_eq!(
        look("Music Weekly <Music.Shop.Example>"),
        named("Music Weekly", "music weekly <music.shop.example>")
    );
    assert_eq!(
        look(r#""Shop, \"Best\" <Offers>" <offers.shop.example>"#).0,
        Some(r#"Shop, "Best" <Offers>"#.into())
    );
    assert_eq!(
        look("=?utf-8?Q?K=C3=BCchenclub?= <kitchen.example>").0,
        Some("Küchenclub".into())
    );
    // A direction character could reorder the words of an approval.
    for turn in ('\u{202a}'..='\u{202e}')
        .chain('\u{2066}'..='\u{2069}')
        .chain(['\u{61c}', '\u{200e}', '\u{200f}'])
    {
        let coded: String = (turn.to_string().bytes())
            .map(|b| format!("={b:02X}"))
            .collect();
        let header = format!("=?utf-8?Q?Shop{coded}moc?= <offers.shop.example>");
        assert_eq!(look(&header).0, None, "{turn:?}");
    }
    assert_eq!(look("<offers.shop.example>").0, None);
    assert_eq!(look("offers.shop.example").0, None);
}
#[test]
fn each_row_says_when_its_last_message_arrived() {
    use crate::acquisition::takeout::TAKEOUT_FOLDER;
    let (_dir, store, mut state) = fixture();
    let mut deliver = |uid: u32, folder: &str, day: u32, name: &str| {
        let inbox = &state.census.folders["INBOX"];
        let mut m = inbox.messages[&1].clone();
        let empty = crate::census::FolderCensus {
            messages: Default::default(),
            live_uids: Default::default(),
            ..inbox.clone()
        };
        m.uid = uid;
        m.internal_date = if folder == TAKEOUT_FOLDER {
            // The import copies the sender's own Date header.
            format!("Sun, {day:02} Nov 2026 10:00:00 +0000")
        } else {
            format!("{day:02}-Nov-2026 10:00:00 +0000")
        };
        m.headers.message_id_hash = Some(digest(&uid.to_be_bytes()));
        let header = vec![format!("{name} <offers.shop.example>")];
        m.headers.evidence.insert("list-id".into(), header);
        if name == "Shop news" {
            rename_sender(&mut m);
        }
        let folder = state.census.folders.entry(folder.into()).or_insert(empty);
        folder.live_uids.insert(uid);
        folder.messages.insert(uid, m);
    };
    deliver(70, "INBOX", 4, "Shop letters");
    deliver(71, "INBOX", 6, "Shop news");
    deliver(73, "INBOX", 2, "Shop news");
    deliver(72, TAKEOUT_FOLDER, 8, "Shop letters");
    let at = |day| {
        let day = chrono::NaiveDate::from_ymd_opt(2026, 11, day).unwrap();
        Some(day.and_hms_opt(10, 0, 0).unwrap().and_utc().timestamp())
    };
    let report = report(&state, Provider::MailboxOrg, store.keys(), AS_OF, TRUST).unwrap();
    let named: BTreeMap<_, _> = (report.rows.iter())
        .filter_map(|r| Some((r.list_name.as_deref()?, r.last_arrival)))
        .collect();
    assert_eq!(
        named,
        BTreeMap::from([("Shop letters", at(4)), ("Shop news", at(6))])
    );
}
#[test]
fn a_message_that_arrives_after_the_review_began_replaces_the_unsubscribe_link() {
    let (_dir, store, mut state) = fixture();
    let input = review(&state, store.keys(), Method::OneClick);
    let before = propose(&state, &store, &input).unwrap();
    let folder = state.census.folders.get_mut("INBOX").unwrap();
    let mut newer = folder.messages[&1].clone();
    newer.uid = 70;
    newer.internal_date = "09-Nov-2026 10:00:00 +0000".into();
    newer.headers.date = Some("Mon, 09 Nov 2026 10:00:00 +0000".into());
    newer.headers.message_id_hash = Some(digest(b"newer"));
    let links = newer.headers.evidence.get_mut("list-unsubscribe").unwrap();
    links[0] = links[0].replace("synthetic-private-token", "changed");
    folder.messages.insert(70, newer);
    folder.live_uids.insert(70);
    let after = propose(&state, &store, &input).unwrap();
    assert_ne!(
        after.actions[0].payload_digest,
        before.actions[0].payload_digest
    );
}

#[test]
fn an_earlier_record_keeps_its_saved_fields_and_its_list_after_the_mail_is_gone() {
    let (_dir, store, mut state) = fixture();
    let look = |s: &AccountState| {
        report(s, Provider::MailboxOrg, store.keys(), 1792886400, TRUST)
            .unwrap()
            .rows
    };
    let row = look(&state).remove(0);
    let saved = Entry {
        id: "earlier-request".into(),
        subscription: row.id.clone(),
        sender_key: row.sender.clone(),
        method: Method::OneClick,
        time: 1792000000,
        status: Status::Intent,
        host: Some("shop.example".into()),
        payload_digest: "digest".into(),
        source_ids: vec![],
        http_status: None,
        success: "unknown".into(),
        smtp: None,
        resolved: None,
    };
    let before = serde_json::to_value(&saved).unwrap();
    state.unsubscribe.history.push(saved);
    let rows = look(&state);
    assert!(match_earlier_records(&mut state, &rows));
    assert!(
        !match_earlier_records(&mut state, &rows),
        "A proven list is saved once"
    );

    let sent = resolve(&state, "earlier-request", crate::send::Resolution::Sent).unwrap();
    record_event(&mut state, "earlier-request", sent).unwrap();
    let folder = state.census.folders.get_mut("INBOX").unwrap();
    folder.messages.clear();
    folder.live_uids.clear();
    store.save_state(&mut state).unwrap();
    let state = store.load_state().unwrap();

    assert_eq!(
        serde_json::to_value(&state.unsubscribe.history[0]).unwrap(),
        before,
        "What happened later never changes the saved record"
    );
    let record = state.unsubscribe.record("earlier-request").unwrap();
    assert!(record.earlier);
    assert_eq!(record.entry.status, Status::HttpObserved);
    let list = record.list.unwrap();
    assert_eq!(
        (list.list_id, list.recipient),
        (row.list_id, row.recipient),
        "The list stays known without its messages"
    );
    let steps: Vec<_> = record.events.iter().map(|e| (e.source, &e.step)).collect();
    assert!(matches!(
        steps[..],
        [
            (Source::Mailroom, Step::ListMatched { .. }),
            (Source::User, Step::MarkedSent)
        ]
    ));
}

#[test]
fn a_lost_answer_stays_in_the_record_after_the_user_settles_it() {
    let (_dir, store, mut state) = fixture();
    let input = review(&state, store.keys(), Method::OneClick);
    let p = propose(&state, &store, &input).unwrap();
    let id = confirm(&mut state, &p, &p.receipt, CONFIRM, None, 1792886400)
        .unwrap()
        .remove(0);
    let lost = Event::now(Source::Mailroom, Step::NoReply);
    state.unsubscribe.append(&id, lost).unwrap();
    let not_sent = resolve(&state, &id, crate::send::Resolution::NotSent).unwrap();
    record_event(&mut state, &id, not_sent).unwrap();
    assert!(resolve(&state, &id, crate::send::Resolution::Sent).is_err());

    let record = state.unsubscribe.record(&id).unwrap();
    assert_eq!(record.entry.status, Status::NotSent);
    assert!(matches!(
        record.events[..],
        [
            Event {
                at: 1792886400,
                source: Source::User,
                step: Step::Approved { .. }
            },
            Event {
                source: Source::Mailroom,
                step: Step::NoReply,
                ..
            },
            Event {
                source: Source::User,
                step: Step::MarkedNotSent,
                ..
            },
        ]
    ));
}

#[test]
fn one_review_makes_one_choice_for_each_list() {
    let (_dir, store, mut state) = fixture();
    let folder = state.census.folders.get_mut("INBOX").unwrap();
    let mut renamed = folder.messages[&1].clone();
    renamed.uid = 70;
    renamed.gmail_message_id = Some("70".into());
    renamed.headers.message_id_hash = Some(digest(b"renamed-sender"));
    rename_sender(&mut renamed);
    folder.messages.insert(70, renamed);
    folder.live_uids.insert(70);
    let mut input = review(&state, store.keys(), Method::OneClick);
    let rows = report(
        &state,
        Provider::MailboxOrg,
        store.keys(),
        input.as_of,
        TRUST,
    )
    .unwrap()
    .rows;
    let list = |sender: &str| rows.iter().find(|r| r.sender == sender).unwrap();
    let (old, new) = (list("news@shop.example"), list("hello@shop.example"));
    assert_eq!(old.list_id, new.list_id);
    input.selections = [old, new]
        .map(|r| Selection {
            filing: None,
            subscription: r.id.clone(),
            method: Method::OneClick,
        })
        .into();
    let look = |input: &ReviewInput| {
        let actions = propose(&state, &store, input).unwrap().actions;
        conflicts(&actions.iter().map(|a| vec![a]).collect::<Vec<_>>(), |_| {
            false
        })
    };
    assert_eq!(look(&input), [(1, Reason::SameList)].into());
    input.selections[1].method = Method::Keep;
    assert_eq!(look(&input), [(0, Reason::Kept)].into());
    input.selections[0].method = Method::Keep;
    assert!(look(&input).is_empty());
}

#[test]
fn ambiguous_lists_receiving_targets_and_gmail_observations_do_not_broaden_selection() {
    let (_dir, store, mut state) = fixture();
    let f = state.census.folders.get_mut("INBOX").unwrap();
    f.messages
        .get_mut(&1)
        .unwrap()
        .headers
        .evidence
        .remove("list-id");
    f.messages.get_mut(&2).unwrap().headers.evidence.insert(
        "list-id".into(),
        vec!["<one.example>".into(), "<two.example>".into()],
    );
    let mut duplicate = f.messages[&3].clone();
    duplicate.uid = 70;
    duplicate.flags.insert("\\Seen".into());
    f.messages.insert(70, duplicate);
    f.live_uids.insert(70);
    let report = report(&state, Provider::Gmail, store.keys(), 1792886400, TRUST).unwrap();
    assert_eq!(
        report.rows.len(),
        3,
        "Absent, exact and ambiguous List-Id targets remain distinct"
    );
    let ambiguous = report
        .rows
        .iter()
        .find(|r| r.list_evidence == "ambiguous_no_from_fallback")
        .unwrap();
    assert!(!ambiguous.methods.contains(&Method::Mute));
    assert!(!ambiguous.methods.contains(&Method::OneClick));
    assert_ne!(
        ambiguous.suggestion.verdict,
        subscription_rules::Verdict::Suggested
    );
    let exact = report.rows.iter().find(|r| r.list_id.is_some()).unwrap();
    assert_eq!(exact.count_12_months, 4);
    assert_eq!(
        exact.read_share,
        Some(0.25),
        "Gmail duplicate observations union Seen instead of selecting the first unread copy"
    );
    let f = state.census.folders.get_mut("INBOX").unwrap();
    let m = f.messages.get_mut(&4).unwrap();
    m.headers.delivered_to.push(crate::census::Mailbox {
        address: "second@home.example.test".into(),
        display_name: None,
    });
    let report = super::report(
        &state,
        Provider::MailboxOrg,
        store.keys(),
        1792886400,
        TRUST,
    )
    .unwrap();
    let mixed = report.rows.iter().find(|r| r.recipient.is_empty()).unwrap();
    assert!(!mixed.methods.contains(&Method::OneClick));
    assert!(!mixed.methods.contains(&Method::LocalMail));
    assert!(!mixed.methods.contains(&Method::Mute));
}

/// Checks the payload of `id` and sends it, as a batch does.
fn carry_out(
    state: &mut AccountState,
    id: &str,
    plan: &ActionPlan,
    as_of: i64,
    delivery: &dyn Delivery,
) -> Result<Option<Event>, String> {
    let payload = payload(state, id, plan, as_of)?;
    super::carry_out(state, id, payload, delivery, &|| Ok(())).unwrap()
}

/// A delivery that no test expects to be asked.
struct Unused;
impl Delivery for Unused {
    fn post(&self, _: &str, _: delivery::Go<'_>) -> Result<one_click::Outcome, Reason> {
        panic!("nothing may be posted")
    }
    fn submit(
        &self,
        _: &safety::Mail,
        _: &[u8],
        _: delivery::Go<'_>,
    ) -> Result<crate::send::smtp::Outcome, Reason> {
        panic!("nothing may be sent")
    }
    fn open_draft(&self, _: &crate::send::handoff::Request) -> Result<(), String> {
        panic!("no draft may open")
    }
}

#[test]
fn a_sending_test_is_the_remedy_only_when_nothing_else_is_missing() {
    let (_dir, store, mut state) = fixture();
    state.setup.sending.clear();
    let refused = |state: &AccountState| {
        let rows = report(state, Provider::MailboxOrg, store.keys(), AS_OF, TRUST).unwrap();
        let input = review(state, store.keys(), Method::LocalMail);
        let keys = store.keys();
        let draft = plan(state, Provider::MailboxOrg, keys, &input, TRUST, &[]).unwrap();
        (rows.rows[0].needs_sender_proof, draft.set_aside[0].1)
    };
    assert_eq!(refused(&state), (true, Reason::SenderUnproven));
    let folder = state.census.folders.get_mut("INBOX").unwrap();
    for m in folder.messages.values_mut() {
        let lists = m.headers.evidence.get_mut("list-id").unwrap();
        lists.push("<other.shop.example>".into());
    }
    assert_eq!(refused(&state), (false, Reason::Unavailable));
}
/// Changes the unsubscribe links of every message.
fn relink(state: &mut AccountState, links: &str) {
    for m in state
        .census
        .folders
        .get_mut("INBOX")
        .unwrap()
        .messages
        .values_mut()
    {
        m.headers
            .evidence
            .insert("list-unsubscribe".into(), vec![links.into()]);
    }
}

#[test]
fn exact_effect_digest_rejects_changed_sender_recipient_and_mail_content() {
    let (_dir, store, mut state) = fixture();
    let input = review(&state, store.keys(), Method::LocalMail);
    let initial = state.clone();
    let p = propose(&state, &store, &input).unwrap();
    let ids = confirm(
        &mut state,
        &p,
        &p.receipt,
        CONFIRM,
        Some(MAIL_CONFIRM),
        1792886400,
    )
    .unwrap();
    let refused = |change: &dyn Fn(&mut AccountState)| {
        let mut changed = state.clone();
        change(&mut changed);
        carry_out(&mut changed, &ids[0], &p.actions[0], AS_OF, &Unused).unwrap_err()
    };
    assert_eq!(
        refused(&|s| s.unsubscribe.actions[0].recipient = "changed@home.example.test".into()),
        "Exact payload changed"
    );
    assert_eq!(
        refused(&|s| relink(
            s,
            "<mailto:other@shop.example?subject=changed&body=changed>"
        )),
        "Exact payload changed"
    );
    let mut changed_state = initial;
    changed_state
        .census
        .folders
        .get_mut("INBOX")
        .unwrap()
        .messages
        .get_mut(&1)
        .unwrap()
        .headers
        .from[0]
        .address = "changed@shop.example".into();
    let fresh = propose(&changed_state, &store, &input).unwrap();
    assert!(
        confirm(
            &mut changed_state,
            &fresh,
            &p.receipt,
            CONFIRM,
            Some(MAIL_CONFIRM),
            1792886400
        )
        .is_err()
    );
}

#[test]
fn mute_pin_conflicts_block_confirmation_and_from_fallback_excludes_unseen_lists() {
    let (_dir, store, mut state) = fixture();
    for m in state
        .census
        .folders
        .get_mut("INBOX")
        .unwrap()
        .messages
        .values_mut()
    {
        m.headers.evidence.remove("list-id");
    }
    let input = review(&state, store.keys(), Method::Mute);
    let p = propose(&state, &store, &input).unwrap();
    assert!(
        p.proof
            .as_ref()
            .unwrap()
            .artifact
            .executable()
            .contains("not exists \"list-id\"")
    );
    let mut proposed = state.clone();
    confirm(&mut proposed, &p, &p.receipt, CONFIRM, None, 1792886400).unwrap();
    let mut new_message = proposed.census.folders["INBOX"].messages[&1].clone();
    new_message.uid = 70;
    new_message.headers.message_id_hash = Some(digest(b"new-unseen-list"));
    new_message
        .headers
        .evidence
        .insert("list-id".into(), vec!["<unseen.shop.example>".into()]);
    let f = proposed.census.folders.get_mut("INBOX").unwrap();
    f.live_uids.insert(70);
    f.messages.insert(70, new_message);
    let proof = mute::proof(&proposed, Provider::MailboxOrg, 1792886400, true).unwrap();
    let future = proof
        .decisions
        .iter()
        .find(|d| d.message_id_hash.as_deref() == Some(&digest(b"new-unseen-list")))
        .unwrap();
    assert!(!future.mark_read);
    assert_eq!(future.destination.label(), "Personal/Newsletters");
    state
        .workspace
        .as_mut()
        .unwrap()
        .input
        .pins
        .push(crate::rules::proof::Pin {
            account: state.census.account.as_str().into(),
            message_id_hash: state.census.folders["INBOX"].messages[&1]
                .headers
                .message_id_hash
                .clone()
                .unwrap(),
            expected: crate::rules::proof::Destination::Inbox,
        });
    let p = propose(&state, &store, &input).unwrap();
    assert_eq!(p.proof.as_ref().unwrap().gate, "blocked");
    assert!(confirm(&mut state, &p, &p.receipt, CONFIRM, None, 1792886400).is_err());
    assert!(state.unsubscribe.mutes.is_empty());
}

mod live {
    use super::*;
    use crate::send::{
        handoff::Recorder,
        smtp::{
            Login, Outcome, Timeouts,
            tests::{DUMMY, Dummy, Fake, Mode},
        },
    };
    use std::{sync::atomic::AtomicUsize, time::Duration};

    fn live<'a>(backend: &'a Dummy, launcher: &'a Recorder) -> Live<'a> {
        Live {
            one_click: None,
            server: None,
            login: Login {
                user: "books@work.example.test",
                backend,
                reference: "account-password-ref",
            },
            timeouts: Timeouts {
                command: Duration::from_secs(5),
                final_reply: Duration::from_millis(500),
            },
            launcher,
        }
    }
    fn dummy() -> Dummy {
        Dummy(AtomicUsize::new(0))
    }

    fn confirmed(
        state: &mut AccountState,
        store: &EncryptedStore,
        method: Method,
    ) -> (String, ActionPlan) {
        let input = review(state, store.keys(), method);
        let mut p = propose(state, store, &input).unwrap();
        let ids = confirm(
            state,
            &p,
            &p.receipt.clone(),
            p.confirmation_action,
            p.local_mail_confirmation,
            AS_OF,
        )
        .unwrap();
        store.save_state(state).unwrap();
        (ids[0].clone(), p.actions.remove(0))
    }
    fn saved(store: &EncryptedStore, id: &str) -> Entry {
        store
            .load_state()
            .unwrap()
            .unsubscribe
            .record(id)
            .unwrap()
            .entry
    }

    #[test]
    fn one_click_posts_once_and_records_status_and_host_only() {
        use super::super::one_click::tests::{PUBLIC, fake, network};
        for (reply, delay, status, http) in [
            (
                "HTTP/1.1 200 OK\r\n\r\n",
                Duration::ZERO,
                Status::HttpObserved,
                Some(200),
            ),
            (
                "HTTP/1.1 302 Found\r\nLocation: https://10.0.0.1/\r\n\r\n",
                Duration::ZERO,
                Status::HttpObserved,
                Some(302),
            ),
            (
                "HTTP/1.1 200 OK\r\n\r\n",
                Duration::from_millis(1500),
                Status::Uncertain,
                None,
            ),
        ] {
            let (_dir, store, mut state) = fixture();
            let (id, plan) = confirmed(&mut state, &store, Method::OneClick);
            assert_eq!(
                saved(&store, &id).status,
                Status::Uncertain,
                "a saved intent reloads as uncertain"
            );
            let server = fake(reply, delay);
            let net = network(&[("shop.example", &[PUBLIC])], &[(PUBLIC, server.address)]);
            let (backend, launcher) = (dummy(), Recorder::default());
            let delivery = Live {
                one_click: Some((
                    &net,
                    server.identity.connector(),
                    Duration::from_millis(500),
                )),
                ..live(&backend, &launcher)
            };
            let mut changed = state.clone();
            relink(&mut changed, "<https://shop.example/remove?token=changed>");
            assert!(carry_out(&mut changed, &id, &plan, AS_OF, &delivery).is_err());
            carry_out(&mut state, &id, &plan, AS_OF, &delivery).unwrap();
            store.save_state(&mut state).unwrap();
            assert!(
                carry_out(&mut state, &id, &plan, AS_OF, &delivery).is_err(),
                "never repeated"
            );
            let entry = saved(&store, &id);
            assert_eq!(
                (entry.status, entry.http_status, entry.host.as_deref()),
                (status, http, Some("shop.example"))
            );
            assert_eq!(server.requests.lock().unwrap().len(), 1);
            let history =
                serde_json::to_string(&store.load_state().unwrap().unsubscribe.records()).unwrap();
            assert!(
                !history.contains("synthetic-private-token") && !history.contains("/remove"),
                "records leave out the full link"
            );
        }
        let (_dir, store, mut state) = fixture();
        let (id, plan) = confirmed(&mut state, &store, Method::OneClick);
        let net = network(&[("shop.example", &["10.1.2.3"])], &[]);
        let (backend, launcher) = (dummy(), Recorder::default());
        let tls = crate::fake_tls::identity("shop.example").connector();
        let delivery = Live {
            one_click: Some((&net, tls, Duration::from_secs(1))),
            ..live(&backend, &launcher)
        };
        carry_out(&mut state, &id, &plan, AS_OF, &delivery).unwrap();
        assert_eq!(first(&state).status, Status::NotSent);
    }

    #[test]
    fn local_unsubscribe_mail_goes_through_smtp_from_the_receiving_address() {
        for (mode, expected) in [
            (Mode::Accept, Status::Submitted),
            (Mode::DropAfterData, Status::Uncertain),
            (Mode::RcptReject, Status::NotSent),
        ] {
            let (_dir, store, mut state) = fixture();
            let (id, plan) = confirmed(&mut state, &store, Method::LocalMail);
            let fake = Fake::start(mode, true);
            let (backend, launcher) = (dummy(), Recorder::default());
            let delivery = Live {
                server: Some(fake.server(true)),
                ..live(&backend, &launcher)
            };
            carry_out(&mut state, &id, &plan, AS_OF, &delivery).unwrap();
            store.save_state(&mut state).unwrap();
            assert!(carry_out(&mut state, &id, &plan, AS_OF, &delivery).is_err());
            let seen = fake.finish();
            let entry = saved(&store, &id);
            assert_eq!(entry.status, expected, "{mode:?}");
            let last = store.load_state().unwrap().unsubscribe.record(&id).unwrap();
            let source = match mode {
                Mode::DropAfterData => Source::Mailroom,
                _ => Source::Provider,
            };
            assert_eq!(last.events.last().unwrap().source, source, "{mode:?}");
            if mode == Mode::Accept {
                assert_eq!(
                    entry.smtp,
                    Some(Outcome::Accepted {
                        code: 250,
                        enhanced: Some("2.0.0".into())
                    })
                );
                let bytes = seen.message.unwrap();
                assert_eq!(
                    crate::unsubscribe::digest(&bytes),
                    entry.payload_digest,
                    "the confirmed digest is the SHA-256 of exactly the submitted bytes"
                );
                let message = String::from_utf8(bytes).unwrap();
                assert!(message.starts_with(&format!(
                    "From: <{}>\r\nTo: <leave@shop.example>\r\nSubject: unsubscribe\r\n",
                    plan.recipient
                )));
                assert!(message.ends_with("\r\n\r\nsynthetic-mail-token\r\n"));
                assert!(
                    seen.commands
                        .contains(&format!("MAIL FROM:<{}>", plan.recipient))
                );
            }
            assert!(
                !serde_json::to_string(&store.load_state().unwrap())
                    .unwrap()
                    .contains(DUMMY)
            );
        }
    }

    #[test]
    fn only_a_refused_sender_ends_its_proof() {
        for (mode, may_send) in [
            (Mode::RcptReject553, true),
            (Mode::Reject, true),
            (Mode::SenderReject, false),
            (Mode::FinalSenderReject, false),
        ] {
            let (_dir, store, mut state) = fixture();
            let (id, plan) = confirmed(&mut state, &store, Method::LocalMail);
            let fake = Fake::start(mode, true);
            let (backend, launcher) = (dummy(), Recorder::default());
            let delivery = Live {
                server: Some(fake.server(true)),
                ..live(&backend, &launcher)
            };
            let org = Provider::MailboxOrg;
            // A new test of the same alias is on its way.
            let to_self = "mailto:books@work.example.test?subject=test";
            let test = safety::Mail::parse(to_self, &plan.recipient).unwrap();
            setup::begin_test(&mut state, org, &test, AS_OF);
            carry_out(&mut state, &id, &plan, AS_OF, &delivery).unwrap();
            fake.finish();
            let waiting_test = &state.setup.sending[&plan.recipient].waiting;
            assert_eq!(waiting_test.is_some(), may_send, "{mode:?}");
            assert_eq!(first(&state).status, Status::NotSent);
            assert_eq!(
                setup::may_send_from(&state, org, &plan.recipient),
                may_send,
                "{mode:?}"
            );
            let refused_at = state.setup.sending[&plan.recipient].refused_at;
            assert_eq!(
                refused_at.is_some_and(|at| at > AS_OF),
                !may_send,
                "the time of the answer, not of the review"
            );
        }
    }

    #[test]
    fn a_changed_review_time_changes_the_bytes_and_is_refused_before_sending() {
        let (_dir, store, mut state) = fixture();
        let (id, plan) = confirmed(&mut state, &store, Method::LocalMail);
        assert!(carry_out(&mut state, &id, &plan, AS_OF + 1, &Unused).is_err());
    }

    #[test]
    fn mailto_decoding_preserves_unicode_fields_and_stable_framing() {
        let mail = safety::Mail::parse(
            "mailto:leave@shop.example?subject=Gr%C3%BC%C3%9Fe&body=token%3Ddummy%26x%0D%0Asecond%0Athird",
            "alias@home.example.test",
        )
        .unwrap();
        let _: &zeroize::Zeroizing<String> = &mail.subject;
        let _: &zeroize::Zeroizing<String> = &mail.body;
        assert_eq!(mail.subject.as_str(), "Grüße");
        assert_eq!(mail.body.as_str(), "token=dummy&x\r\nsecond\nthird");
        assert_eq!(
            mail.digest(),
            digest("[\"leave@shop.example\",\"alias@home.example.test\",\"Grüße\",\"token=dummy&x\\r\\nsecond\\nthird\"]".as_bytes())
        );
        let message = mail.message(1792886400).unwrap();
        let text = std::str::from_utf8(&message).unwrap();
        assert!(text.contains("\r\nSubject: =?UTF-8?B?R3LDvMOfZQ==?=\r\n"));
        assert!(text.ends_with("\r\n\r\ntoken=dummy&x\r\nsecond\r\nthird\r\n"));
    }

    #[test]
    fn malformed_mailto_text_is_refused_after_valid_token_bytes() {
        for query in [
            "subject=dummy%FF",
            "body=dummy%FF",
            "body=dummy%0",
            "body=dummy%GG",
            "subject=dummy&body=dummy%FF",
            "subject=dummy&subject=other",
        ] {
            assert!(
                safety::Mail::parse(
                    &format!("mailto:leave@shop.example?{query}"),
                    "alias@home.example.test",
                )
                .is_err()
            );
        }
    }

    #[test]
    fn a_fragment_in_a_mailto_link_is_refused() {
        assert!(
            safety::Mail::parse(
                "mailto:leave@shop.example?subject=a#b",
                "alias@home.example.test"
            )
            .is_err()
        );
        assert!(
            safety::Mail::parse(
                "mailto:leave@shop.example?subject=a%23b",
                "alias@home.example.test"
            )
            .is_ok()
        );
    }

    #[test]
    fn mailto_handoff_composes_in_mail_from_the_receiving_address() {
        let (_dir, store, mut state) = fixture();
        let (id, plan) = confirmed(&mut state, &store, Method::MailAppPreparation);
        assert_eq!(saved(&store, &id).status, Status::Prepared);
        let (backend, recorder) = (dummy(), Recorder::default());
        let delivery = live(&backend, &recorder);
        let mut changed = state.clone();
        relink(&mut changed, "<mailto:other@shop.example>");
        assert!(carry_out(&mut changed, &id, &plan, AS_OF, &delivery).is_err());
        carry_out(&mut state, &id, &plan, AS_OF, &delivery).unwrap();
        store.save_state(&mut state).unwrap();
        assert_eq!(saved(&store, &id).status, Status::HandedOff);
        let launched = recorder.0.lock().unwrap();
        assert_eq!(launched.len(), 1);
        let crate::send::handoff::Request::ComposeInMail {
            to,
            from,
            subject,
            body,
        } = &launched[0];
        assert_eq!(
            (to.as_str(), from.as_str(), subject.as_str(), body.as_str()),
            (
                "leave@shop.example",
                plan.recipient.as_str(),
                "unsubscribe",
                "synthetic-mail-token"
            ),
            "Mail gets the confirmed fields from the confirmed sender, not the raw link"
        );
    }
}

#[test]
fn a_list_is_suggested_again_only_for_mail_after_its_rule_is_gone() {
    use subscription_rules::{Cause, Verdict};
    let judge = |state: &AccountState, store: &EncryptedStore, trust| {
        let report = report(state, Provider::MailboxOrg, store.keys(), AS_OF, trust);
        let suggestion = report.unwrap().rows.remove(0).suggestion;
        (suggestion.verdict, suggestion.count)
    };
    let left_out = Verdict::LeftOut(Cause::Rule);
    for access in [filing::Access::MadeUp, filing::Access::User] {
        let (_dir, store, mut state) = fixture();
        let trust = Trust {
            filing: access,
            ..TRUST
        };
        let approve = |state: &mut AccountState, method, choice| {
            let mut input = review(state, store.keys(), method);
            input.selections[0].filing = choice;
            let provider = Provider::MailboxOrg;
            let plan = preview(state, provider, store.keys(), &input, trust, &[]).unwrap();
            let action = plan.confirmation_action;
            confirm(state, &plan, &plan.receipt, action, None, AS_OF).unwrap();
            plan.actions[0].filing.clone().unwrap()
        };
        let choice = filing::Choice {
            destination: "Newsletters".into(),
            create: true,
            exception: false,
        };
        let filed = approve(&mut state, Method::File, Some(choice));
        if access == filing::Access::User {
            filing::record(&mut state, &filed.id, AS_OF).unwrap();
        } else {
            filing::make_up(&mut state, &filed, AS_OF);
        }
        approve(&mut state, Method::StopFiling, None);
        // The stop is approved, and the rule is still there.
        assert_eq!(judge(&state, &store, trust).0, left_out, "{access:?}");
        if access == filing::Access::User {
            filing::record(&mut state, &filed.id, AS_OF).unwrap();
            let after = (Verdict::NotSuggested, 0);
            assert_eq!(judge(&state, &store, trust), after);
            filing::forget(&mut state, &filed.id).unwrap();
            assert_eq!(judge(&state, &store, trust), after);
        }
    }
}

#[test]
fn an_approval_covers_a_new_folder_only_when_the_review_showed_it() {
    use super::filing::{FilingPlan, PlanStep, approved, approved_digest};
    let plan = |create_folder| FilingPlan {
        id: "user.file.offers".into(),
        step: PlanStep::Activate,
        choice: None,
        rule: None,
        installed: None,
        create_folder,
        may_act_first: vec![],
        replaces_mute: false,
        next_mail: None,
        guide: None,
        existing: None,
    };
    let (creates, uses) = (plan(true), plan(false));
    assert!(approved(&uses, &approved_digest(&creates)));
    assert!(!approved(&creates, &approved_digest(&uses)));
}

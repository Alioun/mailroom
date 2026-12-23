use super::*;
use crate::census::folder_provisioning::ExactName;
use serde_json::json;

impl Part {
    /// Splits the pending Undo into one STORE for each message.
    pub(crate) fn undo_one_by_one(&mut self) {
        let batches = &mut self.undo.as_mut().unwrap().batches;
        for whole in std::mem::take(batches) {
            let whole = whole.intent();
            for message in whole.messages.clone() {
                let one = Intent {
                    messages: [message].into(),
                    ..whole.clone()
                };
                batches.push(Batch::new(one).unwrap());
            }
        }
    }
}

fn uid(n: u32) -> Uid {
    serde_json::from_value(json!(n)).unwrap()
}
fn uids(uids: &[u32]) -> BTreeSet<Uid> {
    uids.iter().map(|n| uid(*n)).collect()
}
fn modseq(n: u64) -> ModSeq {
    serde_json::from_value(json!(n.to_string())).unwrap()
}
fn version(n: u32, read: bool, seq: Option<u64>) -> Version {
    Version {
        metadata: Metadata {
            message_id_hash: format!("hash-{n}"),
            size: 10,
            internal_date: "01-May-2024 00:00:00 +0000".into(),
            flags: read.then(|| SEEN.to_owned()).into_iter().collect(),
        },
        gmail: None,
        modseq: seq.map(modseq),
    }
}
fn mailbox() -> MailboxIdentity {
    MailboxIdentity {
        name: ExactName {
            wire: "Archive".into(),
            decoded: "Archive".into(),
        },
        uidvalidity: serde_json::from_value(json!(7)).unwrap(),
    }
}
fn observed(messages: impl IntoIterator<Item = (u32, bool, u64)>) -> Observed {
    Observed {
        identity: mailbox(),
        highest: Some(modseq(100)),
        messages: messages
            .into_iter()
            .map(|(n, read, seq)| (uid(n), version(n, read, Some(seq))))
            .collect(),
    }
}
fn batch(uids: &[u32]) -> Batch {
    Batch::new(Intent {
        goal: Goal::Read,
        conditional: true,
        mailbox: mailbox(),
        messages: uids
            .iter()
            .map(|n| (uid(*n), version(*n, false, None)))
            .collect(),
    })
    .unwrap()
}
fn updated(messages: &[(u32, u64)]) -> BTreeMap<Uid, ModSeq> {
    messages
        .iter()
        .map(|(n, seq)| (uid(*n), modseq(*seq)))
        .collect()
}

#[test]
fn one_store_names_only_the_unchanged_messages_and_the_highest_mod_sequence() {
    let mut batch = batch(&[1, 2, 3, 4]);
    // Message 3 was read meanwhile and message 4 is gone.
    batch
        .prepare(observed([(1, false, 20), (2, false, 35), (3, true, 90)]))
        .unwrap();
    assert_eq!(
        batch.command().unwrap(),
        r"UID STORE 1,2 (UNCHANGEDSINCE 35) +FLAGS (\Seen)"
    );
    assert_eq!(batch.marks()[&uid(3)], Mark::AlreadySet);
    assert_eq!(batch.marks()[&uid(4)], Mark::Changed);
}

/// The look takes several FETCH commands. After the first one another client
/// starred message 1, then edited message 2 and took that back.
#[test]
fn a_message_that_changed_during_the_look_is_left_out_of_the_store() {
    let mut batch = batch(&[1, 2, 3]);
    let during = observed([(1, false, 20), (2, false, 102), (3, false, 100)]);
    batch.prepare(during).unwrap();
    assert_eq!(
        batch.command().unwrap(),
        r"UID STORE 1,3 (UNCHANGEDSINCE 100) +FLAGS (\Seen)"
    );
    assert_eq!(batch.marks()[&uid(2)], Mark::Changed);
}

#[test]
fn only_a_message_with_the_mod_sequence_of_the_store_can_be_undone() {
    let mut batch = batch(&[1, 2, 3]);
    batch
        .prepare(observed([(1, false, 1), (2, false, 2), (3, false, 3)]))
        .unwrap();
    let reply = Reply::tagged(
        TaggedStatus::Ok,
        Some("[MODIFIED 3]"),
        &uids(&[1, 2, 3]),
        updated(&[(1, 10), (2, 11)]),
    );
    batch.answer(reply).unwrap();
    // Someone edited message 2 between the STORE and the look after it.
    batch
        .observe(observed([(1, true, 10), (2, true, 12), (3, true, 9)]))
        .unwrap();
    assert_eq!(batch.marks()[&uid(3)], Mark::Changed);
    assert_eq!(batch.proven().into_keys().collect::<Vec<_>>(), [uid(1)]);
}

#[test]
fn a_server_may_spell_the_seen_flag_in_any_case() {
    let mut batch = batch(&[1, 2]);
    let shouted = |messages| {
        let mut found = observed(messages);
        for m in found.messages.values_mut() {
            if m.metadata.flags.remove(SEEN) {
                m.metadata.flags.insert(r"\SEEN".into());
            }
        }
        found
    };
    batch
        .prepare(shouted([(1, false, 1), (2, true, 2)]))
        .unwrap();
    let (targets, updated) = (uids(&[1]), updated(&[(1, 10)]));
    let reply = Reply::tagged(TaggedStatus::Ok, None, &targets, updated);
    batch.answer(reply).unwrap();
    batch
        .observe(shouted([(1, true, 10), (2, true, 2)]))
        .unwrap();
    assert_eq!(batch.marks()[&uid(2)], Mark::AlreadySet);
    assert_eq!(batch.proven().into_keys().collect::<Vec<_>>(), [uid(1)]);
}

#[test]
fn only_a_readable_modified_list_of_the_stored_messages_is_an_answer() {
    let targets = uids(&[4, 5, 6]);
    let reply = |code| Reply::tagged(TaggedStatus::Ok, Some(code), &targets, BTreeMap::new());
    for (code, refused) in [("[Modified 4]", &[4][..]), ("[MODIFIED 4:6]", &[4, 5, 6])] {
        let expected = uids(refused);
        assert!(matches!(reply(code), Reply::Tagged { modified, .. } if modified == expected));
    }
    for unreadable in [
        "[MODIFIED 4:x]",
        "[MODIFIED 4",
        "[MODIFIED]",
        "[MODIFIED 7]",
    ] {
        assert_eq!(reply(unreadable), Reply::Lost, "{unreadable}");
    }
}

#[test]
fn a_saved_batch_loads_only_when_its_steps_fit_together() {
    let mut batch = batch(&[1]);
    batch.prepare(observed([(1, false, 5)])).unwrap();
    batch
        .answer(Reply::tagged(
            TaggedStatus::Ok,
            None,
            &uids(&[1]),
            updated(&[(1, 6)]),
        ))
        .unwrap();
    batch.observe(observed([(1, true, 6)])).unwrap();
    let saved = json!(batch);
    assert_eq!(
        serde_json::from_value::<Batch>(saved.clone()).unwrap(),
        batch
    );
    let mut no_look = saved.clone();
    no_look.as_object_mut().unwrap().remove("before");
    let mut other_mailbox = saved.clone();
    other_mailbox["after"]["identity"]["uidvalidity"] = json!(8);
    let mut foreign = saved;
    foreign["reply"]["updated"] = json!({"9": "6"});
    for broken in [no_look, other_mailbox, foreign] {
        assert!(serde_json::from_value::<Batch>(broken).is_err());
    }
}

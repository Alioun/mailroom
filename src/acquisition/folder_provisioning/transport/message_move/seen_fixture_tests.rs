//! How both backlog fakes answer a `UID STORE` of `\Seen`.
//!
//! `seen-mode` works once: `lost` stores and hangs up, `lost_before` hangs up
//! without storing, `refuse` answers NO, and `silent` leaves the untagged
//! FETCH out. `seen-race` works once too: another client stars the first
//! message right `before` or `after` the STORE. With `look` it does so during
//! the FETCH before it, and edits the last message there and back again right
//! before that one is read. Every command is written to `seen-wire.log`.
//! While `nomodseq` exists, no mailbox keeps mod-sequences.
use super::*;

pub(in crate::acquisition::folder_provisioning::transport) fn admitted(command: &str) -> bool {
    command.starts_with("UID STORE ") && command.ends_with("FLAGS (\\Seen)")
}
fn once(root: &Path, name: &str) -> String {
    let value = std::fs::read_to_string(root.join(name)).unwrap_or_default();
    let _ = std::fs::remove_file(root.join(name));
    value
}
fn flags<'a>(state: &'a mut AccountState, folder: &str, uid: u32) -> &'a mut BTreeSet<String> {
    let folder = state.census.folders.get_mut(folder).unwrap();
    &mut folder.messages.get_mut(&uid).unwrap().flags
}
/// Runs the `look` race on the answer to a FETCH and says whether it did.
pub(in crate::acquisition::folder_provisioning::transport) fn during_look(
    root: &Path,
    store: &EncryptedStore,
    state: &mut AccountState,
    selected: &str,
    uids: &[u32],
    reply: &mut String,
) -> bool {
    if std::fs::read_to_string(root.join("seen-race")).unwrap_or_default() != "look" {
        return false;
    }
    once(root, "seen-race");
    let (first, last) = (uids[0], *uids.last().unwrap());
    flags(state, selected, first).insert("\\Flagged".into());
    modseqs::sync(root, store, state, true);
    flags(state, selected, last).insert("$edited".into());
    modseqs::sync(root, store, state, true);
    flags(state, selected, last).remove("$edited");
    modseqs::sync(root, store, state, true);
    let row = reply.rfind("MODSEQ (").unwrap();
    let end = row + reply[row..].find(')').unwrap();
    let edited = format!("MODSEQ ({}", modseqs::of(root, selected, last));
    reply.replace_range(row..end, &edited);
    true
}
/// Rewrites the answers that need mod-sequences while `nomodseq` exists.
pub(in crate::acquisition::folder_provisioning::transport) fn without_modseqs(
    root: &Path,
    tag: &str,
    command: &str,
    reply: &mut String,
) {
    if !root.join("nomodseq").exists() {
        return;
    }
    if command.contains(" MODSEQ") {
        *reply = format!("{tag} BAD This mailbox keeps no mod-sequences\r\n");
    } else if let Some(at) = reply.find("[HIGHESTMODSEQ ") {
        let end = at + reply[at..].find(']').unwrap() + 1;
        reply.replace_range(at..end, "[NOMODSEQ]");
    }
}
/// None when the server hangs up before it answers.
pub(in crate::acquisition::folder_provisioning::transport) fn handle(
    root: &Path,
    store: &EncryptedStore,
    state: &mut AccountState,
    selected: &str,
    tag: &str,
    command: &str,
    condstore: bool,
) -> Option<String> {
    let (set, rest) = command[10..].split_once(' ').unwrap();
    let (since, sign) = match rest.strip_prefix("(UNCHANGEDSINCE ") {
        Some(rest) => {
            let (since, rest) = rest.split_once(") ").unwrap();
            (Some(since.parse::<u64>().unwrap()), rest)
        }
        None => (None, rest),
    };
    let mut log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join("seen-wire.log"))
        .unwrap();
    writeln!(log, "{command}").unwrap();
    if since.is_some() && !condstore {
        return Some(format!("{tag} BAD CONDSTORE is not advertised\r\n"));
    }
    let (mode, race) = (once(root, "seen-mode"), once(root, "seen-race"));
    let star = |state: &mut AccountState, uid: &u32| {
        flags(state, selected, *uid).insert("\\Flagged".into());
    };
    let live = &state.census.folders[selected].live_uids;
    let uids = crate::acquisition::fixture_peer::uid_set(set, live).unwrap();
    let sync = |state: &mut AccountState| {
        if condstore {
            modseqs::sync(root, store, state, true);
        }
    };
    if race == "before" {
        star(state, &uids[0]);
        sync(state);
    }
    if mode == "lost_before" {
        return None;
    }
    if mode == "refuse" {
        return Some(format!("{tag} NO refused\r\n"));
    }
    let of = |uid: u32| modseqs::of(root, selected, uid);
    let (modified, stored): (Vec<u32>, Vec<u32>) = uids
        .into_iter()
        .partition(|uid| since.is_some_and(|since| of(*uid) > since));
    for uid in &stored {
        let folder = state.census.folders.get_mut(selected).unwrap();
        let flags = &mut folder.messages.get_mut(uid).unwrap().flags;
        if sign.starts_with('+') {
            flags.insert("\\Seen".into());
        } else {
            flags.remove("\\Seen");
        }
    }
    sync(state);
    let mut reply = String::new();
    for uid in stored.iter().filter(|_| mode != "silent") {
        let flags = &state.census.folders[selected].messages[uid].flags;
        let flags = flags.iter().cloned().collect::<Vec<_>>().join(" ");
        let modseq = if condstore {
            format!(" MODSEQ ({})", of(*uid))
        } else {
            String::new()
        };
        reply.push_str(&format!(
            "* 1 FETCH (UID {uid} FLAGS ({flags}){modseq})\r\n"
        ));
    }
    if race == "after" {
        star(state, &stored[0]);
        sync(state);
    }
    let modified: Vec<_> = modified.iter().map(u32::to_string).collect();
    let code = if modified.is_empty() {
        String::new()
    } else {
        format!("[MODIFIED {}] ", modified.join(","))
    };
    reply.push_str(&format!("{tag} OK {code}stored\r\n"));
    (mode != "lost").then_some(reply)
}

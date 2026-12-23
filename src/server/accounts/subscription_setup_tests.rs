//! The setup routes, end to end against the loopback fakes of `wiring_tests`.
use super::wiring_tests::*;
use super::*;
use crate::{
    acquisition::{Cancellation, KeySlot},
    send::smtp::tests::{Fake as Smtp, Mode},
    unsubscribe::{
        one_click::tests as https,
        setup::{
            self,
            tests::{AliasProvider, KEY},
        },
    },
};
use std::time::Duration;

const ALIAS: &str = "alias@home.example.test";

async fn setup(
    app: &Arc<AppState>,
    f: &Fixture,
    command: serde_json::Value,
) -> (StatusCode, serde_json::Value) {
    let (status, view) = post(
        app,
        "subscription-setup",
        json!({"account": f.account.id, "command": command}),
    )
    .await;
    assert!(!view.to_string().contains(KEY), "a key in the response");
    (status, view)
}
fn send_test(preview: &serde_json::Value) -> serde_json::Value {
    let [alias, code, at, receipt] = ["alias", "code", "at", "receipt"].map(|k| &preview[k]);
    json!({"action":"send_test","alias":alias,"code":code,"at":at,"receipt":receipt})
}
fn alias<'a>(view: &'a serde_json::Value, address: &str) -> &'a serde_json::Value {
    let mut aliases = view["setup"]["aliases"].as_array().unwrap().iter();
    aliases.find(|a| a["address"] == address).unwrap()
}
/// The fixture account without the proofs the other wiring tests rely on.
fn untested() -> Fixture {
    let f = fixture(true);
    let store = f.repo.store(&f.account).unwrap();
    let mut saved = store.load_state().unwrap();
    saved.setup = Default::default();
    store.save_state(&mut saved).unwrap();
    drop(store);
    f
}
fn no_file_holds(root: &std::path::Path, needle: &[u8]) {
    for entry in std::fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            no_file_holds(&path, needle);
        } else {
            let bytes = std::fs::read(&path).unwrap();
            assert!(!bytes.windows(needle.len()).any(|w| w == needle));
        }
    }
}

#[tokio::test]
async fn a_confirmed_test_message_makes_the_alias_a_sender_once_it_arrives() {
    let f = untested();
    let web = https::fake("HTTP/1.1 202 Accepted\r\n\r\n", Duration::ZERO);
    let smtp = Smtp::start(Mode::Accept, true);
    let wired = app(&f, endpoints(Some(&smtp), &web));
    let offers_mail = async || {
        let (_, page) = unsubscribe(&wired, &f, json!({"action":"open","as_of":AS_OF})).await;
        methods(subscription(&page, ALIAS, "<offers.shop.example>")).contains(&"local_mail")
    };
    assert!(!offers_mail().await, "no email before a test succeeded");

    let (status, preview) = setup(&wired, &f, json!({"action":"preview_test","alias":ALIAS})).await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert_eq!(
        (&preview["alias"], &preview["to"]),
        (&json!(ALIAS), &json!(LOGIN))
    );
    let shown = preview["confirmation"]["display"].as_str().unwrap();
    for part in [ALIAS, LOGIN, preview["subject"].as_str().unwrap()] {
        assert!(shown.contains(part), "{shown}");
    }
    let send = send_test(&preview);
    let mut unseen = send.clone();
    unseen["receipt"] = json!("a".repeat(64));
    let (status, _) = setup(&wired, &f, unseen).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, view) = setup(&wired, &f, send.clone()).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["test"], "sent");
    assert_eq!(alias(&view, ALIAS)["sending"]["state"], "unknown");
    let seen = smtp.finish();
    assert!(seen.commands.contains(&format!("MAIL FROM:<{ALIAS}>")));
    assert!(seen.commands.contains(&format!("RCPT TO:<{LOGIN}>")));
    let (status, _) = setup(&wired, &f, send).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "sent once");
    assert!(!offers_mail().await, "accepted is not arrived");

    acquisition::synthetic::scan(&f.repo, &f.account.id, Cancellation::default(), |_| {}).unwrap();
    assert!(offers_mail().await);
    let (_, view) = setup(&wired, &f, json!({"action":"open"})).await;
    let sending = &alias(&view, ALIAS)["sending"];
    assert_eq!(
        (&sending["state"], &sending["proved_at"]),
        (&json!("ready"), &preview["at"])
    );
    files_secret_free(f.root.path());
}

/// Approves like the browser does, after live writes were turned off.
struct DisarmFirst(std::sync::Weak<AppState>);
impl crate::confirmation::Backend for DisarmFirst {
    fn available(&self) -> Result<(), String> {
        Ok(())
    }
    fn synthetic(&self) -> bool {
        false
    }
    fn exchange(&mut self, request: &[u8], challenge: &[u8; 32]) -> Result<Vec<u8>, String> {
        self.0.upgrade().unwrap().accounts.set_live_writes(false);
        crate::confirmation::BrowserBackend.exchange(request, challenge)
    }
}

#[tokio::test]
async fn a_test_message_needs_the_live_writes_it_was_reviewed_under() {
    let f = untested();
    let web = https::fake("HTTP/1.1 202 Accepted\r\n\r\n", Duration::ZERO);
    let smtp = Smtp::start(Mode::Accept, true);
    let wired = app(&f, endpoints(Some(&smtp), &web));
    let preview = async || {
        let command = json!({"action":"preview_test","alias":ALIAS});
        let (status, preview) = setup(&wired, &f, command).await;
        assert_eq!(status, StatusCode::OK, "{preview}");
        preview
    };
    let refused = async |preview| {
        let (status, _) = setup(&wired, &f, send_test(&preview)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        let (_, view) = setup(&wired, &f, json!({"action":"open"})).await;
        assert_eq!(alias(&view, ALIAS)["sending"]["waiting_since"], json!(null));
    };

    let while_off = preview().await;
    wired.accounts.set_live_writes(true);
    refused(while_off).await;
    let earlier_session = preview().await;
    wired.accounts.set_live_writes(false);
    wired.accounts.set_live_writes(true);
    refused(earlier_session).await;

    let current = preview().await;
    let disarm = DisarmFirst(Arc::downgrade(&wired));
    *wired.accounts.confirmations.lock().unwrap() =
        crate::confirmation::Boundary::with_backend(Box::new(disarm));
    refused(current).await;
    let current = preview().await;
    refused(current).await;
    assert!(!wired.accounts.live_writes());
    assert!(smtp.seen.lock().unwrap().commands.is_empty());
}

#[test]
fn a_test_message_is_not_started_when_permission_ends_while_it_is_saved() {
    let f = untested();
    let store = f.repo.store(&f.account).unwrap();
    let mut saved = store.load_state().unwrap();
    let mail = setup::test_mail(&saved, ALIAS, &setup::test_code()).unwrap();
    let mut answers = [true, false].into_iter();
    let test = (f.account.provider, &mail, AS_OF);
    let refused = subscription_setup::save_test(&store, &mut saved, test, || {
        answers.next().expect("asked before and after saving")
    });
    assert!(refused.is_err());
    assert_eq!(answers.next(), None);
    for state in [saved, store.load_state().unwrap()] {
        assert!(state.setup.sending.is_empty(), "no test waits for its mail");
    }
}

#[tokio::test]
async fn an_alias_provider_key_is_kept_apart_and_deleted_while_the_records_stay() {
    const RELAYED: &str = "shop@alias.example.test";
    let f = untested();
    let web = https::fake("HTTP/1.1 202 Accepted\r\n\r\n", Duration::ZERO);
    let provider = AliasProvider::start(&[(RELAYED, LOGIN)]);
    let mut fake = endpoints(None, &web);
    fake.network = provider.network();
    fake.tls = provider.identity.connector();
    let wired = app(&f, fake);
    let stored = || {
        let slots = KeySlot::ALL.into_iter();
        slots
            .filter(|slot| f.repo.alias_key(&f.account, *slot).is_ok())
            .count()
    };

    let connect = |key: &str| json!({"action":"connect_alias_provider","key":key});
    let (status, refused) = setup(&wired, &f, connect("wrong-key")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused["code"], "alias_key_refused");
    assert_eq!(stored(), 0, "a refused key is not kept");

    let (status, view) = setup(&wired, &f, connect(KEY)).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(stored(), 1);
    assert_eq!(view["setup"]["needs"]["alias_provider"]["state"], "ready");
    assert_eq!(alias(&view, RELAYED)["forwarding"]["changed"], false);

    provider.aliases.lock().unwrap()[0].1 = "second@example.test";
    let check = json!({"action":"check_alias_provider"});
    let (_, view) = setup(&wired, &f, check.clone()).await;
    let forwarding = &alias(&view, RELAYED)["forwarding"];
    assert_eq!(forwarding["changed"], true);
    assert_eq!(forwarding["records"][0]["forwards_to"], json!([LOGIN]));
    assert_eq!(
        forwarding["records"][1]["forwards_to"],
        json!(["second@example.test"])
    );

    // A key that is gone or refused leaves the records as they are.
    f.repo.delete_alias_keys_except(&f.account, None).unwrap();
    let (_, view) = setup(&wired, &f, check).await;
    assert_eq!(view["setup"]["needs"]["alias_provider"]["state"], "expired");
    let (_, view) = setup(&wired, &f, connect(KEY)).await;
    assert_eq!(view["setup"]["needs"]["alias_provider"]["state"], "ready");
    // A connect that stopped before saving leaves a second key and the old connection.
    let used = f.repo.store(&f.account).unwrap().load_state().unwrap();
    let used = used.setup.alias_provider.unwrap().key;
    let unsaved = SecretValue::new(b"unsaved-key".to_vec());
    f.repo
        .save_alias_key(&f.account, Some(used), &unsaved)
        .unwrap();
    assert_eq!(stored(), 2);
    let (_, view) = setup(&wired, &f, json!({"action":"check_alias_provider"})).await;
    assert_eq!(view["setup"]["needs"]["alias_provider"]["state"], "ready");
    assert_eq!(stored(), 1);
    // A new key takes the free place, and the old one goes.
    setup(&wired, &f, connect(KEY)).await;
    assert!(f.repo.alias_key(&f.account, used).is_err());
    assert_eq!(stored(), 1);
    // A disconnect that cannot be saved keeps the key that the state still names.
    let disconnect = json!({"action":"disconnect_alias_provider"});
    let state_file = f.repo.store(&f.account).unwrap().path();
    let writable = std::fs::metadata(&state_file).unwrap().permissions();
    let mut locked = writable.clone();
    locked.set_readonly(true);
    std::fs::set_permissions(&state_file, locked).unwrap();
    let (status, _) = setup(&wired, &f, disconnect.clone()).await;
    std::fs::set_permissions(&state_file, writable).unwrap();
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(stored(), 1);
    let (_, view) = setup(&wired, &f, disconnect).await;
    assert_eq!(stored(), 0);
    assert_eq!(
        view["setup"]["needs"]["alias_provider"]["state"],
        "not_set_up"
    );
    let forwarding = &alias(&view, RELAYED)["forwarding"];
    assert_eq!(forwarding["records"].as_array().unwrap().len(), 2);
    assert_eq!(forwarding["current"], false);
    no_file_holds(f.root.path(), KEY.as_bytes());

    // Forgetting the account deletes the key with the password.
    setup(&wired, &f, connect(KEY)).await;
    assert_eq!(stored(), 1);
    let mailboxes = f.root.path().join("mailboxes");
    let preview = f.repo.forget_preview(&f.account.id, &mailboxes).unwrap();
    f.repo
        .forget(&f.account.id, &mailboxes, &preview, true)
        .unwrap();
    assert_eq!(stored(), 0);
}

#[tokio::test]
async fn a_scan_that_finds_a_rewritten_sender_stops_the_next_unsubscribe_email() {
    let f = fixture(true);
    let web = https::fake("HTTP/1.1 202 Accepted\r\n\r\n", Duration::ZERO);
    let wired = app(&f, endpoints(None, &web));
    let (_, page) = unsubscribe(&wired, &f, json!({"action":"open","as_of":AS_OF})).await;
    let list = subscription(&page, ALIAS, "<offers.shop.example>");
    assert!(methods(list).contains(&"local_mail"), "an earlier test");
    let input = json!({
        "as_of": AS_OF,
        "selections": [
            {"account": f.account.id, "subscription": list["id"], "method": "local_mail"}
        ],
        "folders": {"personal": "Muted", "business": "Quiet"},
    });
    let preview = async || {
        let command = json!({"action":"preview","input":input});
        unsubscribe(&wired, &f, command).await
    };

    let store = f.repo.store(&f.account).unwrap();
    let mut saved = store.load_state().unwrap();
    let sent_at = saved.census.acquisition.latest.as_ref().unwrap().started_at;
    let mail = setup::test_mail(&saved, ALIAS, &setup::test_code()).unwrap();
    setup::begin_test(&mut saved, Provider::MailboxOrg, &mail, sent_at);
    store.save_state(&mut saved).unwrap();
    drop(store);
    let (status, view) = preview().await;
    assert_eq!(status, StatusCode::OK, "{view}");

    // The scan reads the new test message, which the server sent from the login.
    let store = f.repo.store(&f.account).unwrap();
    let mut census = store.load().unwrap();
    let inbox = census.folders.get_mut("INBOX").unwrap();
    let mut other_mail = inbox.messages.values_mut();
    let arrived = other_mail
        .find(|m| !m.headers.evidence.contains_key("list-unsubscribe"))
        .unwrap();
    let message_id = mail.message_id(sent_at).unwrap();
    arrived.headers.message_id_hash = Some(crate::unsubscribe::digest(message_id.as_bytes()));
    arrived.headers.from[0].address = LOGIN.into();
    store.save(&census).unwrap();
    drop(store);
    let (status, view) = preview().await;
    assert_ne!(status, StatusCode::OK, "{view}");
}

#[tokio::test]
async fn a_rule_change_at_the_provider_needs_a_new_check_before_filing_is_ready() {
    let root = tempfile::tempdir().unwrap();
    let mut f = fixture(true);
    let fake = acquisition::SieveFake::start("normal", Some(root.path().join("mode")));
    Arc::get_mut(&mut f.repo)
        .unwrap()
        .install_sieve_fixture(&fake);
    let web = https::fake("HTTP/1.1 202 Accepted\r\n\r\n", Duration::ZERO);
    let wired = app(&f, endpoints(None, &web));
    let filing = async || {
        let (_, view) = setup(&wired, &f, json!({"action":"open"})).await;
        view["setup"]["needs"]["filing"]["state"].clone()
    };
    assert_eq!(filing().await, "not_set_up");
    let check = || {
        f.repo
            .discover_sieve(&f.account.id, Cancellation::default())
    };
    check().unwrap();
    assert_eq!(filing().await, "ready");

    let store = f.repo.store(&f.account).unwrap();
    let mut saved = store.load_state().unwrap();
    saved.sieve.invalidated_by_write = Some("a".repeat(64));
    store.save_state(&mut saved).unwrap();
    drop(store);
    assert_eq!(filing().await, "unknown");
    check().unwrap();
    assert_eq!(filing().await, "ready");
}

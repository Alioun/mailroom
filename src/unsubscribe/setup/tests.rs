use super::*;
use crate::{
    acquisition::SecretValue,
    fake_tls,
    unsubscribe::one_click::tests::{Fixture, PUBLIC, network},
};
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpListener},
    sync::{Arc, Mutex},
    time::Duration,
};

/// Records that mail sent from `aliases` arrived, as a finished test would.
pub(crate) fn prove(state: &mut AccountState, provider: Provider, aliases: &[&str]) {
    for alias in aliases {
        let proof = Sending {
            login: own_login(state).into(),
            server: server(provider),
            waiting: None,
            proved_at: Some(1),
            refused_at: None,
        };
        state.setup.sending.insert(alias.to_string(), proof);
    }
}

pub(crate) const KEY: &str = "invented-alias-key";
const HOST: &str = "app.simplelogin.io";

/// A SimpleLogin that answers `KEY` with one page of `aliases`, and any other key
/// with 401. Each alias comes with its mailboxes, separated by spaces.
pub(crate) struct AliasProvider {
    pub(crate) address: SocketAddr,
    pub(crate) identity: fake_tls::Identity,
    pub(crate) aliases: Arc<Mutex<Vec<(&'static str, &'static str)>>>,
    pub(crate) requests: Arc<Mutex<Vec<String>>>,
}
impl AliasProvider {
    pub(crate) fn start(aliases: &[(&'static str, &'static str)]) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let provider = Self {
            address: listener.local_addr().unwrap(),
            identity: fake_tls::identity(HOST),
            aliases: Arc::new(Mutex::new(aliases.to_vec())),
            requests: Arc::default(),
        };
        let (identity, aliases, requests) = (
            provider.identity.clone(),
            provider.aliases.clone(),
            provider.requests.clone(),
        );
        std::thread::spawn(move || {
            while let Ok((tcp, _)) = listener.accept() {
                let mut tls = identity.accept(tcp);
                let mut request = Vec::new();
                let mut byte = [0];
                while !request.ends_with(b"\r\n\r\n") && matches!(tls.read(&mut byte), Ok(1)) {
                    request.push(byte[0]);
                }
                let request = String::from_utf8(request).unwrap();
                let listed: Vec<_> = aliases
                    .lock()
                    .unwrap()
                    .iter()
                    .filter(|_| request.contains("page_id=0 "))
                    .map(|(alias, forwards_to)| {
                        let mailboxes: Vec<_> = (forwards_to.split(' ').enumerate())
                            .map(|(id, email)| serde_json::json!({"id": id, "email": email}))
                            .collect();
                        serde_json::json!({"email": alias, "enabled": true, "mailboxes": mailboxes})
                    })
                    .collect();
                let (status, body) = if request.contains(&format!("Authentication: {KEY}\r\n")) {
                    ("200 OK", serde_json::json!({"aliases": listed}))
                } else {
                    (
                        "401 Unauthorized",
                        serde_json::json!({"error": "Wrong api key"}),
                    )
                };
                requests.lock().unwrap().push(request);
                let body = body.to_string();
                let _ = write!(
                    tls,
                    "HTTP/1.1 {status}\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{body}\r\n0\r\n\r\n",
                    body.len()
                );
                let _ = tls.flush();
            }
        });
        provider
    }
    pub(crate) fn network(&self) -> Fixture {
        network(&[(HOST, &[PUBLIC])], &[(PUBLIC, self.address)])
    }
    fn read(&self, key: &str) -> Result<Listing, ReadFailure> {
        simplelogin::ForwardingReader {
            network: &self.network(),
            tls: self.identity.connector(),
            timeout: Duration::from_secs(5),
        }
        .listing(&SecretValue::new(key.as_bytes().to_vec()))
    }
}

#[test]
fn simplelogin_is_only_read_and_learns_nothing_about_the_reader() {
    let provider = AliasProvider::start(&[("Shop@alias.example.test", "books@work.example.test")]);
    assert_eq!(
        provider.read(KEY).unwrap(),
        [(
            "shop@alias.example.test".to_owned(),
            vec!["books@work.example.test".to_owned()]
        )]
        .into()
    );
    assert_eq!(
        *provider.requests.lock().unwrap(),
        [0, 1].map(|page| format!(
            "GET /api/v2/aliases?page_id={page} HTTP/1.1\r\nHost: {HOST}\r\nAccept: application/json\r\nUser-Agent: mail-client\r\nConnection: close\r\nAuthentication: {KEY}\r\n\r\n"
        ))
    );
    assert_eq!(provider.read("old-key"), Err(ReadFailure::KeyRefused));
    let asked = provider.requests.lock().unwrap().len();
    assert_eq!(
        provider.read("key\r\nX-Other: 1"),
        Err(ReadFailure::KeyRefused)
    );
    assert_eq!(provider.requests.lock().unwrap().len(), asked);
}

const LOGIN: &str = "books@work.example.test";
const ALIAS: &str = "alias@home.example.test";
const RELAYED: &str = "shop@alias.example.test";

/// The made-up mailbox after one scan, and a way to scan it again.
fn scanned(state: Option<&AccountState>) -> AccountState {
    let root = tempfile::tempdir().unwrap();
    let repo = crate::acquisition::synthetic::accounts(root.path());
    let account = repo
        .create(
            Provider::MailboxOrg,
            LOGIN.into(),
            &SecretValue::new(b"invented".to_vec()),
        )
        .unwrap();
    if let Some(state) = state {
        let store = repo.store(&account).unwrap();
        let mut saved = store.load_state().unwrap();
        saved.setup = state.setup.clone();
        saved.census.account_login = state.census.account_login.clone();
        store.save_state(&mut saved).unwrap();
    }
    crate::acquisition::synthetic::scan(&repo, &account.id, Default::default(), |_| {}).unwrap();
    repo.store(&account).unwrap().load_state().unwrap()
}
/// A vault account with a working login and nothing else checked.
fn access() -> Access {
    Access {
        connection: ConnectionState::Observed,
        one_click: false,
        rules_current: false,
        writable: true,
    }
}
fn accepted() -> Outcome {
    Outcome::Accepted {
        code: 250,
        enhanced: None,
    }
}
fn sending_state(state: &AccountState) -> State {
    let view = view(state, Provider::MailboxOrg, access());
    let alias = view.aliases.into_iter().find(|a| a.address == ALIAS);
    alias.unwrap().sending.unwrap().state
}

/// Changes that leave the awaited message in the saved mail, but not as something
/// the latest scan read from this login's provider after the test.
fn not_proof() -> [(&'static str, fn(&mut AccountState)); 4] {
    [
        ("imported mail", |s| {
            let folders = &mut s.census.folders;
            let inbox = folders.remove("INBOX").unwrap();
            folders.insert(TAKEOUT_FOLDER.into(), inbox);
            let read = s.census.acquisition.last_successful.as_mut().unwrap();
            for f in &mut read.folders {
                f.name = TAKEOUT_FOLDER.into();
            }
        }),
        ("a scan from before the test", |s| {
            s.census.acquisition.latest.as_mut().unwrap().started_at = 99;
        }),
        ("a scan that failed", |s| {
            s.census.acquisition.latest.as_mut().unwrap().state = ScanState::Failed;
        }),
        ("another login", |s| {
            s.setup.sending.get_mut(ALIAS).unwrap().login = "new@work.example.test".into();
        }),
    ]
}

#[test]
fn an_alias_sends_only_after_its_test_message_arrived_from_it() {
    let org = Provider::MailboxOrg;
    let mut state = scanned(None);
    assert!(may_send_from(&state, org, LOGIN));
    assert!(!may_send_from(&state, org, ALIAS));
    assert_eq!(sending_state(&state), State::NotSetUp);
    let code = test_code();
    assert!(test_mail(&state, "stranger@example.test", &code).is_err());
    assert!(
        test_mail(&state, RELAYED, &code).is_err(),
        "a relayed alias is not an address of this login"
    );

    let mail = test_mail(&state, ALIAS, &code).unwrap();
    assert_eq!((mail.from.as_str(), mail.to.as_str()), (ALIAS, LOGIN));
    let another = test_mail(&state, ALIAS, &test_code()).unwrap();
    assert_ne!(mail.message_id(100), another.message_id(100));
    begin_test(&mut state, org, &mail, 100);
    note_test_answer(&mut state, ALIAS, &accepted(), 100);
    assert!(!settle(&mut state), "the mailbox was not read since");
    assert_eq!(sending_state(&state), State::Unknown);
    assert!(!may_send_from(&state, org, ALIAS));

    let before = state.setup.clone();
    let mut state = scanned(Some(&state));
    assert!(may_send_from(&state, org, ALIAS), "the scan settled it");
    state.setup = before;
    let mut rewritten = state.clone();
    for (evidence, change) in not_proof() {
        let mut changed = state.clone();
        change(&mut changed);
        assert!(!settle(&mut changed), "{evidence}");
        assert!(!may_send_from(&changed, org, ALIAS), "{evidence}");
    }
    assert!(settle(&mut state));
    assert!(may_send_from(&state, org, ALIAS));
    assert_eq!(state.setup.sending[ALIAS].proved_at, Some(100));

    let hash = crate::unsubscribe::digest(mail.message_id(100).unwrap().as_bytes());
    for m in rewritten
        .census
        .folders
        .values_mut()
        .flat_map(|f| f.messages.values_mut())
        .filter(|m| m.headers.message_id_hash.as_ref() == Some(&hash))
    {
        m.headers.from[0].address = LOGIN.into();
    }
    assert!(settle(&mut rewritten));
    assert!(
        !may_send_from(&rewritten, org, ALIAS),
        "the server put the login in place of the alias"
    );

    // Another mail server or login needs its own proof.
    assert!(!may_send_from(&state, Provider::Gmail, ALIAS));
    let mut other = state.clone();
    other.census.account_login = Some("new@work.example.test".into());
    assert!(!may_send_from(&other, org, ALIAS));

    let refused = Outcome::NotSent {
        stage: Stage::Mail,
        code: Some(550),
    };
    note_answer(&mut state, ALIAS, &refused, 200);
    assert!(!may_send_from(&state, org, ALIAS));
    assert_eq!(state.setup.sending[ALIAS].refused_at, Some(200));

    // The result stays visible after the mail is gone, but a new test needs mail.
    let sending = |state: &AccountState| {
        let aliases = view(state, org, access()).aliases;
        let alias = aliases.into_iter().find(|a| a.address == ALIAS);
        alias.unwrap().sending.unwrap()
    };
    assert_eq!(sending(&state).blocked, None);
    let mut quoted = state.clone();
    quoted.census.account_login = Some("o'neil@work.example.test".into());
    assert_eq!(sending(&quoted).blocked, Some(TestBlocked::Login));
    assert!(test_mail(&quoted, ALIAS, &test_code()).is_err());
    state.census.folders.clear();
    assert_eq!(sending(&state).blocked, Some(TestBlocked::NoMail));
    assert_eq!(sending(&state).refused_at, Some(200));
    assert!(test_mail(&state, ALIAS, &test_code()).is_err());
}

#[test]
fn a_forwarding_change_keeps_the_old_record_and_the_day_it_was_noticed() {
    /// After every message of the fixture.
    const AT: i64 = 2_000_000_000;
    let mut state = scanned(None);
    let to = |mailbox: &str| Listing::from([(RELAYED.into(), vec![mailbox.into()])]);
    let seen = |state: &AccountState| {
        let view = view(state, Provider::MailboxOrg, access());
        let alias = view.aliases.into_iter().find(|a| a.address == RELAYED);
        let f = alias.unwrap().forwarding.unwrap();
        (f.changed, f.current, f.records)
    };
    let record = |to: &[&str], noticed_at, checked_at| Forwarding {
        forwards_to: to.iter().map(|t| t.to_string()).collect(),
        noticed_at,
        checked_at,
    };
    record_forwarding(&mut state, &to("a@example.test"), KeySlot::A, AT + 10);
    record_forwarding(&mut state, &to("a@example.test"), KeySlot::A, AT + 20);
    let first = record(&["a@example.test"], AT + 10, AT + 20);
    assert_eq!(seen(&state), (false, true, vec![first.clone()]));

    record_forwarding(&mut state, &to("b@example.test"), KeySlot::A, AT + 30);
    let second = record(&["b@example.test"], AT + 30, AT + 30);
    assert_eq!(
        seen(&state),
        (true, true, vec![first.clone(), second.clone()])
    );
    // Mail that arrives after that day proves the new forwarding.
    let mut later = state.clone();
    let folder = later.census.folders.get_mut("INBOX").unwrap();
    for mail in folder.messages.values_mut() {
        mail.internal_date = "18-May-2033 03:33:51 +0000".into();
    }
    assert!(!seen(&later).0);
    // The provider no longer lists the alias.
    record_forwarding(&mut state, &Listing::new(), KeySlot::A, AT + 40);
    assert_eq!(
        seen(&state).2,
        [first, second, record(&[], AT + 40, AT + 40)]
    );

    state.setup.alias_provider = None;
    let (_, current, records) = seen(&state);
    assert!(!current, "nothing says where it forwards now");
    assert_eq!(records.len(), 3);
}

#[test]
fn each_need_says_whether_it_is_ready_and_what_can_be_done() {
    let mut state = scanned(None);
    let needs = |state: &AccountState, provider, connection| {
        let access = Access {
            connection,
            ..access()
        };
        let n = view(state, provider, access).needs;
        [n.mailbox, n.one_click, n.filing, n.alias_provider].map(|n| n.state)
    };
    let org = Provider::MailboxOrg;
    assert_eq!(
        needs(&state, org, ConnectionState::Observed),
        [
            State::Ready,
            State::Unavailable,
            State::NotSetUp,
            State::NotSetUp
        ]
    );
    assert_eq!(
        needs(&state, Provider::Gmail, ConnectionState::Failed)[..3],
        [State::Expired, State::Unavailable, State::Unavailable]
    );
    let outside_vault = Access {
        one_click: true,
        writable: false,
        ..access()
    };
    let read_only = view(&state, org, outside_vault);
    let needs = read_only.needs;
    assert_eq!(
        [
            needs.mailbox,
            needs.one_click,
            needs.filing,
            needs.alias_provider
        ]
        .map(|n| n.state),
        [State::Ready, State::NoVault, State::NoVault, State::NoVault]
    );
    let mut aliases = read_only.aliases.iter().filter_map(|a| a.sending.as_ref());
    assert!(aliases.all(|s| s.state == State::NoVault));
    record_forwarding(&mut state, &Listing::new(), KeySlot::A, 10);
    for (reason, expected) in [
        (ReadFailure::KeyRefused, State::Expired),
        (ReadFailure::Unreachable, State::Unknown),
    ] {
        state.setup.alias_provider.as_mut().unwrap().failed = Some(FailedCheck { at: 20, reason });
        let need = view(&state, org, access()).needs.alias_provider;
        assert_eq!(need.state, expected);
        assert_eq!((need.checked_at, need.succeeded_at), (Some(20), Some(10)));
    }
}

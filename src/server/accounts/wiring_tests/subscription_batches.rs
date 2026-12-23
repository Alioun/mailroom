//! Batches of subscription actions through the route: what still runs after a
//! failure, a changed fact, a stop or a restart.
use super::*;
use crate::confirmation::{Outcome, dialog::Summary};
use crate::server::accounts::controller::Outside;
use crate::unsubscribe::batch::BATCH_FILE;
use serde_json::Value;

pub(super) const ACCEPTED: &str = "HTTP/1.1 202 Accepted\r\n\r\n";
pub(super) const TEAM: &str = ADDRESSES[0];
pub(super) const ALIAS: &str = ADDRESSES[1];
pub(super) const OFFERS: &str = "<offers.shop.example>";
pub(super) const UPDATES: &str = "<updates.shop.example>";

pub(super) async fn open(app: &Arc<AppState>) -> Value {
    let (status, view) = combined(app, json!({"action":"open","as_of":AS_OF})).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    view
}
pub(super) fn in_account<'a>(view: &'a Value, account: &Account) -> &'a Value {
    let accounts = view["accounts"].as_array().unwrap();
    accounts
        .iter()
        .find(|a| a["account"] == json!(account.id))
        .unwrap()
}
pub(super) type Pick<'a> = (&'a Account, &'a str, &'a str, &'a str);
pub(super) fn input(view: &Value, picks: &[Pick<'_>]) -> Value {
    let selections: Vec<_> = picks
        .iter()
        .map(|(account, address, list, method)| {
            let row = subscription(in_account(view, account), address, list);
            json!({"account":account.id,"subscription":row["id"],"method":method})
        })
        .collect();
    json!({"as_of":AS_OF,"selections":selections,"folders":{"personal":"Muted","business":"Quiet"}})
}
/// Previews `input` and returns the command that confirms it.
pub(super) async fn reviewed(app: &Arc<AppState>, input: &Value) -> Value {
    let (status, preview) = combined(app, json!({"action":"preview","input":input})).await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert_eq!(preview["set_aside"], json!([]));
    combined_confirm(input, &preview)
}
/// The only batch in `view`, with each action as `(entry, state, reason)`.
pub(super) fn batch(view: &Value) -> (&Value, Vec<(&str, &str, &str)>) {
    let batches = view["batches"].as_array().unwrap();
    assert_eq!(batches.len(), 1, "{batches:?}");
    let actions = batches[0]["actions"].as_array().unwrap();
    let actions = actions
        .iter()
        .map(|a| {
            let text = |key: &str| a[key].as_str().unwrap_or_default();
            (text("entry"), text("state"), text("reason"))
        })
        .collect();
    (&batches[0], actions)
}
/// What the page says about action `i` of the only batch: its row, whether the
/// user has yet to decide about it, and what changed since the approval.
fn standing(view: &Value, i: usize) -> (&str, bool, &str) {
    let action = &batch(view).0["actions"][i];
    (
        action["subscription"].as_str().unwrap(),
        action["open"].as_bool().unwrap(),
        action["changed"].as_str().unwrap_or_default(),
    )
}
/// The requests of `batch` that the page offers to continue.
pub(super) fn continues(batch: &Value) -> Vec<&str> {
    let actions = batch["actions"].as_array().unwrap().iter();
    actions
        .filter(|a| a["can_continue"] == true)
        .map(|a| a["entry"].as_str().unwrap())
        .collect()
}
/// Changes every message of `account`.
fn edit_mail(
    repo: &Accounts,
    account: &Account,
    change: impl Fn(&mut std::collections::BTreeMap<u32, crate::census::MessageRecord>),
) {
    let store = repo.store(account).unwrap();
    let mut saved = store.load_state().unwrap();
    change(&mut saved.census.folders.get_mut("INBOX").unwrap().messages);
    store.save_state(&mut saved).unwrap();
}
/// The history record `entry` as the page shows it.
pub(super) fn record<'a>(view: &'a Value, entry: &str) -> &'a Value {
    let accounts = view["accounts"].as_array().unwrap();
    accounts
        .iter()
        .flat_map(|a| a["history"].as_array().unwrap())
        .find(|r| r["id"] == entry)
        .unwrap()
}
/// The account whose history holds `entry`.
fn owner<'a>(view: &'a Value, entry: &str) -> &'a Value {
    let accounts = view["accounts"].as_array().unwrap().iter();
    let mut own = accounts.filter(|a| {
        let history = a["history"].as_array().unwrap();
        history.iter().any(|r| r["id"] == entry)
    });
    &own.next().unwrap()["account"]
}
/// Leaves the request `entry` out.
async fn leave(app: &Arc<AppState>, view: &Value, entry: &str) -> Value {
    let account = owner(view, entry);
    let leave = json!({"action":"dismiss","account":account,"entry":entry,"as_of":AS_OF});
    let (status, left) = combined(app, leave).await;
    assert_eq!(status, StatusCode::OK, "{left}");
    left
}
/// Replaces `from` in every unsubscribe link of `account`.
fn move_links(repo: &Accounts, account: &Account, from: &str, to: &str) {
    edit_mail(repo, account, |messages| {
        let evidence = messages.values_mut().map(|m| &mut m.headers.evidence);
        for link in evidence
            .filter_map(|e| e.get_mut("list-unsubscribe"))
            .flatten()
        {
            *link = link.replace(from, to);
        }
    });
}
pub(super) async fn resume(app: &Arc<AppState>, id: &Value) -> (StatusCode, Value) {
    combined(app, json!({"action":"resume","batch":id,"as_of":AS_OF})).await
}
pub(super) fn copy(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let target = to.join(path.file_name().unwrap());
        if path.is_dir() {
            copy(&path, &target);
        } else {
            std::fs::copy(&path, &target).unwrap();
        }
    }
}
/// Waits until the running batch has contacted the shop for its first action.
pub(super) async fn first_request(app: &Arc<AppState>, web: &https::Fake) -> Value {
    next_request(app, web, 0).await
}
async fn next_request(app: &Arc<AppState>, web: &https::Fake, before: usize) -> Value {
    for _ in 0..500 {
        if web.requests.lock().unwrap().len() > before {
            let (status, progress) = combined(app, json!({"action":"progress"})).await;
            assert_eq!(status, StatusCode::OK);
            return progress["batch"].clone();
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the shop never got a request");
}

/// Runs `confirm` and leaves the saved files as they are when Mailroom closes
/// during its first request.
pub(super) async fn close_during(
    f: &Fixture,
    app: &Arc<AppState>,
    web: &https::Fake,
    confirm: Value,
) {
    let before = web.requests.lock().unwrap().len();
    let batch = tokio::spawn({
        let app = app.clone();
        async move { combined(&app, confirm).await }
    });
    next_request(app, web, before).await;
    let (data, saved) = (f.root.path().join("data"), f.root.path().join("saved"));
    let _ = std::fs::remove_dir_all(&saved);
    copy(&data, &saved);
    assert_eq!(batch.await.unwrap().0, StatusCode::OK);
    std::fs::remove_dir_all(&data).unwrap();
    copy(&saved, &data);
    web.requests.lock().unwrap().truncate(before + 1);
}
/// Moves every approval in `account` by `seconds`.
fn move_approvals(f: &Fixture, account: &Account, seconds: i64) {
    let store = f.repo.store(account).unwrap();
    let mut saved = store.load_state().unwrap();
    for action in &mut saved.unsubscribe.actions {
        action.events[0].at += seconds;
    }
    store.save_state(&mut saved).unwrap();
}
/// Leaves the first batch in the journal as a failed rollback does: it never got
/// past the first phase, and the accounts still hold its approvals.
fn never_started(f: &Fixture) {
    let path = f.root.path().join("data").join(BATCH_FILE);
    let mut journal: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    journal["batches"][0]["phase"] = json!("staged");
    for action in journal["batches"][0]["actions"].as_array_mut().unwrap() {
        action["state"] = json!("waiting");
    }
    std::fs::write(&path, journal.to_string()).unwrap();
}
/// The latest batch, as a failed rollback leaves it.
pub(super) fn left_behind(f: &Fixture) -> Value {
    let path = f.root.path().join("data").join(BATCH_FILE);
    let mut journal: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let batch = journal["batches"].as_array_mut().unwrap().last_mut();
    let batch = batch.unwrap();
    batch["phase"] = json!("rollback_failed");
    for action in batch["actions"].as_array_mut().unwrap() {
        action["state"] = json!("waiting");
    }
    let id = batch["id"].clone();
    std::fs::write(&path, journal.to_string()).unwrap();
    id
}
/// Lets the account's file be saved, or not.
#[cfg(unix)]
fn allow_saving(f: &Fixture, account: &Account, allowed: bool) {
    use std::os::unix::fs::PermissionsExt;
    let mode = if allowed { 0o600 } else { 0o400 };
    let path = f.repo.store(account).unwrap().path();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

/// Mailroom as it is after it was closed during the first of two requests.
struct Closed {
    f: Fixture,
    second: Account,
    web: https::Fake,
    app: Arc<AppState>,
}
impl Closed {
    async fn new() -> Self {
        let f = fixture(true);
        let second = second_account(&f);
        let web = https::fake(ACCEPTED, Duration::from_millis(700));
        let running = app(&f, endpoints(None, &web));
        let view = open(&running).await;
        let input = input(
            &view,
            &[
                (&f.account, TEAM, OFFERS, "one_click"),
                (&second, ALIAS, OFFERS, "one_click"),
            ],
        );
        let confirm = reviewed(&running, &input).await;
        close_during(&f, &running, &web, confirm).await;
        let app = app(&f, endpoints(None, &web));
        Self {
            f,
            second,
            web,
            app,
        }
    }
    fn requests(&self) -> usize {
        self.web.requests.lock().unwrap().len()
    }
    fn journal(&self) -> std::path::PathBuf {
        self.f.root.path().join("data").join(BATCH_FILE)
    }
}

#[tokio::test]
async fn after_a_restart_only_the_action_that_never_started_can_continue() {
    let closed = Closed::new().await;
    let view = open(&closed.app).await;
    assert_eq!(view["journal_unreadable"], false);
    let (shown, actions) = batch(&view);
    assert_eq!(shown["running"], false);
    assert_eq!(
        shown["approval_ends_at"].as_i64().unwrap() - shown["approved_at"].as_i64().unwrap(),
        300
    );
    let [(started, "started", ""), (waiting, "waiting", "")] = actions[..] else {
        panic!("{actions:?}");
    };
    assert_eq!(continues(shown), [waiting]);
    assert_eq!(record(&view, started)["claim"], "outcome_unknown");
    assert_eq!(record(&view, waiting)["claim"], "not_started");
    assert_eq!(record(&view, waiting)["needs_attention"], false);
    let (_, overview) = post(&closed.app, "overview", json!({})).await;
    let recent = overview["recent_actions"].as_array().unwrap();
    let recent = recent
        .iter()
        .find(|a| a["id"] == format!("unsub-{waiting}"))
        .unwrap();
    assert_eq!(recent["subscription"]["claim"], "not_started");
    // The unknown request blocks the same list and address in both accounts.
    for account in [&closed.f.account, &closed.second] {
        let blocked = |address, list| {
            let row = subscription(in_account(&view, account), address, list);
            row["request_blocked_by"].clone()
        };
        let own = record(&view, started);
        assert_eq!(
            blocked(own["list"]["recipient"].as_str().unwrap(), OFFERS),
            json!([started])
        );
        assert_eq!(blocked(TEAM, UPDATES), json!([]));
    }
    let (status, done) = resume(&closed.app, &shown["id"]).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(closed.requests(), 2, "only the waiting request goes out");
    assert_eq!(record(&done, waiting)["claim"], "accepted_for_processing");
    assert_eq!(record(&done, started)["claim"], "outcome_unknown");
    assert!(continues(batch(&done).0).is_empty());
    let (status, _) = resume(&closed.app, &shown["id"]).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    // The journal alone never repeats a request that the account knows about.
    std::fs::copy(
        closed.f.root.path().join("saved").join(BATCH_FILE),
        closed.journal(),
    )
    .unwrap();
    let (status, _) = resume(&closed.app, &shown["id"]).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(closed.requests(), 2);
}

#[tokio::test]
async fn an_expired_approval_never_continues() {
    let closed = Closed::new().await;
    for account in [&closed.f.account, &closed.second] {
        move_approvals(&closed.f, account, -301);
    }
    let view = open(&closed.app).await;
    let (shown, actions) = batch(&view);
    assert!(continues(shown).is_empty());
    let [
        (started, "started", ""),
        (expired, "not_sent", "approval_expired"),
    ] = actions[..]
    else {
        panic!("{actions:?}");
    };
    assert_eq!(record(&view, started)["claim"], "outcome_unknown");
    assert_eq!(record(&view, expired)["claim"], "not_sent");
    let (status, _) = resume(&closed.app, &shown["id"]).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(closed.requests(), 1);
}

#[tokio::test]
async fn a_damaged_journal_leaves_outcomes_unknown_and_new_batches_possible() {
    let closed = Closed::new().await;
    std::fs::write(closed.journal(), b"{\"batches\":[{").unwrap();
    let view = open(&closed.app).await;
    assert_eq!(view["journal_unreadable"], true);
    assert_eq!(view["batches"], json!([]));
    for account in [&closed.f.account, &closed.second] {
        assert_eq!(
            in_account(&view, account)["history"][0]["claim"],
            "outcome_unknown"
        );
    }
    let picks = [(&closed.second, TEAM, UPDATES, "keep")];
    let confirm = reviewed(&closed.app, &input(&view, &picks)).await;
    let (status, done) = combined(&closed.app, confirm).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(done["journal_unreadable"], false);
    assert_eq!(batch(&done).1.len(), 1);
    let kept = std::fs::read_dir(closed.journal().parent().unwrap())
        .unwrap()
        .filter_map(|f| f.unwrap().file_name().into_string().ok())
        .find(|name| name.starts_with("subscription-batches.damaged-"))
        .unwrap();
    let kept = std::fs::read(closed.journal().with_file_name(kept)).unwrap();
    assert_eq!(kept, b"{\"batches\":[{");
    assert_eq!(closed.requests(), 1);
}

#[tokio::test]
async fn the_user_stops_a_running_batch_for_good() {
    let f = fixture(true);
    let web = https::fake(ACCEPTED, Duration::from_millis(700));
    let app = app(&f, endpoints(None, &web));
    let view = open(&app).await;
    let picks = [TEAM, ALIAS].map(|address| (&f.account, address, OFFERS, "one_click"));
    let confirm = reviewed(&app, &input(&view, &picks)).await;
    let run = tokio::spawn({
        let app = app.clone();
        async move { combined(&app, confirm).await }
    });
    let running = first_request(&app, &web).await;
    assert_eq!(running["running"], true);
    let about = |i: usize| running["actions"][i]["subscription"].as_str().unwrap();
    let cancel = json!({"action":"cancel","batch":running["id"]});
    let (status, stopped) = combined(&app, cancel.clone()).await;
    assert_eq!(status, StatusCode::OK, "{stopped}");
    assert_eq!(stopped["batch"]["cancelled"], true);
    let (status, done) = run.await.unwrap();
    assert_eq!(status, StatusCode::OK, "{done}");
    let (shown, actions) = batch(&done);
    assert!(continues(shown).is_empty());
    let [(ran, "done", ""), (stopped, "not_sent", "cancelled")] = actions[..] else {
        panic!("{actions:?}");
    };
    // The user has yet to decide about the request that did not go out.
    assert_eq!(standing(&done, 0), (about(0), false, ""));
    assert_eq!(standing(&done, 1), (about(1), true, ""));
    assert_eq!(record(&done, stopped)["subscription"], about(1));
    assert_eq!(record(&done, ran)["claim"], "accepted_for_processing");
    assert_eq!(record(&done, stopped)["claim"], "not_sent");
    assert_eq!(record(&done, stopped)["needs_attention"], false);
    assert_eq!(web.requests.lock().unwrap().len(), 1);
    for command in [
        cancel,
        json!({"action":"resume","batch":shown["id"],"as_of":AS_OF}),
    ] {
        let (status, _) = combined(&app, command).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }
    assert_eq!(web.requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn keep_in_one_account_sets_the_open_request_in_another_aside() {
    let f = fixture(true);
    let work = second_account(&f);
    let web = https::fake(ACCEPTED, Duration::ZERO);
    let app = app(&f, endpoints(None, &web));
    let view = open(&app).await;
    let selected = input(
        &view,
        &[
            (&work, TEAM, OFFERS, "one_click"),
            (&work, ALIAS, OFFERS, "one_click"),
            (&work, TEAM, UPDATES, "mute"),
        ],
    );
    let confirm = reviewed(&app, &selected).await;
    let keep = input(&view, &[(&f.account, TEAM, OFFERS, "keep")]);
    let keep = reviewed(&app, &keep).await;
    assert_eq!(combined(&app, keep).await.0, StatusCode::OK);

    let (status, changed) = combined(&app, confirm).await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    let mut aside = selected["selections"][0].clone();
    aside["reason"] = json!("kept");
    assert_eq!(changed["set_aside"], json!([aside]));
    assert!(web.requests.lock().unwrap().is_empty());
    assert_eq!(
        in_account(&open(&app).await, &work)["history"],
        json!([]),
        "a changed review saves nothing"
    );
    let review = &changed["review"];
    assert_eq!(
        review["input"]["selections"],
        json!([selected["selections"][1], selected["selections"][2]])
    );
    let (status, done) = combined(&app, combined_confirm(&review["input"], review)).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(web.requests.lock().unwrap().len(), 1);
    let history = in_account(&done, &work)["history"].as_array().unwrap();
    let claims: Vec<_> = history
        .iter()
        .map(|r| r["claim"].as_str().unwrap())
        .collect();
    assert_eq!(claims, ["accepted_for_processing", "rule_saved"]);
}

#[tokio::test]
async fn a_failed_sign_in_stops_only_the_mail_of_that_account() {
    let f = fixture(true);
    let work = second_account(&f);
    let web = https::fake(ACCEPTED, Duration::ZERO);
    let smtp = Smtp::start(Mode::AuthFailEcho, true);
    let app = app(&f, endpoints(Some(&smtp), &web));
    let view = open(&app).await;
    let selected = input(
        &view,
        &[
            (&f.account, TEAM, OFFERS, "local_mail"),
            (&f.account, TEAM, UPDATES, "local_mail"),
            (&f.account, ALIAS, OFFERS, "one_click"),
            (&work, TEAM, OFFERS, "mute"),
        ],
    );
    let confirm = reviewed(&app, &selected).await;
    let (status, done) = combined(&app, confirm).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    smtp.finish();
    let claim = |account: &Account, address: &str, list: &str| {
        let row = subscription(in_account(&view, account), address, list);
        let history = in_account(&done, account)["history"].as_array().unwrap();
        let entry = history.iter().find(|r| r["subscription"] == row["id"]);
        entry.unwrap().clone()
    };
    assert_eq!(claim(&f.account, TEAM, OFFERS)["claim"], "sign_in_failed");
    let aside = claim(&f.account, TEAM, UPDATES);
    assert_eq!(aside["claim"], "not_sent");
    assert_eq!(aside["events"][1]["source"], "mailroom");
    assert_eq!(
        claim(&f.account, ALIAS, OFFERS)["claim"],
        "accepted_for_processing"
    );
    assert_eq!(claim(&work, TEAM, OFFERS)["claim"], "rule_saved");
    let (_, actions) = batch(&done);
    let reason = actions.iter().find(|a| aside["id"] == a.0).unwrap();
    assert_eq!((reason.1, reason.2), ("not_sent", "sign_in_failed"));
    let journal = std::fs::read(f.root.path().join("data").join(BATCH_FILE)).unwrap();
    let journal = String::from_utf8(journal).unwrap();
    for private in ["shop.example", "home.example.test", "https:", LOGIN] {
        assert!(!journal.contains(private), "{private} in the journal");
    }
}

#[tokio::test]
async fn a_refused_sender_stops_only_the_next_message_from_the_same_address() {
    let f = fixture(true);
    let web = https::fake(ACCEPTED, Duration::ZERO);
    let smtp = Smtp::start(Mode::SenderReject, true);
    let app = app(&f, endpoints(Some(&smtp), &web));
    let view = open(&app).await;
    let picks = [
        (&f.account, TEAM, OFFERS, "local_mail"),
        (&f.account, TEAM, UPDATES, "local_mail"),
        (&f.account, ALIAS, OFFERS, "one_click"),
    ];
    let selected = input(&view, &picks);
    let confirm = reviewed(&app, &selected).await;
    let (status, done) = combined(&app, confirm).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    let commands = smtp.finish().commands;
    let mail = commands.iter().filter(|c| c.starts_with("MAIL FROM"));
    assert_eq!(mail.count(), 1, "{commands:?}");
    let (_, actions) = batch(&done);
    let [
        (_, "done", ""),
        (aside, "not_sent", "sender_unproven"),
        (_, "done", ""),
    ] = actions[..]
    else {
        panic!("{actions:?}");
    };
    assert_eq!(record(&done, aside)["claim"], "not_sent");

    // A new review says so before the user approves anything.
    let mut again = selected;
    let last = again["selections"].as_array_mut().unwrap();
    last.truncate(2);
    last.remove(0);
    let (status, preview) = combined(&app, json!({"action":"preview","input":again})).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(preview["set_aside"][0]["reason"], "sender_unproven");
}

#[tokio::test]
async fn a_continued_batch_sends_nothing_from_an_address_that_lost_its_proof() {
    let f = fixture(true);
    let web = https::fake(ACCEPTED, Duration::from_millis(700));
    let smtp = Smtp::start(Mode::Accept, true);
    let running = app(&f, endpoints(Some(&smtp), &web));
    let view = open(&running).await;
    let picks = [
        (&f.account, TEAM, OFFERS, "one_click"),
        (&f.account, ALIAS, OFFERS, "local_mail"),
    ];
    let confirm = reviewed(&running, &input(&view, &picks)).await;
    close_during(&f, &running, &web, confirm).await;
    let sent = smtp.seen.lock().unwrap().commands.len();
    let store = f.repo.store(&f.account).unwrap();
    let mut saved = store.load_state().unwrap();
    saved.setup.sending.get_mut(ALIAS).unwrap().proved_at = None;
    store.save_state(&mut saved).unwrap();
    drop(store);

    let app = app(&f, endpoints(Some(&smtp), &web));
    let view = open(&app).await;
    let (shown, _) = batch(&view);
    assert_eq!(standing(&view, 1).2, "sender_unproven");
    assert!(continues(shown).is_empty());
    let (status, _) = resume(&app, &shown["id"]).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(smtp.seen.lock().unwrap().commands.len(), sent);
}

#[tokio::test]
async fn the_user_removes_what_a_batch_left_behind_when_it_never_started() {
    let f = fixture(true);
    let app = app(&f, handoff_endpoints());
    let view = open(&app).await;
    let picks = [
        (&f.account, TEAM, OFFERS, "keep"),
        (&f.account, ALIAS, OFFERS, "one_click"),
    ];
    let confirm = reviewed(&app, &input(&view, &picks)).await;
    assert_eq!(combined(&app, confirm).await.0, StatusCode::OK);
    let store = f.repo.store(&f.account).unwrap();
    let mut saved = store.load_state().unwrap();
    saved.unsubscribe.actions[1].events.truncate(1);
    store.save_state(&mut saved).unwrap();
    drop(store);
    never_started(&f);

    let view = open(&app).await;
    let (shown, actions) = batch(&view);
    assert_eq!(shown["leftovers"], true);
    assert!(
        actions
            .iter()
            .all(|a| (a.1, a.2) == ("not_sent", "not_saved"))
    );
    let history = in_account(&view, &f.account)["history"].as_array().unwrap();
    assert_eq!(history[0]["claim"], "kept");
    assert_eq!(history[1]["claim"], "not_sent");
    let remove = json!({"action":"remove_leftovers","batch":shown["id"],"as_of":AS_OF});
    let (status, view) = combined(&app, remove).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(batch(&view).0["leftovers"], false);
    let history = in_account(&view, &f.account)["history"].as_array().unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0]["claim"], "not_sent");
}

#[cfg(unix)]
#[tokio::test]
async fn an_account_that_cannot_be_saved_stops_the_whole_batch() {
    let f = fixture(true);
    let second = second_account(&f);
    let web = https::fake(ACCEPTED, Duration::ZERO);
    let app = app(&f, endpoints(None, &web));
    let view = open(&app).await;
    let picks = [
        (&f.account, TEAM, OFFERS, "one_click"),
        (&second, ALIAS, OFFERS, "one_click"),
    ];
    let confirm = reviewed(&app, &input(&view, &picks)).await;
    let mut accounts = [&f.account, &second];
    accounts.sort_by_key(|a| a.id.as_str().to_owned());
    allow_saving(&f, accounts[1], false);
    let (status, refused) = combined(&app, confirm).await;
    allow_saving(&f, accounts[1], true);
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert!(web.requests.lock().unwrap().is_empty());
    let view = open(&app).await;
    for account in [&f.account, &second] {
        assert_eq!(in_account(&view, account)["history"], json!([]));
    }
    let (shown, actions) = batch(&view);
    assert!(continues(shown).is_empty());
    assert!(
        actions
            .iter()
            .all(|a| (a.1, a.2) == ("not_sent", "not_saved"))
    );
}

#[tokio::test]
async fn a_batch_from_an_earlier_version_loads_and_never_continues() {
    let closed = Closed::new().await;
    let view = open(&closed.app).await;
    let (shown, actions) = batch(&view);
    let accounts: Vec<_> = shown["actions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| json!({"account":a["account"],"intent_ids":[a["entry"]],"status":"persisted"}))
        .collect();
    let earlier = json!({"batches":[{"id":shown["id"],"created_at":shown["approved_at"],"receipt":"0","phase":"executing","accounts":accounts}]});
    std::fs::write(closed.journal(), earlier.to_string()).unwrap();
    let view = open(&closed.app).await;
    let (shown, now) = batch(&view);
    assert!(continues(shown).is_empty());
    assert_eq!(now.len(), actions.len());
    assert_eq!(record(&view, now[0].0)["claim"], "outcome_unknown");
    let (status, _) = resume(&closed.app, &shown["id"]).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(closed.requests(), 1);
}

#[cfg(unix)]
#[tokio::test]
async fn a_second_attempt_never_inherits_the_failure_of_the_first() {
    let f = fixture(true);
    let web = https::fake(ACCEPTED, Duration::from_millis(700));
    let app = app(&f, endpoints(None, &web));
    let view = open(&app).await;
    let request = input(&view, &[(&f.account, TEAM, OFFERS, "one_click")]);
    let confirm = reviewed(&app, &request).await;
    allow_saving(&f, &f.account, false);
    let (status, _) = combined(&app, confirm).await;
    allow_saving(&f, &f.account, true);
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let confirm = reviewed(&app, &request).await;
    close_during(&f, &app, &web, confirm).await;

    let view = open(&app).await;
    let history = in_account(&view, &f.account)["history"].as_array().unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0]["claim"], "outcome_unknown");
    let (status, refused) = combined(&app, json!({"action":"preview","input":request})).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused["set_aside"][0]["reason"], "earlier_request");
    assert_eq!(web.requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_request_sent_since_the_review_sets_the_same_request_aside() {
    let f = fixture(true);
    let second = second_account(&f);
    let web = https::fake(ACCEPTED, Duration::ZERO);
    let app = app(&f, endpoints(None, &web));
    let view = open(&app).await;
    let first = input(&view, &[(&f.account, TEAM, OFFERS, "one_click")]);
    let first = reviewed(&app, &first).await;
    let repeat = input(&view, &[(&second, TEAM, OFFERS, "one_click")]);
    let stale = reviewed(&app, &repeat).await;
    assert_eq!(combined(&app, first).await.0, StatusCode::OK);
    let (status, changed) = combined(&app, stale).await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    assert_eq!(changed["set_aside"][0]["reason"], "same_list");
    assert_eq!(changed["review"], Value::Null);
    assert_eq!(web.requests.lock().unwrap().len(), 1);
    // A new review shows the first request, so the user may repeat it on purpose.
    let again = reviewed(&app, &repeat).await;
    assert_eq!(combined(&app, again).await.0, StatusCode::OK);
    assert_eq!(web.requests.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn two_interrupted_batches_never_both_ask_the_same_list() {
    let closed = Closed::new().await;
    let Closed { f, web, app, .. } = &closed;
    for account in [&f.account, &closed.second] {
        move_approvals(f, account, -10);
    }
    let view = open(app).await;
    let (older, actions) = batch(&view);
    let older = older["id"].clone();
    let waiting = record(&view, actions[1].0)["list"]["recipient"]
        .as_str()
        .unwrap();
    let picks = [
        (&f.account, TEAM, UPDATES, "one_click"),
        (&f.account, waiting, OFFERS, "one_click"),
    ];
    let confirm = reviewed(app, &input(&view, &picks)).await;
    close_during(f, app, web, confirm).await;
    let (status, _) = resume(app, &older).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let view = open(app).await;
    let batches = view["batches"].as_array().unwrap();
    let newer = batches.iter().find(|b| b["id"] != older).unwrap();
    assert_eq!(continues(newer).len(), 1);
    let (status, view) = resume(app, &newer["id"]).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(closed.requests(), 3, "only the newer batch asks this list");
}

#[tokio::test]
async fn a_batch_continues_only_with_what_the_page_counts() {
    let f = fixture(true);
    let web = https::fake(ACCEPTED, Duration::from_millis(700));
    let app = app(&f, endpoints(None, &web));
    let view = open(&app).await;
    let picks = [(TEAM, OFFERS), (ALIAS, OFFERS), (TEAM, UPDATES)]
        .map(|(address, list)| (&f.account, address, list, "one_click"));
    let confirm = reviewed(&app, &input(&view, &picks)).await;
    close_during(&f, &app, &web, confirm).await;
    let view = open(&app).await;
    let (shown, actions) = batch(&view);
    let (older, started, left, rest) = (&shown["id"], actions[0].0, actions[1].0, actions[2].0);
    assert_eq!(continues(shown), [left, rest]);

    // A later batch stops before the second list, and the user leaves that out.
    let resolve = json!({"action":"resolve","account":f.account.id,"entry":started,"resolution":"not_sent","as_of":AS_OF});
    let (status, view) = combined(&app, resolve).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    let lists = [started, left].map(|entry| {
        let list = &record(&view, entry)["list"];
        let text = |key: &str| list[key].as_str().unwrap();
        (&f.account, text("recipient"), text("list_id"), "one_click")
    });
    let confirm = reviewed(&app, &input(&view, &lists)).await;
    let run = tokio::spawn({
        let app = app.clone();
        async move { combined(&app, confirm).await }
    });
    let running = next_request(&app, &web, 1).await;
    combined(&app, json!({"action":"cancel","batch":running["id"]})).await;
    let (_, done) = run.await.unwrap();
    let batches = done["batches"].as_array().unwrap();
    let later = batches.iter().find(|b| b["id"] == running["id"]).unwrap();
    let stopped = later["actions"][1]["entry"].as_str().unwrap();
    let view = leave(&app, &done, stopped).await;
    assert_eq!(record(&view, left)["claim"], "not_sent");
    assert_eq!(record(&view, left)["needs_attention"], false);
    // The page may still name both, so leaving the older one again is fine.
    let again = leave(&app, &view, left).await;
    assert_eq!(
        record(&again, left)["events"],
        record(&view, left)["events"]
    );

    let batches = view["batches"].as_array().unwrap();
    let earlier = batches.iter().find(|b| b["id"] == *older).unwrap();
    assert_eq!(continues(earlier), [rest]);
    let (status, done) = resume(&app, older).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(record(&done, rest)["claim"], "accepted_for_processing");
    assert_eq!(web.requests.lock().unwrap().len(), 3);

    // The request the user left out asks no more once its approval ends.
    move_approvals(&f, &f.account, -600);
    let view = open(&app).await;
    for entry in [left, stopped] {
        assert_eq!(record(&view, entry)["needs_attention"], false);
    }
}

#[tokio::test]
async fn the_user_leaves_a_waiting_request_that_changed() {
    let closed = Closed::new().await;
    let Closed { f, second, app, .. } = &closed;
    for account in [&f.account, second] {
        move_links(
            &f.repo,
            account,
            "https://shop.example/",
            "https://shop.example/new/",
        );
    }
    let view = open(app).await;
    let (shown, actions) = batch(&view);
    let waiting = actions[1].0;
    assert_eq!(
        (standing(&view, 1).1, standing(&view, 1).2),
        (true, "changed")
    );
    leave(app, &view, waiting).await;
    let left = open(app).await;
    assert_eq!(standing(&left, 1).1, false);
    assert_eq!(
        (batch(&left).1[1].1, batch(&left).1[1].2),
        ("not_sent", "cancelled")
    );
    assert_eq!(record(&left, waiting)["claim"], "not_sent");
    let (status, _) = resume(app, &shown["id"]).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(closed.requests(), 1);
}

#[tokio::test]
async fn turning_live_writes_off_during_the_server_lookup_stops_the_message() {
    let f = fixture(true);
    let web = https::fake(ACCEPTED, Duration::ZERO);
    let smtp = Smtp::start(Mode::Accept, true);
    let mut fake = endpoints(Some(&smtp), &web);
    fake.revoked = Some(false.into());
    let app = app(&f, fake);
    let view = open(&app).await;
    let picks = [(&f.account, TEAM, OFFERS, "local_mail")];
    let confirm = reviewed(&app, &input(&view, &picks)).await;
    let (status, done) = combined(&app, confirm).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    let (_, actions) = batch(&done);
    assert_eq!(
        (actions[0].1, actions[0].2),
        ("not_sent", "live_writes_off")
    );
    assert!(smtp.seen.lock().unwrap().commands.is_empty());
}

#[tokio::test]
async fn turning_live_writes_off_while_the_start_is_saved_stops_the_request() {
    let f = fixture(true);
    let web = https::fake(ACCEPTED, Duration::ZERO);
    let mut fake = endpoints(None, &web);
    let data = f.repo.paths.data.clone();
    fake.revoked_when = Some(Box::new(move || {
        let batches = crate::unsubscribe::batch::load_batches(&data)
            .unwrap()
            .batches;
        let mut actions = batches.iter().flat_map(|b| &b.actions);
        actions.any(|a| a.progress == crate::unsubscribe::batch::Progress::Started)
    }));
    let app = app(&f, fake);
    let picks = [(&f.account, TEAM, OFFERS, "one_click")];
    let confirm = reviewed(&app, &input(&open(&app).await, &picks)).await;
    let (status, done) = combined(&app, confirm).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    let (_, actions) = batch(&done);
    assert_eq!(
        (actions[0].1, actions[0].2),
        ("not_sent", "live_writes_off")
    );
    assert_eq!(web.requests.lock().unwrap().len(), 0);
}

/// The connection stands by then, and only the request itself is missing.
#[tokio::test]
async fn turning_live_writes_off_while_mailroom_connects_stops_the_request() {
    let web = https::fake(ACCEPTED, Duration::ZERO);
    let mail = Smtp::start(Mode::Accept, true);
    for method in ["one_click", "local_mail"] {
        let f = fixture(true);
        let mut fake = endpoints(Some(&mail), &web);
        let (dialed, seen) = (fake.network.dialed.clone(), mail.seen.clone());
        fake.revoked_when = Some(Box::new(move || {
            let asked = |command: &String| command == "DATA";
            !dialed.lock().unwrap().is_empty() || seen.lock().unwrap().commands.iter().any(asked)
        }));
        let app = app(&f, fake);
        let picks = [(&f.account, TEAM, OFFERS, method)];
        let confirm = reviewed(&app, &input(&open(&app).await, &picks)).await;
        let (status, done) = combined(&app, confirm).await;
        assert_eq!(status, StatusCode::OK, "{done}");
        let (_, actions) = batch(&done);
        let outcome = (actions[0].1, actions[0].2);
        assert_eq!(outcome, ("not_sent", "live_writes_off"), "{method}");
    }
    assert_eq!(web.requests.lock().unwrap().len(), 0);
    let seen = mail.finish();
    assert!(seen.commands.contains(&"DATA".to_owned()));
    assert!(seen.message.is_none());
}

/// The address of a request can say who unsubscribes.
#[tokio::test]
async fn turning_live_writes_off_while_mailroom_signs_in_keeps_the_address_private() {
    let web = https::fake(ACCEPTED, Duration::ZERO);
    let mail = Smtp::start(Mode::Accept, true);
    let f = fixture(true);
    let mut fake = endpoints(Some(&mail), &web);
    let seen = mail.seen.clone();
    fake.revoked_when = Some(Box::new(move || {
        let seen = seen.lock().unwrap();
        seen.commands.iter().any(|c| c.starts_with("AUTH"))
    }));
    let app = app(&f, fake);
    let picks = [(&f.account, TEAM, OFFERS, "local_mail")];
    let confirm = reviewed(&app, &input(&open(&app).await, &picks)).await;
    let (status, done) = combined(&app, confirm).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    let (_, actions) = batch(&done);
    let outcome = (actions[0].1, actions[0].2);
    assert_eq!(outcome, ("not_sent", "live_writes_off"));
    let last = mail.finish().commands.pop();
    assert_eq!(last.as_deref(), Some("AUTH PLAIN [checked]"));
}

#[tokio::test]
async fn removing_leftovers_spares_a_mute_the_user_created_later() {
    let f = fixture(true);
    let app = app(&f, handoff_endpoints());
    let view = open(&app).await;
    let mute = |method| input(&view, &[(&f.account, TEAM, OFFERS, method)]);
    let confirm = reviewed(&app, &mute("mute")).await;
    assert_eq!(combined(&app, confirm).await.0, StatusCode::OK);
    never_started(&f);
    let left = open(&app).await;
    let (shown, _) = batch(&left);
    assert_eq!(shown["leftovers"], true);
    for method in ["remove_mute", "mute"] {
        let confirm = reviewed(&app, &mute(method)).await;
        let (status, done) = combined(&app, confirm).await;
        assert_eq!(status, StatusCode::OK, "{done}");
    }
    let remove = json!({"action":"remove_leftovers","batch":shown["id"],"as_of":AS_OF});
    let (status, after) = combined(&app, remove).await;
    assert_eq!(status, StatusCode::OK, "{after}");
    let mutes = in_account(&after, &f.account)["mutes"].as_object().unwrap();
    assert_eq!(mutes.len(), 1);
    let batches = after["batches"].as_array().unwrap();
    assert!(batches.iter().all(|b| b["leftovers"] == false));
}

#[tokio::test]
async fn removing_leftovers_spares_the_same_record_of_a_later_batch() {
    let f = fixture(true);
    let app = app(&f, handoff_endpoints());
    let view = open(&app).await;
    let picks = [(&f.account, TEAM, OFFERS, "keep")];
    let confirm = reviewed(&app, &input(&view, &picks)).await;
    assert_eq!(combined(&app, confirm).await.0, StatusCode::OK);
    let path = f.root.path().join("data").join(BATCH_FILE);
    let read = || serde_json::from_slice::<Value>(&std::fs::read(&path).unwrap()).unwrap();
    let mut later = read()["batches"][0].clone();
    later["id"] = json!("later");
    never_started(&f);
    let mut journal = read();
    journal["batches"][0]["phase"] = json!("rollback_failed");
    journal["batches"].as_array_mut().unwrap().push(later);
    std::fs::write(&path, journal.to_string()).unwrap();

    let view = open(&app).await;
    let earlier = journal["batches"][0]["id"].clone();
    let batches = view["batches"].as_array().unwrap();
    assert!(batches.iter().all(|b| b["leftovers"] == false));
    let remove = json!({"action":"remove_leftovers","batch":earlier,"as_of":AS_OF});
    combined(&app, remove).await;
    let view = open(&app).await;
    let history = in_account(&view, &f.account)["history"].as_array().unwrap();
    assert_eq!(history[0]["claim"], "kept");
}

#[tokio::test]
async fn a_saved_account_never_keeps_what_a_lost_journal_proved() {
    let closed = Closed::new().await;
    for account in [&closed.f.account, &closed.second] {
        let store = closed.f.repo.store(account).unwrap();
        let mut saved = store.load_state().unwrap();
        super::super::subscription_run::Journal::read(&closed.f.repo)
            .complete(&account.id, &mut saved);
        store.save_state(&mut saved).unwrap();
    }
    std::fs::write(closed.journal(), b"{\"batches\":[{").unwrap();
    let view = open(&closed.app).await;
    for account in [&closed.f.account, &closed.second] {
        assert_eq!(
            in_account(&view, account)["history"][0]["claim"],
            "outcome_unknown"
        );
    }
}

#[tokio::test]
async fn an_approval_that_ends_while_a_batch_continues_stops_the_next_action() {
    let f = fixture(true);
    let web = https::fake(ACCEPTED, Duration::from_millis(700));
    let running = app(&f, endpoints(None, &web));
    let view = open(&running).await;
    let picks = [(TEAM, OFFERS), (ALIAS, OFFERS), (TEAM, UPDATES)]
        .map(|(address, list)| (&f.account, address, list, "one_click"));
    let confirm = reviewed(&running, &input(&view, &picks)).await;
    close_during(&f, &running, &web, confirm).await;
    // The approval ends within four seconds, while the shop is still answering
    // the first request of the continued batch.
    let slow = https::fake(ACCEPTED, Duration::from_millis(4200));
    let mut fake = endpoints(None, &slow);
    fake.timeouts.command = Duration::from_secs(10);
    let app = app(&f, fake);
    let approved = f.repo.store(&f.account).unwrap().load_state().unwrap();
    let approved = approved.unsubscribe.actions[0].events[0].at;
    let ends_soon = super::super::subscription_run::now() - 296;
    move_approvals(&f, &f.account, ends_soon - approved);
    let view = open(&app).await;
    let (status, done) = resume(&app, &batch(&view).0["id"]).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    let (_, actions) = batch(&done);
    assert_eq!(actions[1].1, "done");
    assert_eq!(
        (actions[2].1, actions[2].2),
        ("not_sent", "approval_expired")
    );
    assert_eq!(slow.requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn keep_and_a_request_for_one_list_never_go_together() {
    let f = fixture(true);
    let store = f.repo.store(&f.account).unwrap();
    let mut saved = store.load_state().unwrap();
    let folder = saved.census.folders.get_mut("INBOX").unwrap();
    let uid = folder.messages.keys().max().unwrap() + 1;
    let known =
        |m: &&crate::census::MessageRecord| m.headers.from[0].address == "news@shop.example";
    let mut renamed = folder.messages.values().find(known).unwrap().clone();
    renamed.uid = uid;
    for address in [
        renamed.headers.effective_sender.as_mut().unwrap(),
        &mut renamed.headers.from[0],
    ] {
        address.address = "hello@shop.example".into();
    }
    folder.messages.insert(uid, renamed);
    folder.live_uids.insert(uid);
    store.save_state(&mut saved).unwrap();
    drop(store);
    let app = app(&f, handoff_endpoints());
    let view = open(&app).await;
    let rows = in_account(&view, &f.account)["report"]["rows"]
        .as_array()
        .unwrap();
    let new = rows
        .iter()
        .find(|r| r["sender"] == "hello@shop.example")
        .unwrap();
    let old = rows
        .iter()
        .find(|r| {
            r["sender"] == "news@shop.example"
                && r["recipient"] == new["recipient"]
                && r["list_id"] == new["list_id"]
        })
        .unwrap();
    let mut both = input(&view, &[]);
    both["selections"] = json!([
        {"account":f.account.id,"subscription":new["id"],"method":"one_click"},
        {"account":f.account.id,"subscription":old["id"],"method":"keep"},
    ]);
    let (status, preview) = combined(&app, json!({"action":"preview","input":both})).await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    let mut aside = both["selections"][0].clone();
    aside["reason"] = json!("kept");
    assert_eq!(preview["set_aside"], json!([aside]));
    assert_eq!(
        preview["input"]["selections"],
        json!([both["selections"][1]])
    );
}

#[tokio::test]
async fn a_request_that_did_not_go_out_stays_open_until_the_user_decides() {
    let closed = Closed::new().await;
    let Closed { f, second, app, .. } = &closed;
    let view = open(app).await;
    let (shown, actions) = batch(&view);
    let (waiting, id) = (actions[1].0, shown["id"].clone());
    let list = &record(&view, waiting)["list"];
    let address = list["recipient"].as_str().unwrap();
    assert_eq!(standing(&view, 0).1, false);
    assert_eq!((standing(&view, 1).1, standing(&view, 1).2), (true, ""));

    // A changed unsubscribe link shows before the user continues.
    let account = [&f.account, second]
        .into_iter()
        .find(|a| *owner(&view, waiting) == json!(a.id))
        .unwrap();
    move_links(
        &f.repo,
        account,
        "https://shop.example/",
        "https://shop.example/new/",
    );
    let changed = open(app).await;
    assert_eq!(
        (standing(&changed, 1).1, standing(&changed, 1).2),
        (true, "changed")
    );
    move_links(
        &f.repo,
        account,
        "https://shop.example/new/",
        "https://shop.example/",
    );

    // The user stops the rest and leaves it.
    let stopped = Closed::new().await;
    for account in [&stopped.f.account, &stopped.second] {
        move_approvals(&stopped.f, account, -301);
    }
    let view = open(&stopped.app).await;
    let expired = batch(&view).1[1].0;
    assert_eq!(standing(&view, 1).1, true);
    let left = leave(&stopped.app, &view, expired).await;
    assert_eq!(standing(&left, 1).1, false);

    // A later Keep for the same list in the other account decides about it too.
    let other = if account.id == second.id {
        &f.account
    } else {
        second
    };
    let view = open(app).await;
    let keep = input(&view, &[(other, address, OFFERS, "keep")]);
    let keep = reviewed(app, &keep).await;
    let (status, kept) = combined(app, keep).await;
    assert_eq!(status, StatusCode::OK, "{kept}");
    let batches = kept["batches"].as_array().unwrap();
    let earlier = batches.iter().find(|b| b["id"] == id).unwrap();
    assert_eq!(earlier["actions"][1]["open"], false);
}

#[tokio::test]
async fn the_user_leaves_a_request_that_they_stopped() {
    let f = fixture(true);
    let web = https::fake(ACCEPTED, Duration::from_millis(400));
    let app = app(&f, endpoints(None, &web));
    let view = open(&app).await;
    let picks = [TEAM, ALIAS].map(|address| (&f.account, address, OFFERS, "one_click"));
    let confirm = reviewed(&app, &input(&view, &picks)).await;
    let run = tokio::spawn({
        let app = app.clone();
        async move { combined(&app, confirm).await }
    });
    let running = first_request(&app, &web).await;
    combined(&app, json!({"action":"cancel","batch":running["id"]})).await;
    let (_, done) = run.await.unwrap();
    let stopped = batch(&done).1[1].0;
    assert_eq!(standing(&done, 1).1, true);
    let left = leave(&app, &done, stopped).await;
    assert_eq!(standing(&left, 1).1, false);
}

#[tokio::test]
async fn the_lists_wait_for_a_running_scan_with_a_reason_the_page_knows() {
    let f = fixture(true);
    let web = https::fake(ACCEPTED, Duration::ZERO);
    let app = app(&f, endpoints(None, &web));
    let scan = super::super::controller::JobKind::Scan;
    app.accounts.reserve(scan).unwrap();
    let (status, body) = combined(&app, json!({"action":"open","as_of":AS_OF})).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["code"], "job_running");
    app.accounts.finish(Ok(()));
    open(&app).await;
}

#[tokio::test]
async fn late_mail_counts_for_the_whole_list_in_every_account() {
    const DAY: i64 = 86400;
    let f = fixture(true);
    let second = second_account(&f);
    let web = https::fake(ACCEPTED, Duration::ZERO);
    let app = app(&f, endpoints(None, &web));
    let now = super::super::subscription_run::now();
    let view = open(&app).await;
    let picks = [(&f.account, TEAM, OFFERS, "one_click")];
    let confirm = reviewed(&app, &input(&view, &picks)).await;
    assert_eq!(combined(&app, confirm).await.0, StatusCode::OK);
    move_approvals(&f, &f.account, -20 * DAY);
    let look = async || {
        let (_, view) = combined(&app, json!({"action":"open","as_of":now})).await;
        let (_, overview) = post(&app, "overview", json!({})).await;
        let recent = overview["recent_actions"].as_array().unwrap().iter();
        let recent = recent.clone().find(|a| a["subscription"].is_object());
        (view, recent.unwrap().clone())
    };
    let rows = |view: &Value| {
        let accounts = view["accounts"].as_array().unwrap();
        let rows = accounts
            .iter()
            .flat_map(|a| a["report"]["rows"].as_array().unwrap());
        let of_list = |r: &&Value| r["recipient"] == TEAM && r["list_id"] == OFFERS;
        rows.filter(of_list).cloned().collect::<Vec<_>>()
    };

    let (view, recent) = look().await;
    let request = in_account(&view, &f.account)["history"][0].clone();
    let quiet = rows(&view);
    assert_eq!(quiet.len(), 2);
    for row in &quiet {
        assert_eq!(row["list_key"], request["list_key"]);
        assert_eq!(row["follow_up"], "no_new_arrival");
        assert_eq!(row["follow_up_request"], request["id"]);
        assert_eq!(
            row["follow_up_from"],
            request["time"].as_i64().unwrap() + 14 * DAY
        );
    }
    assert_eq!(recent["subscription"]["late_mail"], false);
    assert_eq!(recent["subscription"]["needs_attention"], false);

    // The next message comes under another sender name, in the other account.
    edit_mail(&f.repo, &second, |messages| {
        let uid = messages.keys().max().unwrap() + 1;
        let known = messages.values().find(|m| {
            let evidence = |name: &str| m.headers.evidence.get(name).map(|v| v.join(""));
            evidence("delivered-to").as_deref() == Some(TEAM)
                && evidence("list-id").as_deref() == Some(OFFERS)
        });
        let mut late = known.unwrap().clone();
        late.uid = uid;
        late.headers.message_id_hash = Some("late".into());
        let arrived = chrono::DateTime::from_timestamp(now - DAY, 0).unwrap();
        late.internal_date = arrived.format("%d-%b-%Y %H:%M:%S +0000").to_string();
        for address in [
            late.headers.effective_sender.as_mut().unwrap(),
            &mut late.headers.from[0],
        ] {
            address.address = "hello@shop.example".into();
        }
        messages.insert(uid, late);
    });
    let (view, recent) = look().await;
    let late = rows(&view);
    assert_eq!(late.len(), 3);
    for row in &late {
        assert_eq!(row["list_key"], request["list_key"]);
        assert_eq!(row["follow_up"], "needs_attention", "{row}");
        assert_eq!(row["follow_up_request"], request["id"]);
    }
    assert_eq!(recent["subscription"]["late_mail"], true);
    assert_eq!(recent["subscription"]["needs_attention"], true);
}

/// What happens while the dialog is open.
pub(super) enum Meanwhile {
    Nothing,
    /// The unsubscribe links of an account change.
    LinksChange(Account),
    LiveWritesSwitch,
}
pub(super) type Asked = Arc<Mutex<Vec<Summary>>>;
/// Answers like the macOS dialog and keeps what it was asked.
struct Dialog {
    app: std::sync::Weak<AppState>,
    asked: Asked,
    answers: Outcome,
    meanwhile: Meanwhile,
}
impl crate::confirmation::dialog::Dialog for Dialog {
    fn ask(&self, summary: &Summary, _: Duration) -> Result<Outcome, String> {
        self.asked.lock().unwrap().push(summary.clone());
        let app = self.app.upgrade().unwrap();
        let accounts = &app.accounts;
        assert!(
            accounts.operation.try_lock().is_ok(),
            "an open dialog blocks nothing else"
        );
        let (done, local) = std::sync::mpsc::channel();
        let other = Arc::clone(&app);
        std::thread::spawn(move || done.send(other.accounts.ask_outside("a local choice")));
        let local = local.recv_timeout(Duration::from_secs(10));
        assert_eq!(local, Ok(Ok(())), "a local choice does not wait");
        match &self.meanwhile {
            Meanwhile::Nothing => {}
            Meanwhile::LinksChange(account) => {
                let repo = accounts.repository().unwrap();
                let (from, to) = ("https://shop.example/", "https://shop.example/new/");
                move_links(&repo, account, from, to);
            }
            Meanwhile::LiveWritesSwitch => {
                accounts.set_live_writes(false);
                accounts.set_live_writes(true);
            }
        }
        Ok(self.answers)
    }
}
/// The app with a macOS dialog, like an installed Mailroom.
pub(super) fn with_dialog(mut app: Arc<AppState>) -> Arc<AppState> {
    Arc::get_mut(&mut app).unwrap().accounts.outside = Some(Outside {
        offered: Mutex::new(crate::confirmation::Boundary::dialog()),
        dialog: Mutex::new(Box::new(crate::confirmation::dialog::SystemDialog::new())),
    });
    app
}
/// Lets the dialog of `app` answer like this from now on.
pub(super) fn answers(app: &Arc<AppState>, asked: &Asked, answers: Outcome, meanwhile: Meanwhile) {
    let outside = app.accounts.outside.as_ref().unwrap();
    *outside.dialog.lock().unwrap() = Box::new(Dialog {
        app: Arc::downgrade(app),
        asked: Arc::clone(asked),
        answers,
        meanwhile,
    });
}

#[tokio::test]
async fn a_batch_that_contacts_someone_asks_in_the_dialog_and_a_local_one_does_not() {
    let f = fixture(true);
    let web = https::fake(ACCEPTED, Duration::ZERO);
    let asked = Asked::default();
    let app = with_dialog(app(&f, endpoints(None, &web)));
    let answer = |outcome, meanwhile| answers(&app, &asked, outcome, meanwhile);
    let requests = || web.requests.lock().unwrap().len();
    let picks = [
        (&f.account, TEAM, OFFERS, "one_click"),
        (&f.account, TEAM, UPDATES, "keep"),
    ];

    answer(Outcome::Cancelled, Meanwhile::Nothing);
    let confirm = reviewed(&app, &input(&open(&app).await, &picks)).await;
    let (status, refused) = combined(&app, confirm.clone()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused["code"], "approval_cancelled");
    let lines = asked.lock().unwrap()[0].en.actions.clone();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].contains("offers.shop.example") || lines[1].contains("offers.shop.example"));

    answer(Outcome::Approved, Meanwhile::Nothing);
    let (status, _) = combined(&app, confirm).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "asked once");
    assert_eq!(asked.lock().unwrap().len(), 1);

    answer(Outcome::Approved, Meanwhile::LinksChange(f.account.clone()));
    let confirm = reviewed(&app, &input(&open(&app).await, &picks)).await;
    let (_, stopped) = combined(&app, confirm).await;
    assert_eq!(stopped["set_aside"][0]["reason"], "changed", "{stopped}");
    assert_eq!(open(&app).await["batches"], json!([]));
    assert_eq!(requests(), 0);

    answer(Outcome::Approved, Meanwhile::Nothing);
    let keep = reviewed(&app, &input(&open(&app).await, &picks[1..])).await;
    assert_eq!(combined(&app, keep).await.0, StatusCode::OK);
    let count = asked.lock().unwrap().len();
    assert_eq!(count, 2, "a local choice needs no dialog");
    let ask = reviewed(&app, &input(&open(&app).await, &picks[..1])).await;
    assert_eq!(combined(&app, ask).await.0, StatusCode::OK);
    assert_eq!((asked.lock().unwrap().len(), requests()), (3, 1));
}

#[tokio::test]
async fn switching_live_writes_while_the_dialog_is_open_needs_a_fresh_review() {
    let f = fixture(true);
    let web = https::fake(ACCEPTED, Duration::ZERO);
    let app = with_dialog(app(&f, endpoints(None, &web)));
    app.accounts.set_live_writes(true);
    let asked = Asked::default();
    let switch = Meanwhile::LiveWritesSwitch;
    answers(&app, &asked, Outcome::Approved, switch);
    let pick = [(&f.account, TEAM, OFFERS, "one_click")];
    let confirm = reviewed(&app, &input(&open(&app).await, &pick)).await;
    let (_, answer) = combined(&app, confirm).await;
    assert_eq!(asked.lock().unwrap().len(), 1);
    assert_eq!(answer["set_aside"], json!([]), "{answer}");
    assert!(answer["review"]["receipt"].is_string(), "{answer}");
    assert_eq!(open(&app).await["batches"], json!([]));
    assert_eq!(web.requests.lock().unwrap().len(), 0);
}

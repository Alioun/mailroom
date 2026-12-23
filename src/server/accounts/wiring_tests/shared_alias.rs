//! One request for a list that an alias forwards to two accounts, through the route.
use super::{
    subscription_batches::{input, open, *},
    *,
};
use crate::{
    acquisition::KeySlot,
    server::accounts::subscription_run::now,
    unsubscribe::{
        batch::{BatchPhase, Progress, load_batches, save_batches},
        events::{Source, Step},
        setup::record_forwarding,
    },
};
use serde_json::Value;

const SECOND: &str = "second@example.test";
const HOUR: i64 = 3600;

pub(super) fn change(
    f: &Fixture,
    account: &Account,
    change: impl FnOnce(&mut crate::census::AccountState),
) {
    let store = f.repo.store(account).unwrap();
    let mut saved = store.load_state().unwrap();
    change(&mut saved);
    store.save_state(&mut saved).unwrap();
}
/// Saves what a check at `at` through `account` found: where `ALIAS` forwards.
fn checked(f: &Fixture, account: &Account, forwards_to: &[&str], at: i64) {
    let to = forwards_to.iter().map(|to| to.to_string()).collect();
    change(f, account, |saved| {
        record_forwarding(saved, &[(ALIAS.into(), to)].into(), KeySlot::A, at);
    });
}
/// Delivers one mail of the list through `ALIAS` at `at`.
fn delivered(f: &Fixture, account: &Account, at: i64) {
    let at = chrono::DateTime::from_timestamp(at, 0).unwrap();
    change(f, account, |saved| {
        let inbox = saved.census.folders.get_mut("INBOX").unwrap();
        inbox.messages.get_mut(&30).unwrap().internal_date =
            at.format("%d-%b-%Y %H:%M:%S +0000").to_string();
    });
}
/// Delivers the mail of `ALIAS` as SimpleLogin relays it: to the account's login, with
/// the sender's list under another name. Every second message belongs to `UPDATES`.
fn relayed(f: &Fixture, account: &Account) {
    change(f, account, |saved| {
        let inbox = saved.census.folders.get_mut("INBOX").unwrap();
        for (uid, m) in inbox.messages.range_mut(21..=30) {
            let h = &mut m.headers;
            h.delivered_to[0].address = account.login.clone();
            h.evidence.remove("list-id").unwrap();
            let list = if uid % 2 == 0 { OFFERS } else { UPDATES };
            let link = h.evidence["list-unsubscribe"].clone();
            let offer = h.evidence["list-unsubscribe-post"].clone();
            let own = |name: &str| format!("x-simplelogin-{name}");
            h.evidence.extend([
                (own("envelope-to"), vec![ALIAS.into()]),
                (own("original-list-id"), vec![list.into()]),
                (own("original-list-unsubscribe"), link),
                (own("original-list-unsubscribe-post"), offer),
            ]);
        }
    });
}
/// Two accounts behind `ALIAS`, as the last check found them an hour ago.
struct Both {
    f: Fixture,
    second: Account,
    web: https::Fake,
    app: Arc<AppState>,
}
impl Both {
    fn new(delay: Duration) -> Self {
        let f = fixture(true);
        let second = second_account(&f);
        checked(&f, &f.account, &[LOGIN, SECOND], now() - HOUR);
        let web = https::fake(ACCEPTED, delay);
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
    /// In the order that Mailroom goes through them.
    fn accounts(&self) -> [&Account; 2] {
        let mut accounts = [&self.f.account, &self.second];
        accounts.sort_by(|a, b| a.id.as_str().cmp(b.id.as_str()));
        accounts
    }
    fn names(&self) -> Value {
        self.accounts()
            .map(|a| json!({"account":a.id,"login":a.login}))
            .into_iter()
            .collect()
    }
}
/// Every action in `picks`, after the shared request selected in `account`.
fn with_shared(view: &Value, account: &Account, picks: &[Pick<'_>]) -> Value {
    let members = offer(view)["accounts"].as_array().unwrap();
    let own = members.iter().find(|m| m["account"] == json!(account.id));
    let shared = json!({"account":account.id,"subscription":own.unwrap()["subscription"],"method":"one_click","shared":true});
    let mut input = input(view, picks);
    (input["selections"].as_array_mut().unwrap()).insert(0, shared);
    input
}
/// The shared request for `OFFERS` at `ALIAS`.
fn offer(view: &Value) -> &Value {
    let offers = view["shared"].as_array().unwrap();
    let offer = offers
        .iter()
        .find(|o| o["list_id"] == "offers.shop.example");
    offer.unwrap_or_else(|| panic!("{offers:?}"))
}
fn requests_of(view: &Value, account: &Account) -> bool {
    let row = subscription(in_account(view, account), ALIAS, OFFERS);
    (row["methods"].as_array().unwrap()).contains(&json!("one_click"))
}
/// Each account's copy of the only shared request.
fn copies(both: &Both, view: &Value) -> [Value; 2] {
    both.accounts().map(|account| {
        let history = in_account(view, account)["history"].as_array().unwrap();
        let mut copies = history.iter().filter(|r| r["shared"].is_object());
        let copy = copies.next().unwrap().clone();
        assert!(copies.next().is_none());
        copy
    })
}
fn claims(copies: &[Value; 2]) -> [&str; 2] {
    copies.each_ref().map(|c| c["claim"].as_str().unwrap())
}
/// The ID and the methods of the shared request in `overview`.
async fn recent(both: &Both) -> Vec<Value> {
    let (_, overview) = post(&both.app, "overview", json!({})).await;
    let recent = overview["recent_actions"].as_array().unwrap().iter();
    let shared = recent.filter(|a| a["subscription"]["accounts"].is_array());
    shared.map(|a| a["subscription"].clone()).collect()
}
async fn confirmed(app: &Arc<AppState>, input: &Value) -> Value {
    let (status, done) = combined(app, reviewed(app, input).await).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    done
}

#[tokio::test]
async fn one_request_leaves_and_both_accounts_record_it() {
    let both = Both::new(Duration::ZERO);
    let view = open(&both.app).await;
    let shared = offer(&view);
    assert_eq!(shared["withheld"], json!(null));
    assert_eq!(shared["methods"][0], "one_click");
    for (i, account) in both.accounts().into_iter().enumerate() {
        let row = subscription(in_account(&view, account), ALIAS, OFFERS);
        assert_eq!(row["shared"], shared["id"]);
        assert_eq!(shared["accounts"][i]["subscription"], row["id"]);
        assert_eq!(shared["accounts"][i]["login"], account.login);
        assert!(
            !requests_of(&view, account),
            "the shared request replaces it"
        );
    }

    // An account's own request to the same list and alias never joins the review.
    let own = (&both.second, ALIAS, OFFERS, "one_click");
    let filed = (&both.second, TEAM, UPDATES, "mute");
    let selected = with_shared(&view, &both.f.account, &[filed]);
    let mut asked = selected.clone();
    let own = input(&view, &[own])["selections"][0].clone();
    asked["selections"]
        .as_array_mut()
        .unwrap()
        .push(own.clone());
    let (status, preview) = combined(&both.app, json!({"action":"preview","input":asked})).await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert_eq!(preview["set_aside"][0]["subscription"], own["subscription"]);
    assert_eq!(preview["set_aside"][0]["reason"], "unavailable");
    let plans = preview["previews"].as_array().unwrap().iter();
    let plans: Vec<_> = plans.map(|p| p["actions"].as_array().unwrap()).collect();
    let mut logins = Vec::new();
    for action in plans
        .into_iter()
        .flatten()
        .filter(|a| a["shared"].is_object())
    {
        assert_eq!(action["shared"]["accounts"], both.names());
        logins.push(action["account"].clone());
    }
    assert_eq!(logins.len(), 2, "each account reviews its own copy");

    let done = confirmed(&both.app, &selected).await;
    assert_eq!(both.requests(), 1);
    let saved = copies(&both, &done);
    assert_eq!(saved[0]["id"], saved[1]["id"]);
    assert_eq!(claims(&saved), ["accepted_for_processing"; 2]);
    let events = |account| {
        let saved = both.f.repo.store(account).unwrap().load_state().unwrap();
        let mut actions = saved.unsubscribe.actions.into_iter();
        actions.find(|a| a.shared.is_some()).unwrap().events
    };
    assert_eq!(events(&both.f.account), events(&both.second));
    let recent = recent(&both).await;
    assert_eq!(recent.len(), 1, "one action, not one for each account");
    assert_eq!(recent[0]["accounts"], both.names());

    // Removing one account leaves the other account's copy as it was.
    let effects = both.f.root.path().join("mailboxes");
    let forget = both
        .f
        .repo
        .forget_preview(&both.second.id, &effects)
        .unwrap();
    (both.f.repo)
        .forget(&both.second.id, &effects, &forget, true)
        .unwrap();
    let view = open(&both.app).await;
    let left = record(&view, saved[0]["id"].as_str().unwrap());
    assert_eq!(left["shared"]["accounts"], both.names());
    assert_eq!(left["claim"], "accepted_for_processing");
}

#[tokio::test]
async fn a_crash_during_the_request_leaves_it_unknown_in_both_accounts() {
    let both = Both::new(Duration::from_millis(700));
    let view = open(&both.app).await;
    let confirm = reviewed(&both.app, &with_shared(&view, &both.second, &[])).await;
    close_during(&both.f, &both.app, &both.web, confirm).await;
    let app = app(&both.f, endpoints(None, &both.web));

    let view = open(&app).await;
    let saved = copies(&both, &view);
    assert_eq!(claims(&saved), ["outcome_unknown"; 2]);
    let (shown, _) = batch(&view);
    assert!(continues(shown).is_empty());
    assert_eq!(
        resume(&app, &shown["id"]).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    // Each account counts its copy, and the workspace counts the request once.
    let (_, overview) = post(&app, "overview", json!({})).await;
    let rows = overview["accounts"].as_array().unwrap().iter();
    let each: Vec<_> = rows.map(|r| r["uncertain_actions"].clone()).collect();
    assert_eq!(each, [1, 1]);
    assert_eq!(overview["uncertain_actions"], 1);
    // It blocks the list at this address in both accounts, and nothing else.
    assert_eq!(offer(&view)["withheld"], "earlier_request");
    assert_eq!(offer(&view)["blocked_by"], json!([saved[0]["id"]]));
    for account in both.accounts() {
        assert!(!requests_of(&view, account));
        let row = subscription(in_account(&view, account), TEAM, OFFERS);
        assert!(
            row["methods"]
                .as_array()
                .unwrap()
                .contains(&json!("one_click"))
        );
    }
    let again = with_shared(&view, &both.f.account, &[]);
    let (status, refused) = combined(&app, json!({"action":"preview","input":again})).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused["set_aside"][0]["reason"], "earlier_request");

    let mark = json!({"action":"resolve","account":both.second.id,"entry":saved[0]["id"],"resolution":"not_sent","as_of":AS_OF});
    let (status, marked) = combined(&app, mark).await;
    assert_eq!(status, StatusCode::OK, "{marked}");
    assert_eq!(claims(&copies(&both, &marked)), ["marked_not_sent"; 2]);
    assert_eq!(offer(&marked)["withheld"], json!(null));
    assert_eq!(both.requests(), 1);
}

#[tokio::test]
async fn a_crash_between_the_two_saves_completes_the_other_copy() {
    let both = Both::new(Duration::ZERO);
    let view = open(&both.app).await;
    confirmed(&both.app, &with_shared(&view, &both.f.account, &[])).await;
    // The second account and the journal are as they were during the request.
    change(&both.f, &both.second, |saved| {
        saved.unsubscribe.actions[0].events.pop();
    });
    let data = both.f.root.path().join("data");
    let mut journal = load_batches(&data).unwrap();
    journal.batches[0].phase = BatchPhase::Executing;
    for action in &mut journal.batches[0].actions {
        action.progress = Progress::Started;
    }
    save_batches(&data, &journal).unwrap();

    // A view that saves nothing already shows the one result.
    let recent = recent(&both).await;
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0]["claim"], "accepted_for_processing");
    let view = open(&both.app).await;
    assert_eq!(
        claims(&copies(&both, &view)),
        ["accepted_for_processing"; 2]
    );
    let saved = both
        .f
        .repo
        .store(&both.second)
        .unwrap()
        .load_state()
        .unwrap();
    let last = saved.unsubscribe.actions[0].events.last().unwrap();
    assert_eq!(last.step, Step::Answered { code: 202 });
    assert_eq!(last.source, Source::ListOperator);
    assert_eq!(both.requests(), 1, "the comparison contacts nobody");
}

#[tokio::test]
async fn copies_that_disagree_show_both_versions_until_the_user_marks_them() {
    let both = Both::new(Duration::ZERO);
    let view = open(&both.app).await;
    let done = confirmed(&both.app, &with_shared(&view, &both.f.account, &[])).await;
    let id = copies(&both, &done)[0]["id"].clone();
    change(&both.f, &both.second, |saved| {
        let last = saved.unsubscribe.actions[0].events.last_mut().unwrap();
        last.step = Step::Answered { code: 503 };
    });

    let view = open(&both.app).await;
    let saved = copies(&both, &view);
    assert_eq!(claims(&saved), ["outcome_unknown"; 2]);
    for copy in &saved {
        let versions = copy["versions"].as_array().unwrap();
        let versions: Vec<_> = versions
            .iter()
            .map(|v| (v["login"].as_str().unwrap(), v["claim"].as_str().unwrap()))
            .collect();
        let expected = both.accounts().map(|a| match a.login.as_str() {
            LOGIN => (LOGIN, "accepted_for_processing"),
            _ => (SECOND, "server_error"),
        });
        assert_eq!(versions, expected);
        assert_eq!(copy["needs_attention"], true);
    }
    assert_eq!(offer(&view)["withheld"], "earlier_request");
    assert_eq!(recent(&both).await[0]["claim"], "outcome_unknown");

    let mark = json!({"action":"resolve","account":both.f.account.id,"entry":id,"resolution":"sent","as_of":AS_OF});
    let (status, marked) = combined(&both.app, mark).await;
    assert_eq!(status, StatusCode::OK, "{marked}");
    let saved = copies(&both, &marked);
    assert_eq!(claims(&saved), ["marked_sent"; 2]);
    assert!(saved.iter().all(|copy| copy["versions"].is_null()));
    assert_eq!(both.requests(), 1);
}

#[tokio::test]
async fn a_shared_request_that_never_started_continues_once_or_is_cancelled_in_both() {
    // `true`: Mailroom closes during the request before it. `false`: the user cancels then.
    for closes in [true, false] {
        let both = Both::new(Duration::from_millis(700));
        let view = open(&both.app).await;
        // The account that goes first also sends the shared request, after its own.
        let [first, _] = both.accounts();
        let own = (first, TEAM, OFFERS, "one_click");
        let confirm = reviewed(&both.app, &with_shared(&view, first, &[own])).await;
        if closes {
            close_during(&both.f, &both.app, &both.web, confirm).await;
            let app = app(&both.f, endpoints(None, &both.web));
            let view = open(&app).await;
            let saved = copies(&both, &view);
            let (shown, _) = batch(&view);
            assert_eq!(claims(&saved), ["not_started"; 2]);
            let (status, done) = resume(&app, &shown["id"]).await;
            assert_eq!(status, StatusCode::OK, "{done}");
            assert_eq!(
                claims(&copies(&both, &done)),
                ["accepted_for_processing"; 2]
            );
            assert_eq!(both.requests(), 2);
            assert_eq!(
                resume(&app, &shown["id"]).await.0,
                StatusCode::UNPROCESSABLE_ENTITY
            );
        } else {
            let run = tokio::spawn({
                let app = both.app.clone();
                async move { combined(&app, confirm).await }
            });
            let running = first_request(&both.app, &both.web).await;
            let cancel = json!({"action":"cancel","batch":running["id"]});
            assert_eq!(combined(&both.app, cancel).await.0, StatusCode::OK);
            let (_, done) = run.await.unwrap();
            assert_eq!(claims(&copies(&both, &done)), ["not_sent"; 2]);
            assert_eq!(both.requests(), 1);
        }
    }
}

#[tokio::test]
async fn leaving_a_shared_request_out_settles_the_older_one_in_both_accounts() {
    let both = Both::new(Duration::from_millis(700));
    let [first, other] = both.accounts();
    let view = open(&both.app).await;
    let own = (first, TEAM, OFFERS, "one_click");
    let confirm = reviewed(&both.app, &with_shared(&view, first, &[own])).await;
    close_during(&both.f, &both.app, &both.web, confirm).await;
    let app = app(&both.f, endpoints(None, &both.web));
    let view = open(&app).await;
    let older = copies(&both, &view)[0]["id"].clone();

    // The same request, reviewed again, does not go out either.
    let own = (first, TEAM, UPDATES, "one_click");
    let confirm = reviewed(&app, &with_shared(&view, first, &[own])).await;
    close_during(&both.f, &app, &both.web, confirm).await;
    let view = open(&app).await;
    let shared = |view: &Value, account: &Account| -> Vec<Value> {
        let history = in_account(view, account)["history"].as_array().unwrap();
        let shared = history.iter().filter(|r| r["shared"].is_object());
        shared.cloned().collect()
    };
    let newer = shared(&view, other).into_iter().find(|r| r["id"] != older);
    let newer = newer.unwrap()["id"].clone();
    let leave = json!({"action":"dismiss","account":other.id,"entry":newer,"as_of":AS_OF});
    // Leaving it out twice changes nothing more.
    for _ in 0..2 {
        let (status, view) = combined(&app, leave.clone()).await;
        assert_eq!(status, StatusCode::OK, "{view}");
        for account in both.accounts() {
            let copies = shared(&view, account);
            assert_eq!(copies.len(), 2);
            for copy in copies {
                assert_eq!(copy["claim"], "not_sent");
                assert_eq!(copy["needs_attention"], false);
                assert_eq!(copy["events"].as_array().unwrap().len(), 3);
            }
        }
        let batches = view["batches"].as_array().unwrap();
        assert!(batches.iter().all(|batch| continues(batch).is_empty()));
    }
    assert_eq!(both.requests(), 2, "only the two requests before them");
}

#[tokio::test]
async fn keep_in_the_other_account_sets_only_the_shared_request_aside() {
    let both = Both::new(Duration::ZERO);
    let view = open(&both.app).await;
    let filed = (&both.f.account, ALIAS, OFFERS, "mute");
    let selected = with_shared(&view, &both.f.account, &[filed]);
    let confirm = reviewed(&both.app, &selected).await;
    let keep = input(&view, &[(&both.second, ALIAS, OFFERS, "keep")]);
    confirmed(&both.app, &keep).await;

    let (status, changed) = combined(&both.app, confirm).await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    let mut aside = selected["selections"][0].clone();
    aside["reason"] = json!("kept");
    aside["withheld"] = json!("kept");
    assert_eq!(changed["set_aside"], json!([aside]));
    let review = &changed["review"];
    let (status, done) = combined(&both.app, combined_confirm(&review["input"], review)).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    let history = in_account(&done, &both.f.account)["history"]
        .as_array()
        .unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0]["claim"], "rule_saved");
    assert_eq!(
        offer(&done)["kept_in"],
        json!([{"account":both.second.id,"login":SECOND}])
    );
    assert_eq!(both.requests(), 0);
}

#[tokio::test]
async fn an_unproven_forwarding_withholds_the_shared_request_and_nothing_else() {
    let day = 24 * HOUR;
    type Check<'a> = (bool, &'a [&'a str], i64);
    let cases: [(&str, &[Check<'_>]); 5] = [
        ("not_connected", &[]),
        ("check_too_old", &[(true, &[LOGIN, SECOND], day + HOUR)]),
        // Each account has its own key, and one of the checks missed a change.
        (
            "records_disagree",
            &[(true, &[LOGIN, SECOND], HOUR), (false, &[LOGIN], 2 * HOUR)],
        ),
        // Similar addresses are other mailboxes.
        (
            "one_account",
            &[(true, &[LOGIN, "second+news@example.test"], HOUR)],
        ),
        ("not_listed", &[(true, &[], HOUR)]),
    ];
    let web = https::fake(ACCEPTED, Duration::ZERO);
    let f = fixture(true);
    let second = second_account(&f);
    for (reason, checks) in cases {
        for account in [&f.account, &second] {
            change(&f, account, |saved| saved.setup = Default::default());
        }
        for (first, to, ago) in checks {
            let account = if *first { &f.account } else { &second };
            if reason == "not_listed" {
                change(&f, account, |saved| {
                    record_forwarding(saved, &Default::default(), KeySlot::A, now() - ago);
                });
            } else {
                checked(&f, account, to, now() - ago);
            }
        }
        let app = app(&f, endpoints(None, &web));
        let view = open(&app).await;
        assert_eq!(offer(&view)["withheld"], reason);
        assert_eq!(offer(&view)["methods"], json!([]));
        assert!(requests_of(&view, &f.account), "{reason}");
        assert!(requests_of(&view, &second), "{reason}");
        let shared = with_shared(&view, &f.account, &[(&f.account, TEAM, UPDATES, "keep")]);
        let (status, preview) = combined(&app, json!({"action":"preview","input":shared})).await;
        assert_eq!(status, StatusCode::OK, "{preview}");
        assert_eq!(preview["set_aside"][0]["withheld"], reason);
        assert_eq!(preview["set_aside"][0]["reason"], "unavailable");
    }
}

#[tokio::test]
async fn a_forwarding_change_waits_for_mail_in_both_accounts_and_lifts_the_old_keep() {
    let both = Both::new(Duration::ZERO);
    let third = account(&both.f, "third@example.test");
    let every = [LOGIN, SECOND, "third@example.test"];
    checked(&both.f, &both.f.account, &every, now() - 5 * HOUR);
    change(&both.f, &both.f.account, |saved| {
        // The check of `Both::new` never happened here.
        let records = saved.setup.forwarding.get_mut(ALIAS).unwrap();
        records.retain(|r| r.forwards_to.len() == 3);
    });
    let view = open(&both.app).await;
    assert_eq!(offer(&view)["withheld"], json!(null));
    assert_eq!(offer(&view)["accounts"].as_array().unwrap().len(), 3);
    let keep = input(&view, &[(&third, ALIAS, OFFERS, "keep")]);
    let kept = confirmed(&both.app, &keep).await;
    assert_eq!(offer(&kept)["withheld"], "kept");

    let left = [LOGIN, SECOND, "zoe@elsewhere.example"];
    checked(&both.f, &both.f.account, &left, now() - 2 * HOUR);
    delivered(&both.f, &both.f.account, now() - HOUR);
    let view = open(&both.app).await;
    let changed = offer(&view);
    assert_eq!(changed["withheld"], "forwarding_changed");
    assert_eq!(changed["forwarding"]["forwards_to"], json!(left));
    assert_eq!(changed["forwarding"]["before"]["forwards_to"], json!(every));

    delivered(&both.f, &both.second, now() - HOUR);
    let view = open(&both.app).await;
    let third_name = json!([{"account":third.id,"login":third.login}]);
    assert_eq!(offer(&view)["withheld"], json!(null));
    let key = subscription(in_account(&view, &third), ALIAS, OFFERS)["list_key"].clone();
    let everyone = &view["reaches"][key.as_str().unwrap()];
    assert_eq!(everyone["accounts"], both.names());
    assert_eq!(
        everyone["other_mailboxes"],
        json!(["zoe@elsewhere.example"])
    );
    let history = &in_account(&view, &third)["history"];
    assert_eq!(history[0]["claim"], "kept", "the choice stays saved");
    let selected = with_shared(&view, &both.f.account, &[]);
    let (_, preview) = combined(&both.app, json!({"action":"preview","input":selected})).await;
    let action = &preview["previews"][0]["actions"][0];
    assert_eq!(action["lifted_keeps"], third_name);
    let asked = preview["confirmation"]["display"].as_str().unwrap();
    for named in [
        r#"for everyone who reads "zoe@elsewhere.example""#,
        "third@example.test set it to Keep",
    ] {
        assert!(asked.contains(named), "{asked}");
    }

    // It blocks again when the forwarding returns.
    checked(&both.f, &both.f.account, &every, now() - HOUR / 2);
    for account in [&both.f.account, &both.second, &third] {
        delivered(&both.f, account, now() - HOUR / 4);
    }
    let (_, refused) = combined(&both.app, combined_confirm(&selected, &preview)).await;
    assert_eq!(refused["set_aside"][0]["reason"], "kept");
    assert_eq!(both.requests(), 0);
}

#[tokio::test]
async fn an_approval_for_one_account_never_stops_the_list_in_two() {
    let both = Both::new(Duration::from_millis(700));
    change(&both.f, &both.f.account, |saved| {
        saved.setup.forwarding.clear()
    });
    checked(&both.f, &both.f.account, &[LOGIN], now() - 3 * HOUR);
    let view = open(&both.app).await;
    let picks = [TEAM, ALIAS].map(|address| (&both.f.account, address, OFFERS, "one_click"));
    let approved = input(&view, &picks);
    let confirm = reviewed(&both.app, &approved).await;
    close_during(&both.f, &both.app, &both.web, confirm.clone()).await;

    // The alias now also delivers to the second account, which has no mail since.
    checked(&both.f, &both.f.account, &[LOGIN, SECOND], now() - HOUR);
    delivered(&both.f, &both.f.account, now() - HOUR / 2);
    let app = app(&both.f, endpoints(None, &both.web));
    let view = open(&app).await;
    assert_eq!(offer(&view)["withheld"], "forwarding_changed");
    let row = subscription(in_account(&view, &both.f.account), ALIAS, OFFERS);
    assert_eq!(row["request_withheld"], "forwarding_changed");
    assert!(!requests_of(&view, &both.f.account));
    let (shown, _) = batch(&view);
    assert_eq!(shown["actions"][1]["state"], "waiting");
    assert_eq!(shown["actions"][1]["changed"], "unavailable");
    let (status, refused) = resume(&app, &shown["id"]).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(both.requests(), 1, "only the request for the other address");

    let again = input(&view, &picks[1..]);
    let (_, refused) = combined(&app, json!({"action":"preview","input":again})).await;
    assert_eq!(refused["set_aside"][0]["withheld"], "forwarding_changed");
}

#[tokio::test]
async fn an_approval_for_one_account_names_everyone_else_behind_the_alias() {
    let family = "family@example.test";
    for connected in [1, 2] {
        let web = https::fake(ACCEPTED, Duration::from_millis(700));
        let f = fixture(true);
        if connected == 2 {
            second_account(&f);
        }
        checked(&f, &f.account, &[LOGIN, family], now() - HOUR);
        let app = self::app(&f, endpoints(None, &web));
        let view = open(&app).await;
        let actions = |preview: &Value| preview["previews"][0]["actions"].clone();
        let everyone = json!({
            "accounts": [{"account": f.account.id, "login": LOGIN}],
            "other_mailboxes": [family],
        });
        for method in ["one_click", "browser_preparation"] {
            let one = input(&view, &[(&f.account, ALIAS, OFFERS, method)]);
            let (_, preview) = combined(&app, json!({"action":"preview","input":one})).await;
            let shown = &actions(&preview)[0];
            assert_eq!(shown["reaches"], everyone, "{method}: {preview}");
            assert!(shown["shared"].is_null());
            let asked = preview["confirmation"]["display"].as_str().unwrap();
            let named = format!("for {LOGIN} and for everyone who reads {family:?}");
            assert!(asked.contains(&named), "{asked}");
        }
        // An address without a check and a choice on this Mac name nobody else.
        let others = [
            (&f.account, TEAM, OFFERS, "one_click"),
            (&f.account, ALIAS, OFFERS, "keep"),
        ];
        for pick in others {
            let one = input(&view, &[pick]);
            let (_, preview) = combined(&app, json!({"action":"preview","input":one})).await;
            assert!(actions(&preview)[0]["reaches"].is_null(), "{preview}");
        }

        // The approval covers these mailboxes only.
        let picks = [TEAM, ALIAS].map(|address| (&f.account, address, OFFERS, "one_click"));
        let confirm = reviewed(&app, &input(&view, &picks)).await;
        close_during(&f, &app, &web, confirm).await;
        let app = self::app(&f, endpoints(None, &web));
        assert_eq!(continues(batch(&open(&app).await).0).len(), 1);
        let more = [LOGIN, family, "zoe@elsewhere.example"];
        checked(&f, &f.account, &more, now() - HOUR / 2);
        let view = open(&app).await;
        let (shown, _) = batch(&view);
        assert!(continues(shown).is_empty(), "{shown}");
        assert_eq!(shown["actions"][1]["changed"], "changed");
    }
}

#[tokio::test]
async fn the_made_up_alias_shares_a_request_that_contacts_nothing() {
    let f = fixture(true);
    let second = second_account(&f);
    let mut app = AppState::new(true);
    app.accounts.source = AccountSource::Synthetic {
        accounts: f.repo.clone(),
        _directory: tempfile::tempdir().unwrap(),
        mailboxes: f.root.path().join("mailboxes"),
    };
    app.accounts.installed_ledger =
        Some(crate::ledger::InstalledLedger::install(f.root.path().join("ledger")).unwrap());
    let app = Arc::new(app);
    assert_eq!(offer(&open(&app).await)["withheld"], "not_connected");
    let connect = json!({"account":f.account.id,"command":{"action":"connect_alias_provider","key":"invented"}});
    let (status, setup) = post(&app, "subscription-setup", connect).await;
    assert_eq!(status, StatusCode::OK, "{setup}");
    let view = open(&app).await;
    assert_eq!(offer(&view)["withheld"], json!(null));

    // A filing rule belongs to one account and leaves the shared request alone.
    let mut file = input(&view, &[(&f.account, ALIAS, OFFERS, "file")]);
    file["selections"][0]["filing"] = json!({"destination":"Newsletters","create":true});
    let view = confirmed(&app, &file).await;
    let rules = |account| in_account(&view, account)["filing"]["rules"].clone();
    assert_eq!(rules(&f.account)[0]["recipient"], ALIAS, "{view}");
    assert_eq!(rules(&second), json!([]));
    assert_eq!(offer(&view)["withheld"], json!(null));
    let done = confirmed(&app, &with_shared(&view, &f.account, &[])).await;
    for account in [&f.account, &second] {
        let history = in_account(&done, account)["history"].as_array().unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0]["claim"], "accepted_for_processing");
        assert_eq!(history[0]["shared"]["alias"], ALIAS);
    }
    // The shop's alias moves at the second check, in whichever account that runs.
    let command = |command: Value| json!({"account":second.id,"command":command});
    let connect = command(json!({"action":"connect_alias_provider","key":"invented"}));
    post(&app, "subscription-setup", connect).await;
    let check = command(json!({"action":"check_alias_provider"}));
    let (_, setup) = post(&app, "subscription-setup", check).await;
    let aliases = setup["setup"]["aliases"].as_array().unwrap();
    let shop = aliases
        .iter()
        .find(|a| a["address"] == "shop@alias.example.test");
    assert_eq!(shop.unwrap()["forwarding"]["changed"], true, "{setup}");
}

#[tokio::test]
async fn an_unknown_request_blocks_the_list_when_the_delivery_changes() {
    // `true`: SimpleLogin relays the mail only after the request. `false`: only before it.
    for relayed_later in [true, false] {
        let both = Both::new(Duration::from_millis(700));
        let direct = both.accounts().map(|account| {
            let store = both.f.repo.store(account).unwrap();
            store.load_state().unwrap().census
        });
        let relay = || (both.accounts().into_iter()).for_each(|account| relayed(&both.f, account));
        if !relayed_later {
            relay();
        }
        let view = open(&both.app).await;
        let confirm = reviewed(&both.app, &with_shared(&view, &both.second, &[])).await;
        close_during(&both.f, &both.app, &both.web, confirm).await;
        if relayed_later {
            relay();
        } else {
            for (account, direct) in both.accounts().into_iter().zip(direct) {
                change(&both.f, account, |saved| saved.census = direct);
            }
        }

        let app = app(&both.f, endpoints(None, &both.web));
        let view = open(&app).await;
        let saved = copies(&both, &view);
        assert_eq!(claims(&saved), ["outcome_unknown"; 2]);
        assert_eq!(offer(&view)["withheld"], "earlier_request");
        assert_eq!(offer(&view)["blocked_by"], json!([saved[0]["id"]]));
        let again = with_shared(&view, &both.f.account, &[]);
        let (status, refused) = combined(&app, json!({"action":"preview","input":again})).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(refused["set_aside"][0]["reason"], "earlier_request");
        assert_eq!(both.requests(), 1);
    }
}

#[tokio::test]
async fn relayed_lists_of_one_sender_each_have_their_own_shared_request() {
    let both = Both::new(Duration::ZERO);
    for account in both.accounts() {
        relayed(&both.f, account);
    }
    let view = open(&both.app).await;
    let of_alias = |o: &&Value| o["alias"] == ALIAS;
    let offers = view["shared"].as_array().unwrap().iter().filter(of_alias);
    let offers: Vec<_> = offers
        .map(|o| json!([o["list_id"], o["withheld"], o["methods"]]))
        .collect();
    let ready = |list| json!([list, null, ["one_click"]]);
    assert_eq!(
        offers,
        [ready("offers.shop.example"), ready("updates.shop.example")]
    );

    // A rule could not tell these lists apart, so Mailroom files neither.
    let rows = in_account(&view, &both.second)["report"]["rows"].as_array();
    let row = rows
        .unwrap()
        .iter()
        .find(|r| r["relayed"]["alias"] == ALIAS);
    let row = row.unwrap();
    assert_eq!(row["can_file"], false);
    let mut file = input(&view, &[]);
    file["selections"] = json!([{"account":both.second.id,"subscription":row["id"],"method":"file","filing":{"destination":"Newsletters","create":true}}]);
    let (_, refused) = combined(&both.app, json!({"action":"preview","input":file})).await;
    let obstacle = &refused["set_aside"][0]["obstacle"];
    assert_eq!(*obstacle, json!({"code":"relayed"}), "{refused}");

    // The request ends one list and leaves the other as it was.
    let done = confirmed(&both.app, &with_shared(&view, &both.second, &[])).await;
    assert_eq!(
        claims(&copies(&both, &done)),
        ["accepted_for_processing"; 2]
    );
    let asked: Vec<_> = both
        .accounts()
        .into_iter()
        .flat_map(|a| in_account(&done, a)["report"]["rows"].as_array().unwrap())
        .filter(|r| r["relayed"]["alias"] == ALIAS && r["follow_up"] != "no_request")
        .map(|r| r["relayed"]["list_id"].as_str().unwrap())
        .collect();
    assert_eq!(asked, [OFFERS; 2]);
    assert_eq!(both.requests(), 1);
}

#[tokio::test]
async fn a_shared_message_never_moves_to_another_account_after_the_approval() {
    let both = Both::new(Duration::from_millis(700));
    let smtp = Smtp::start(Mode::Accept, true);
    let first_app = app(&both.f, endpoints(Some(&smtp), &both.web));
    let view = open(&first_app).await;
    let [first, _] = both.accounts();
    let own = (first, TEAM, OFFERS, "one_click");
    let mut selected = with_shared(&view, first, &[own]);
    selected["selections"][0]["method"] = json!("local_mail");
    let (_, preview) = combined(&first_app, json!({"action":"preview","input":selected})).await;
    let message = |preview: &Value| {
        let plans = preview["previews"].as_array().unwrap().iter();
        let mut actions = plans.flat_map(|p| p["actions"].as_array().unwrap());
        let shared = actions.find(|a| a["shared"].is_object()).unwrap();
        let sent_by = shared["shared"]["sent_by"]["account"].clone();
        (sent_by, shared["payload_digest"].clone())
    };
    let (sender, bytes) = message(&preview);
    close_during(
        &both.f,
        &first_app,
        &both.web,
        combined_confirm(&selected, &preview),
    )
    .await;
    let sent = smtp.seen.lock().unwrap().commands.len();
    let sender = both.accounts().into_iter().find(|a| json!(a.id) == sender);
    change(&both.f, sender.unwrap(), |saved| {
        saved.setup.sending.get_mut(ALIAS).unwrap().proved_at = None;
    });

    let app = app(&both.f, endpoints(Some(&smtp), &both.web));
    let view = open(&app).await;
    let (shown, _) = batch(&view);
    let id = copies(&both, &view)[0]["id"].clone();
    let actions = shown["actions"].as_array().unwrap().iter();
    let shared: Vec<_> = actions.filter(|a| a["entry"] == id).collect();
    assert_eq!(shared.len(), 2);
    for action in shared {
        assert_eq!(action["state"], "waiting");
        assert_eq!(action["changed"], "changed");
    }
    let (status, refused) = resume(&app, &shown["id"]).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(smtp.seen.lock().unwrap().commands.len(), sent);

    // The other account would send the same bytes, so only the sender tells them apart.
    let mut again = selected.clone();
    again["selections"].as_array_mut().unwrap().truncate(1);
    let (_, preview) = combined(&app, json!({"action":"preview","input":again})).await;
    let (other, same) = message(&preview);
    assert_ne!(other, json!(sender.unwrap().id));
    assert_eq!(same, bytes);
}

#[tokio::test]
async fn a_shared_request_never_continues_without_one_of_its_accounts() {
    let both = Both::new(Duration::from_millis(700));
    let view = open(&both.app).await;
    let [first, other] = both.accounts();
    let own = (first, TEAM, OFFERS, "one_click");
    let confirm = reviewed(&both.app, &with_shared(&view, first, &[own])).await;
    close_during(&both.f, &both.app, &both.web, confirm).await;
    let app = app(&both.f, endpoints(None, &both.web));
    let view = open(&app).await;
    assert_eq!(
        continues(batch(&view).0).len(),
        2,
        "one copy in each account"
    );

    let effects = both.f.root.path().join("mailboxes");
    let forget = both.f.repo.forget_preview(&other.id, &effects).unwrap();
    (both.f.repo)
        .forget(&other.id, &effects, &forget, true)
        .unwrap();
    let view = open(&app).await;
    let (shown, _) = batch(&view);
    assert!(continues(shown).is_empty());
    let (status, refused) = resume(&app, &shown["id"]).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(both.requests(), 1, "only the request before it");
}

#[tokio::test]
async fn a_check_that_gets_too_old_during_the_batch_stops_the_shared_request() {
    let both = Both::new(Duration::from_secs(3));
    let view = open(&both.app).await;
    let [first, _] = both.accounts();
    let own = [OFFERS, UPDATES].map(|list| (first, TEAM, list, "one_click"));
    // The day ends while the shop answers the requests before it.
    change(&both.f, &both.f.account, |saved| {
        let record = saved.setup.forwarding.get_mut(ALIAS).unwrap();
        record.last_mut().unwrap().checked_at = now() - 24 * HOUR + 4;
    });
    let confirm = reviewed(&both.app, &with_shared(&view, first, &own)).await;
    let (status, done) = combined(&both.app, confirm).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    let saved = copies(&both, &done);
    assert_eq!(claims(&saved), ["not_sent"; 2]);
    let (_, actions) = batch(&done);
    let shared = actions.iter().find(|a| json!(a.0) == saved[0]["id"]);
    assert_eq!(shared.unwrap().2, "unavailable");
    assert_eq!(offer(&done)["withheld"], "check_too_old");
    assert_eq!(both.requests(), 2);
}

#[tokio::test]
async fn a_check_that_gets_too_old_during_the_batch_stops_a_request_for_one_account() {
    let web = https::fake(ACCEPTED, Duration::from_secs(3));
    let f = fixture(true);
    checked(&f, &f.account, &[LOGIN, "family@example.test"], now());
    let app = app(&f, endpoints(None, &web));
    let view = open(&app).await;
    let picks = [(TEAM, OFFERS), (TEAM, UPDATES), (ALIAS, OFFERS)];
    let picks = picks.map(|(address, list)| (&f.account, address, list, "one_click"));
    // The day ends while the shop answers the requests before it.
    change(&f, &f.account, |saved| {
        let record = saved.setup.forwarding.get_mut(ALIAS).unwrap();
        record.last_mut().unwrap().checked_at = now() - 24 * HOUR + 4;
    });
    let confirm = reviewed(&app, &input(&view, &picks)).await;
    let (status, done) = combined(&app, confirm).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    let (_, actions) = batch(&done);
    let ended: Vec<_> = actions.iter().map(|a| (a.1, a.2)).collect();
    assert_eq!(ended[2], ("not_sent", "unavailable"), "{ended:?}");
    assert_eq!(web.requests.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn an_approval_tells_nobody_from_only_this_account_and_from_no_check() {
    let own = |f: &Fixture| json!([{"account": f.account.id, "login": LOGIN}]);
    let nobody = format!("{ALIAS} currently forwards to nobody");
    // Where the alias forwards at the approval and after it. `None` is an old check.
    type To<'a> = Option<&'a [&'a str]>;
    let cases: [(To<'_>, To<'_>); 3] = [
        (Some(&[LOGIN]), Some(&[])),
        (Some(&[]), Some(&[LOGIN])),
        (Some(&[]), None),
    ];
    for (before, after) in cases {
        let web = https::fake(ACCEPTED, Duration::from_millis(700));
        let f = fixture(true);
        checked(
            &f,
            &f.account,
            &[LOGIN, "family@example.test"],
            now() - 9 * HOUR,
        );
        checked(&f, &f.account, before.unwrap(), now() - HOUR);
        let app = self::app(&f, endpoints(None, &web));
        let view = open(&app).await;
        let empty = before.unwrap().is_empty();
        let everyone = json!({
            "accounts": if empty { json!([]) } else { own(&f) },
            "other_mailboxes": [],
        });
        // The list has no shared request, and the page still learns who gets it.
        assert_eq!(view["shared"], json!([]));
        let row = subscription(in_account(&view, &f.account), ALIAS, OFFERS);
        let key = row["list_key"].as_str().unwrap();
        assert_eq!(view["reaches"][key], everyone);
        for method in ["one_click", "browser_preparation"] {
            let one = input(&view, &[(&f.account, ALIAS, OFFERS, method)]);
            let (_, preview) = combined(&app, json!({"action":"preview","input":one})).await;
            assert_eq!(preview["previews"][0]["actions"][0]["reaches"], everyone);
            let asked = preview["confirmation"]["display"].as_str().unwrap();
            assert_eq!(asked.contains(&nobody), empty, "{asked}");
            assert!(!asked.contains(&format!("for {LOGIN}")), "{asked}");
        }

        let picks = [TEAM, ALIAS].map(|address| (&f.account, address, OFFERS, "one_click"));
        let confirm = reviewed(&app, &input(&view, &picks)).await;
        close_during(&f, &app, &web, confirm).await;
        let app = self::app(&f, endpoints(None, &web));
        assert_eq!(continues(batch(&open(&app).await).0).len(), 1);
        match after {
            Some(to) => checked(&f, &f.account, to, now() - HOUR / 2),
            None => change(&f, &f.account, |saved| {
                let record = saved.setup.forwarding.get_mut(ALIAS).unwrap();
                record.last_mut().unwrap().checked_at = now() - 25 * HOUR;
            }),
        }
        let view = open(&app).await;
        let (shown, _) = batch(&view);
        assert!(continues(shown).is_empty(), "{shown}");
        assert_eq!(shown["actions"][1]["changed"], "changed");
        let known = !view["reaches"][key].is_null();
        assert_eq!(known, after.is_some());
    }
}

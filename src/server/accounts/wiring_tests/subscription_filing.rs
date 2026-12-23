//! Filing one list's future mail through the route, against the fake ManageSieve
//! and folder servers: what runs at the provider, and what Mailroom says about it.
use super::*;
use crate::{
    acquisition::{
        KeySlot,
        folder_provisioning::tests::Fixture as Folders,
        sieve_transaction::{
            Previewed, Request,
            tests::{Fixture as Sieve, OX_HOST},
        },
    },
    census::{AccountState, sieve::Body},
    confirmation::Outcome,
    rules::composition::Refusal,
    unsubscribe::{filing::SCRIPT, setup::record_forwarding},
};
use serde_json::Value;
use subscription_batches::{ALIAS, Asked, Meanwhile, answers, continues, resume, with_dialog};

const TEAM: &str = ADDRESSES[0];
const OFFERS: &str = "<offers.shop.example>";
const UPDATES: &str = "<updates.shop.example>";

/// The wired account with a provider that runs the user's own rules.
struct Provided {
    f: Fixture,
    app: Arc<AppState>,
    sieve: Option<Sieve>,
    _folders: Folders,
    _web: https::Fake,
}
/// `rules` is the script at the provider before Mailroom touches it.
fn provided(rules: &[u8]) -> Provided {
    let mut f = fixture_with(true, acquisition::persistent_test_accounts);
    let id = f.account.id.clone();
    let sieve = Sieve::start(f.root.path(), &id, true);
    let folders = Folders::start(f.root.path(), &id);
    let repo = Arc::get_mut(&mut f.repo).unwrap();
    sieve.install(repo, &id);
    folders.install(repo);
    let web = https::fake("HTTP/1.1 202 Accepted\r\n\r\n", Duration::ZERO);
    let app = app(&f, endpoints(None, &web));
    let provided = Provided {
        f,
        app,
        sieve: Some(sieve),
        _folders: folders,
        _web: web,
    };
    provided.write_script(rules);
    provided
}
impl Provided {
    fn at_provider<T>(&self, change: impl FnOnce(&mut AccountState) -> T) -> T {
        let store = (self.f.repo)
            .fixture_sieve_store(&self.f.account.id, self.f.root.path())
            .unwrap();
        let mut state = store.load_state().unwrap();
        let result = change(&mut state);
        store.save_state(&mut state).unwrap();
        result
    }
    fn write_script(&self, bytes: &[u8]) {
        self.at_provider(|state| {
            let image = &mut state.synthetic_sieve.as_mut().unwrap().image;
            image.bodies.retain(|b| b.name != SCRIPT);
            image.bodies.push(Body::new(SCRIPT.into(), bytes.to_vec()));
            image.bodies.sort_by(|a, b| a.name.cmp(&b.name));
        });
    }
    /// The script that the provider runs.
    fn script(&self) -> String {
        self.at_provider(|state| {
            let image = &state.synthetic_sieve.as_ref().unwrap().image;
            assert!(image.names.iter().any(|n| n.active && n.name == SCRIPT));
            let body = image.bodies.iter().find(|b| b.name == SCRIPT).unwrap();
            String::from_utf8(body.bytes.clone()).unwrap()
        })
    }
    /// How often Mailroom changed the scripts or the folders at the provider.
    fn writes(&self) -> usize {
        self.at_provider(|state| {
            let sieve = &state.synthetic_sieve.as_ref().unwrap().commands;
            let folders = &state.synthetic_folders.as_ref().unwrap().commands;
            (sieve.iter().chain(folders))
                .filter(|c| ["PUTSCRIPT", "SETACTIVE", "CREATE"].contains(&c.as_str()))
                .count()
        })
    }
    fn folders(&self) -> Vec<String> {
        self.at_provider(|state| {
            let folders = state.synthetic_folders.as_ref().unwrap();
            let mailboxes = folders.inventory.mailboxes.iter();
            mailboxes.map(|m| m.name.wire.clone()).collect()
        })
    }
    fn mode(&self, kind: &str, mode: &str) {
        std::fs::write(self.f.root.path().join(kind), mode).unwrap();
    }
    async fn open(&self) -> Value {
        opened(&self.app, &self.f.account).await
    }
    async fn check(&self) -> Value {
        let command = json!({"action":"check_filing","account":self.f.account.id,"as_of":AS_OF});
        let (status, view) = unsubscribe(&self.app, &self.f, command).await;
        assert_eq!(status, StatusCode::OK, "{view}");
        view
    }
    async fn preview(&self, picks: &[(&str, Value)]) -> (StatusCode, Value, Value) {
        preview(&self.app, &self.f.account, picks).await
    }
    async fn run(&self, picks: &[(&str, Value)]) -> Value {
        run(&self.app, &self.f.account, picks).await
    }
    /// Why the review leaves the list out.
    async fn obstacle(&self, list: &str, choice: Value) -> Value {
        let (_, _, preview) = self.preview(&[(list, choice)]).await;
        let set_aside = preview["set_aside"].as_array().unwrap();
        assert_eq!(set_aside.len(), 1, "{preview}");
        set_aside[0]["obstacle"].clone()
    }
}
async fn opened(app: &Arc<AppState>, account: &Account) -> Value {
    let (status, view) = combined(app, json!({"action":"open","as_of":AS_OF})).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    in_account(&view, account)
}
fn in_account(view: &Value, account: &Account) -> Value {
    let mut accounts = view["accounts"].as_array().unwrap().iter();
    let found = accounts.find(|a| a["account"] == json!(account.id));
    found.unwrap().clone()
}
/// Reviews filing each list as chosen. `null` stops it. The list may reach the
/// account at either address.
async fn preview(
    app: &Arc<AppState>,
    account: &Account,
    picks: &[(&str, Value)],
) -> (StatusCode, Value, Value) {
    let view = opened(app, account).await;
    let selections: Vec<_> = picks
        .iter()
        .map(|(list, choice)| {
            let mut rows = view["report"]["rows"].as_array().unwrap().iter();
            let at_team = |r: &&Value| r["list_id"] == *list && r["recipient"] == TEAM;
            let address = rows.find(at_team).map_or(ALIAS, |_| TEAM);
            let row = subscription(&view, address, list);
            let mut selection = json!({"account":account.id,"subscription":row["id"]});
            if choice.is_null() {
                selection["method"] = json!("stop_filing");
            } else {
                selection["method"] = json!("file");
                selection["filing"] = choice.clone();
            }
            selection
        })
        .collect();
    let input = json!({"as_of":AS_OF,"selections":selections,"folders":{"personal":"Muted","business":"Quiet"}});
    let (status, preview) = combined(app, json!({"action":"preview","input":input})).await;
    (status, input, preview)
}
/// Reviews and approves the changes, and returns the account afterwards.
async fn run(app: &Arc<AppState>, account: &Account, picks: &[(&str, Value)]) -> Value {
    let (status, input, preview) = preview(app, account, picks).await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert_eq!(preview["set_aside"], json!([]), "{preview}");
    let (status, view) = combined(app, combined_confirm(&input, &preview)).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    in_account(&view, account)
}
fn to(folder: &str) -> Value {
    json!({"destination":folder,"create":true})
}
/// The filing rule for `list` as the screens see it.
fn rule<'a>(view: &'a Value, list: &str) -> &'a Value {
    let mut rules = view["filing"]["rules"].as_array().unwrap().iter();
    rules.find(|r| r["list_id"] == list).unwrap()
}
fn outcomes(rule: &Value) -> Vec<&str> {
    let activity = rule["activity"].as_array().unwrap().iter();
    activity.map(|a| a["outcome"].as_str().unwrap()).collect()
}
fn own_rules() -> &'static str {
    std::str::from_utf8(OX_HOST).unwrap()
}

#[tokio::test]
async fn a_list_is_filed_unread_moved_and_stopped_at_the_provider() {
    let p = provided(OX_HOST);
    assert_eq!(
        p.obstacle(OFFERS, to("Newsletters")).await,
        json!({"code":"rules_unchecked"}),
        "Mailroom has not read the rules yet"
    );
    let view = p.check().await;
    assert_eq!(view["filing"]["access"]["rules_current"], true);
    assert_eq!(view["filing"]["suggested"], "Newsletters");
    assert_eq!(
        p.obstacle(OFFERS, json!({"destination":"Newsletters"}))
            .await,
        json!({"code":"destination_missing"})
    );

    let (_, _, review) = p.preview(&[(OFFERS, to("Newsletters"))]).await;
    let plan = &review["previews"][0]["actions"][0]["filing"];
    assert_eq!(plan["step"], "activate", "{review}");
    assert_eq!(plan["create_folder"], true);
    assert_eq!(p.writes(), 0, "a review changes nothing");

    let view = p.run(&[(OFFERS, to("Newsletters"))]).await;
    let filed = rule(&view, OFFERS);
    assert_eq!(filed["status"], "active", "{filed}");
    assert_eq!(filed["installed"]["destination"], "Newsletters");
    assert_eq!(filed["installed"]["found"], json!({"state":"unchanged"}));
    assert!(p.folders().contains(&"Newsletters".to_owned()));
    let script = p.script();
    assert!(script.contains("fileinto \"Newsletters\""), "{script}");
    assert!(!script.contains("Seen"), "the mail stays unread: {script}");
    assert_eq!(filed["arrivals"]["in_destination"], 0, "no mail arrived");

    let view = p.run(&[(OFFERS, to("Angebote"))]).await;
    let moved = rule(&view, OFFERS);
    assert_eq!(moved["status"], "active");
    assert_eq!(moved["installed"]["destination"], "Angebote");
    let script = p.script();
    assert!(!script.contains("\"Newsletters\""), "{script}");
    assert!(script.contains("fileinto \"Angebote\""), "{script}");

    let (_, _, review) = p.preview(&[(OFFERS, Value::Null)]).await;
    let plan = &review["previews"][0]["actions"][0]["filing"];
    assert_eq!(plan["step"], "remove");
    assert_eq!(plan["next_mail"]["to"], "inbox");
    let view = p.run(&[(OFFERS, Value::Null)]).await;
    assert_eq!(view["filing"]["rules"], json!([]));
    assert_eq!(
        p.script(),
        own_rules(),
        "the user's own bytes never changed"
    );
    assert!(p.folders().contains(&"Newsletters".to_owned()));
}

#[tokio::test]
async fn a_lost_answer_stays_unknown_until_a_check_settles_it() {
    let p = provided(OX_HOST);
    p.check().await;
    p.mode("transaction-mode", "put_lost");
    let view = p
        .run(&[(OFFERS, to("Newsletters")), (UPDATES, to("Updates"))])
        .await;
    let filed = rule(&view, OFFERS);
    assert_eq!(filed["status"], "outcome_unknown", "{filed}");
    assert_eq!(outcomes(filed), ["no_answer"]);
    let other = rule(&view, UPDATES);
    assert_eq!(other["status"], "saved", "nothing else went out: {other}");
    assert_eq!(other["failed"]["reason"], "server_unreachable");

    p.mode("transaction-mode", "");
    let writes = p.writes();
    let view = p.open().await;
    assert_eq!(rule(&view, OFFERS)["status"], "outcome_unknown");
    assert_eq!(
        p.obstacle(OFFERS, to("Newsletters")).await,
        json!({"code":"outcome_unknown"})
    );
    let view = p.check().await;
    let filed = rule(&view, OFFERS);
    assert_eq!(filed["status"], "active", "{filed}");
    assert_eq!(outcomes(filed), ["active"]);
    assert_eq!(rule(&view, UPDATES)["status"], "saved");
    assert_eq!(p.writes(), writes, "a check only reads");

    // The check finds that a change never arrived.
    p.mode("transaction-mode", "put_lost");
    let before = p.script();
    let view = p.run(&[(UPDATES, to("Newsletters"))]).await;
    assert_eq!(rule(&view, UPDATES)["status"], "outcome_unknown");
    p.write_script(before.as_bytes());
    let view = p.check().await;
    let lost = rule(&view, UPDATES);
    assert_eq!(lost["status"], "saved", "{lost}");
    assert_eq!(outcomes(lost)[0], "not_run");
    assert_eq!(lost["failed"]["reason"], "server_unreachable");

    // A change that the provider refuses leaves the older rule running.
    p.mode("transaction-mode", "put_quota");
    let view = p.run(&[(OFFERS, to("Newsletters/Shop"))]).await;
    let filed = rule(&view, OFFERS);
    assert_eq!(filed["status"], "change_pending", "{filed}");
    assert_eq!(filed["installed"]["destination"], "Newsletters");
    assert_eq!(filed["destination"], "Newsletters/Shop");
    assert!(!p.script().contains("Shop\""));
}

#[tokio::test]
async fn a_stop_without_a_server_stays_pending_and_is_never_sent_later() {
    let mut p = provided(OX_HOST);
    p.check().await;
    p.run(&[(OFFERS, to("Newsletters"))]).await;
    let filed = p.script();
    drop(p.sieve.take());
    let view = p.run(&[(OFFERS, Value::Null)]).await;
    let stop = rule(&view, OFFERS);
    assert_eq!(stop["status"], "stop_pending", "{stop}");
    assert_eq!(stop["needs_attention"], true);
    assert_eq!(stop["failed"]["reason"], "server_unreachable");

    p.sieve = Some(Sieve::start(p.f.root.path(), &p.f.account.id, true));
    let writes = p.writes();
    p.open().await;
    let view = p.check().await;
    assert_eq!(rule(&view, OFFERS)["status"], "stop_pending");
    assert_eq!((p.script(), p.writes()), (filed, writes));

    let view = p.run(&[(OFFERS, Value::Null)]).await;
    assert_eq!(view["filing"]["rules"], json!([]));
    assert_eq!(p.script(), own_rules());
}

#[tokio::test]
async fn a_stop_waits_until_the_users_own_rules_are_known_again() {
    let mut p = provided(OX_HOST);
    p.check().await;
    p.run(&[(OFFERS, to("Newsletters"))]).await;
    drop(p.sieve.take());
    p.check().await;
    p.sieve = Some(Sieve::start(p.f.root.path(), &p.f.account.id, true));
    let shop = "\r\nif address :is \"from\" \"news@shop.example\" { discard; stop; }\r\n";
    let changed = p.script() + shop;
    p.write_script(changed.as_bytes());

    let step = |review: &Value| review["previews"][0]["actions"][0]["filing"]["step"].clone();
    let stop = [(OFFERS, Value::Null)];
    assert_eq!(step(&p.preview(&stop).await.2), "save");
    let view = p.run(&stop).await;
    assert_eq!(rule(&view, OFFERS)["status"], "stop_pending");
    assert_eq!(p.script(), changed);
    p.check().await;
    assert_eq!(step(&p.preview(&stop).await.2), "remove");

    // The user takes the rule out at the provider instead.
    p.write_script(OX_HOST);
    let view = p.check().await;
    assert_eq!(view["filing"]["rules"], json!([]));
    let state = p.f.repo.store(&p.f.account).unwrap().load_state().unwrap();
    let stopped = crate::unsubscribe::events::Step::Filing {
        outcome: crate::unsubscribe::filing::Outcome::Stopped,
    };
    let last = state.unsubscribe.actions.last().unwrap();
    assert_eq!(last.events.last().unwrap().step, stopped);
}

#[tokio::test]
async fn an_edited_rule_stays_as_it_is_and_shows_the_differences() {
    let p = provided(OX_HOST);
    p.check().await;
    p.run(&[(OFFERS, to("Newsletters"))]).await;
    let edited = p.script().replace("\"Newsletters\"", "\"Elsewhere\"");
    p.write_script(edited.as_bytes());

    // Mailroom planned with the rules it knew, and finds the edit before it writes.
    let view = p.run(&[(OFFERS, Value::Null)]).await;
    assert_eq!(p.script(), edited, "{view}");
    let view = p.check().await;
    let found = rule(&view, OFFERS);
    assert_eq!(found["status"], "edited", "{found}");
    let texts = [
        &found["installed"]["found"]["text"],
        &found["installed"]["expected"],
    ];
    assert!(texts[0].as_str().unwrap().contains("Elsewhere"));
    assert!(texts[1].as_str().unwrap().contains("Newsletters"));
    for choice in [to("Angebote"), Value::Null] {
        assert_eq!(p.obstacle(OFFERS, choice).await, json!({"code":"edited"}));
    }
    let forget = json!({"action":"forget_filing","account":p.f.account.id,"filing":found["id"],"as_of":AS_OF});
    let (status, view) = unsubscribe(&p.app, &p.f, forget).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["filing"]["rules"], json!([]));
    assert_eq!(p.script(), edited, "the rule stays at the provider");
}

/// A rule of the user that files the shop's mail in `folder`.
fn own_rule(test: &str, folder: &str) -> Vec<u8> {
    format!("require [\"fileinto\"];\r\n## Flag: |UniqueId:4|Rulename: Shop\r\nif {test}\r\n{{\r\n    fileinto \"{folder}\";\r\n    stop;\r\n}}\r\n").into_bytes()
}

#[tokio::test]
async fn an_existing_rule_is_kept_and_only_an_approved_exception_goes_before_it() {
    let shop = "address :is \"from\" \"news@shop.example\"";
    let p = provided(&own_rule(shop, "Shop"));
    p.check().await;
    let same = p.obstacle(OFFERS, to("Shop")).await;
    assert_eq!(same["code"], "already_filed", "{same}");
    let elsewhere = p.obstacle(OFFERS, to("Newsletters")).await;
    assert_eq!(elsewhere["code"], "rule_elsewhere", "{elsewhere}");
    assert_eq!(elsewhere["folder"], "Shop");

    let exception = json!({"destination":"Newsletters","create":true,"exception":true});
    let view = p.run(&[(OFFERS, exception)]).await;
    assert_eq!(rule(&view, OFFERS)["installed"]["exception"], true);
    let script = p.script();
    let place = |text: &str| script.find(text).unwrap();
    assert!(place("offers.shop.example") < place("Rulename: Shop"));
    let elsewhere = p.obstacle(UPDATES, to("Newsletters")).await;
    assert_eq!(
        elsewhere["code"], "rule_elsewhere",
        "the other list keeps its rule"
    );

    // The user puts another rule in front, so a new exception could come too late.
    let front = "if address :is \"from\" \"boss@example.test\" { stop; }\r\n";
    let at = script.find("\n# mailroom:exception-begin").unwrap();
    p.write_script(format!("{}{front}{}", &script[..at], &script[at..]).as_bytes());
    p.check().await;
    let exception = json!({"destination":"Newsletters","create":true,"exception":true});
    let blocked = p.obstacle(UPDATES, exception).await;
    assert_eq!(blocked["code"], "exception_blocked", "{blocked}");

    // A rule that also forwards the mail does more than file it.
    let forwards = String::from_utf8(own_rule(shop, "Shop")).unwrap();
    let forwards = forwards.replace("fileinto \"Shop\"", "redirect \"copy@example.test\"");
    let p = provided(forwards.as_bytes());
    p.check().await;
    let unclear = p.obstacle(OFFERS, to("Newsletters")).await;
    assert_eq!(unclear["code"], "unverifiable", "{unclear}");
    assert_eq!(p.writes(), 0);
}

#[tokio::test]
async fn an_exception_can_be_stopped_with_a_rule_of_the_user_before_it() {
    let shop = "address :is \"from\" \"news@shop.example\"";
    let own = own_rule(shop, "Shop");
    let p = provided(&own);
    p.check().await;
    let exception = json!({"destination":"Newsletters","create":true,"exception":true});
    p.run(&[(OFFERS, exception)]).await;
    let front = format!("## Flag: |UniqueId:90|Rulename: Vorher\r\nif {shop} {{ stop; }}\r\n");
    let script = p.script();
    let at = script.find("\n# mailroom:exception-begin").unwrap();
    p.write_script(format!("{}{front}{}", &script[..at], &script[at..]).as_bytes());
    let view = p.check().await;
    let installed = &rule(&view, OFFERS)["installed"];
    assert_eq!(installed["may_act_first"], json!(["Vorher"]), "{view}");

    let (_, _, review) = p.preview(&[(OFFERS, Value::Null)]).await;
    let plan = &review["previews"][0]["actions"][0]["filing"];
    assert_eq!(plan["step"], "remove", "{review}");
    let view = p.run(&[(OFFERS, Value::Null)]).await;
    assert_eq!(view["filing"]["rules"], json!([]));
    assert!(p.script().contains(&front) && !p.script().contains("mailroom:"));
}

#[tokio::test]
async fn a_rule_of_the_user_for_the_same_list_is_no_leftover_of_a_stopped_one() {
    let same = format!(
        "allof (header :contains \"list-id\" \"*{OFFERS}\", address :is \"delivered-to\" \"{TEAM}\")"
    );
    let same = same.replace(":contains", ":matches");
    let own = own_rule(&same, "Shop");
    let exception = json!({"destination":"Newsletters","create":true,"exception":true});
    let p = provided(&own);
    p.check().await;
    p.run(&[(OFFERS, exception.clone())]).await;
    let view = p.run(&[(OFFERS, Value::Null)]).await;
    assert_eq!(view["filing"]["rules"], json!([]), "{view}");
    assert_eq!(p.script().as_bytes(), own);

    // The same holds when the user takes Mailroom's rule out.
    p.run(&[(OFFERS, exception)]).await;
    p.write_script(&own);
    let view = p.check().await;
    assert_eq!(rule(&view, OFFERS)["status"], "missing", "{view}");
}

#[tokio::test]
async fn a_new_rule_never_takes_mail_from_a_rule_that_stands_behind_it() {
    let p = provided(OX_HOST);
    p.check().await;
    p.run(&[(OFFERS, to("Newsletters"))]).await;
    // The user adds rules after Mailroom's: one for invoices, one for a person who has
    // not written to the list so far, and one for another list.
    let invoices = "## Flag: |UniqueId:90|Rulename: Belege neu\r\nif header :contains \"subject\" \"rechnung\" { fileinto \"Belege\"; stop; }\r\n";
    let alice = "## Flag: |UniqueId:91|Rulename: Alice\r\nif address :is \"from\" \"alice@example.test\" { fileinto \"Alice\"; stop; }\r\n";
    let other = "## Flag: |UniqueId:92|Rulename: Chor\r\nif header :is \"list-id\" \"<choir.example>\" { fileinto \"Chor\"; stop; }\r\n";
    let changed = p.script() + invoices + alice + other;
    p.write_script(changed.as_bytes());
    p.check().await;
    assert_eq!(
        p.obstacle(UPDATES, to("Newsletters")).await,
        json!({"code":"rule_behind","rules":["Belege neu","Alice"]})
    );
    assert_eq!(p.script(), changed);

    // The rule that is there already ran before it, and only its folder changes.
    let (_, _, review) = p.preview(&[(OFFERS, to("Angebote"))]).await;
    let first = &review["previews"][0]["actions"][0]["filing"]["may_act_first"];
    let first = first.as_array().unwrap();
    assert!(!first.contains(&json!("Belege neu")), "{review}");
    let view = p.run(&[(OFFERS, to("Angebote"))]).await;
    assert_eq!(rule(&view, OFFERS)["status"], "active", "{view}");

    // Before Mailroom's rules it may act first, and the new rule can come.
    let script = p.script().replace(invoices, "").replace(alice, "");
    let at = script.find("\n# mailroom:filing-begin").unwrap();
    let first = |view: &Value| rule(view, OFFERS)["installed"]["may_act_first"].clone();
    assert!(!first(&view).to_string().contains("Belege neu"), "{view}");
    p.write_script(format!("{}{invoices}{alice}{}", &script[..at], &script[at..]).as_bytes());
    let view = p.check().await;
    assert!(first(&view).to_string().contains("Belege neu"), "{view}");
    let (_, _, review) = p.preview(&[(UPDATES, to("Newsletters"))]).await;
    let first = &review["previews"][0]["actions"][0]["filing"]["may_act_first"];
    let first = first.as_array().unwrap();
    assert!(first.contains(&json!("Belege neu")), "{review}");
}

#[tokio::test]
async fn a_list_that_sends_receipts_is_never_filed() {
    let p = provided(OX_HOST);
    let store = p.f.repo.store(&p.f.account).unwrap();
    let mut census = store.load().unwrap();
    let inbox = census.folders.get_mut("INBOX").unwrap();
    inbox.messages.get_mut(&3).unwrap().headers.subject = "Rechnung 3".into();
    store.save(&census).unwrap();
    drop(store);
    p.check().await;
    assert_eq!(
        p.obstacle(OFFERS, to("Newsletters")).await,
        json!({"code":"receipts","count":1})
    );
    let (status, _, _) = p.preview(&[(UPDATES, to("Newsletters"))]).await;
    assert_eq!(status, StatusCode::OK, "the other list has none");
}

#[tokio::test]
async fn a_list_is_filed_only_where_the_mail_proves_the_receiving_address() {
    let p = provided(OX_HOST);
    let store = p.f.repo.store(&p.f.account).unwrap();
    let mut census = store.load().unwrap();
    for message in census
        .folders
        .get_mut("INBOX")
        .unwrap()
        .messages
        .values_mut()
    {
        // A second record, so neither proves where the message arrived.
        let recorded = message.headers.evidence.get_mut("delivered-to").unwrap();
        recorded.push("someone@else.example".into());
    }
    store.save(&census).unwrap();
    drop(store);
    p.check().await;
    assert_eq!(
        p.obstacle(OFFERS, to("Newsletters")).await,
        json!({"code":"recipient_unknown"})
    );
    assert_eq!(p.writes(), 0);
}

#[tokio::test]
async fn a_list_is_filed_only_when_recent_mail_and_the_server_allow_an_exact_rule() {
    let p = provided(OX_HOST);
    p.at_provider(|state| {
        let image = &mut state.synthetic_sieve.as_mut().unwrap().image;
        (image.capabilities).insert("SIEVE".into(), "fileinto imap4flags".into());
    });
    p.check().await;
    assert_eq!(
        p.obstacle(OFFERS, to("Newsletters")).await,
        json!({"code":"rules_unsupported"}),
        "a rule without the count would be weaker"
    );

    // One message of the list came through another address.
    let store = p.f.repo.store(&p.f.account).unwrap();
    let mut census = store.load().unwrap();
    let inbox = census.folders.get_mut("INBOX").unwrap();
    let mut messages = inbox.messages.values();
    let mut forwarded = messages
        .find(|m| {
            m.headers.delivered_to[0].address == TEAM
                && m.headers.evidence.get("list-id") == Some(&vec![OFFERS.to_owned()])
        })
        .unwrap()
        .clone();
    forwarded.uid = 9000;
    forwarded.headers.message_id_hash = Some("forwarded".into());
    let mut earlier = forwarded.headers.delivered_to[0].clone();
    earlier.address = "earlier@else.example".into();
    forwarded.headers.delivered_to.push(earlier);
    let recorded = forwarded.headers.evidence.get_mut("delivered-to").unwrap();
    recorded.push("earlier@else.example".into());
    inbox.live_uids.insert(9000);
    inbox.messages.insert(9000, forwarded);
    store.save(&census).unwrap();
    drop(store);
    assert_eq!(
        p.obstacle(OFFERS, to("Newsletters")).await,
        json!({"code":"recipient_unknown"})
    );
    assert_eq!(p.writes(), 0);
}

#[tokio::test]
async fn a_refused_folder_stops_only_the_rule_that_needs_it() {
    let p = provided(OX_HOST);
    p.check().await;
    p.run(&[(OFFERS, to("Newsletters"))]).await;
    p.mode("folder-mode", "no");
    let view = p
        .run(&[(OFFERS, to("Refused")), (UPDATES, to("Newsletters"))])
        .await;
    let refused = rule(&view, OFFERS);
    assert_eq!(refused["status"], "change_pending", "{refused}");
    assert_eq!(refused["installed"]["destination"], "Newsletters");
    assert_eq!(
        rule(&view, UPDATES)["status"],
        "active",
        "{refused} {}",
        rule(&view, UPDATES)
    );
    assert!(!p.script().contains("Refused"));
    let folder = &refused["activity"][0]["folder"];
    assert_eq!(
        (&folder["name"], &folder["outcome"]),
        (&json!("Refused"), &json!("not_created"))
    );

    // Another folder needs no check first. The refused one does.
    p.mode("folder-mode", "");
    let view = p.run(&[(UPDATES, to("Angebote"))]).await;
    assert_eq!(rule(&view, UPDATES)["status"], "active", "{view}");
    let view = p.run(&[(OFFERS, to("Refused"))]).await;
    assert_eq!(rule(&view, OFFERS)["status"], "change_pending");
    p.check().await;
    let view = p.run(&[(OFFERS, to("Refused"))]).await;
    assert_eq!(rule(&view, OFFERS)["installed"]["destination"], "Refused");
}

#[tokio::test]
async fn a_running_rule_takes_the_place_of_an_older_mute() {
    let p = provided(OX_HOST);
    let view = p.open().await;
    let row = &subscription(&view, TEAM, OFFERS)["id"];
    let (status, _, view) =
        confirm_unsubscribe(&p.app, &p.f, json!([{"subscription":row,"method":"mute"}])).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    let mutes = |view: &Value| view["mutes"].as_object().unwrap().len();
    assert_eq!(mutes(&view), 1);
    p.check().await;
    p.mode("transaction-mode", "put_quota");
    let view = p.run(&[(OFFERS, to("Newsletters"))]).await;
    assert_eq!(mutes(&view), 1, "the mute works until the rule runs");
    p.mode("transaction-mode", "");
    p.check().await;
    let view = p.run(&[(OFFERS, to("Newsletters"))]).await;
    assert_eq!(rule(&view, OFFERS)["status"], "active");
    assert_eq!(mutes(&view), 0);
}

#[tokio::test]
async fn gmail_gets_exact_steps_and_a_recorded_setup_stays_unverified() {
    let f = fixture(true);
    let account = f
        .repo
        .create(
            Provider::Gmail,
            "owner@gmail.example.test".into(),
            &SecretValue::new(DUMMY.as_bytes().to_vec()),
        )
        .unwrap();
    f.repo.connection_observed(&account.id, true).unwrap();
    acquisition::synthetic::scan(&f.repo, &account.id, Cancellation::default(), |_| {}).unwrap();
    let web = https::fake("HTTP/1.1 202 Accepted\r\n\r\n", Duration::ZERO);
    let app = app(&f, endpoints(None, &web));
    let note = async |action: &str, view: &Value| {
        let id = &rule(view, OFFERS)["id"];
        let command = json!({"action":action,"account":account.id,"filing":id,"as_of":AS_OF});
        let (status, view) = combined(&app, command).await;
        assert_eq!(status, StatusCode::OK, "{view}");
        in_account(&view, &account)
    };

    let view = run(&app, &account, &[(OFFERS, to("Newsletters"))]).await;
    let chosen = rule(&view, OFFERS);
    assert_eq!(chosen["status"], "needs_setup", "{chosen}");
    let guide = &chosen["guide"];
    assert_eq!(
        guide["query"],
        "list:(offers.shop.example) deliveredto:(team@home.example.test)"
    );
    assert_eq!(guide["destination"], "Newsletters");
    let steps = guide["steps"].as_array().unwrap();
    assert!(steps.contains(&json!("create_destination")));
    assert!(steps.contains(&json!("leave_unread")));

    let view = note("record_filing", &view).await;
    assert_eq!(rule(&view, OFFERS)["status"], "set_up_unverified");
    let view = run(&app, &account, &[(OFFERS, to("Angebote"))]).await;
    let moved = rule(&view, OFFERS);
    assert_eq!(moved["status"], "needs_setup");
    assert_eq!(
        moved["guide"]["steps"],
        json!([
            "open_filter_settings",
            "create_destination",
            "find_filter",
            "change_destination",
            "save_filter"
        ]),
        "a second filter would leave the first one filing"
    );
    assert_eq!(moved["guide"]["destination"], "Angebote");
    assert_eq!(moved["guide"]["previous_destination"], "Newsletters");
    let view = run(&app, &account, &[(OFFERS, Value::Null)]).await;
    let stopped = rule(&view, OFFERS);
    assert_eq!(stopped["status"], "needs_removal");
    assert!((stopped["guide"]["steps"].as_array().unwrap()).contains(&json!("delete_filter")));
    let view = note("record_filing", &view).await;
    assert_eq!(rule(&view, OFFERS)["status"], "removed_unverified");
    let view = note("forget_filing", &view).await;
    assert_eq!(view["filing"]["rules"], json!([]));
}

/// The demo session, whose mailbox.org account has a made-up provider.
fn made_up() -> (Fixture, Arc<AppState>) {
    let f = fixture(true);
    let mut app = AppState::new(true);
    app.accounts.source = AccountSource::Synthetic {
        accounts: f.repo.clone(),
        _directory: tempfile::tempdir().unwrap(),
        mailboxes: f.root.path().join("mailboxes"),
    };
    app.accounts.installed_ledger =
        Some(crate::ledger::InstalledLedger::install(f.root.path().join("ledger")).unwrap());
    (f, Arc::new(app))
}
#[tokio::test]
async fn the_made_up_mailbox_files_moves_and_stops_without_contacting_anyone() {
    let (f, app) = made_up();
    let view = run(&app, &f.account, &[(OFFERS, to("Newsletters"))]).await;
    assert_eq!(view["filing"]["access"]["mode"], "made_up");
    assert_eq!(rule(&view, OFFERS)["status"], "active");
    let view = run(&app, &f.account, &[(OFFERS, to("Angebote"))]).await;
    let moved = rule(&view, OFFERS);
    assert_eq!(moved["installed"]["destination"], "Angebote");
    assert_eq!(outcomes(moved), ["active", "active"]);
    let view = run(&app, &f.account, &[(OFFERS, Value::Null)]).await;
    assert_eq!(view["filing"]["rules"], json!([]));

    // The rule is gone, and the batch still says what happened to it.
    let (_, view) = combined(&app, json!({"action":"open","as_of":AS_OF})).await;
    let stopped = &view["batches"][2]["actions"][0]["filing"];
    assert_eq!(stopped["method"], "stop_filing", "{view}");
    assert_eq!(stopped["outcome"], "stopped");
}

#[tokio::test]
async fn the_made_up_mailbox_shows_a_lost_answer_an_edit_another_rule_and_new_mail() {
    const BOOKS: &str = "book corner <news.books.example>";
    const TRAVEL: &str = "travel deals <news.travel.example>";
    const KITCHEN: &str = "kitchen club <news.kitchen.example>";
    let (f, app) = made_up();
    let scan = || {
        let cancel = Cancellation::default();
        acquisition::synthetic::scan_with_trial(&f.repo, &f.account.id, cancel, |_| {}).unwrap();
    };
    let check = async || {
        let command = json!({"action":"check_filing","account":f.account.id,"as_of":AS_OF});
        let (status, view) = combined(&app, command).await;
        assert_eq!(status, StatusCode::OK, "{view}");
        in_account(&view, &f.account)
    };
    scan();

    let (_, _, review) = preview(&app, &f.account, &[(BOOKS, to("Newsletters"))]).await;
    assert_eq!(
        review["set_aside"][0]["obstacle"],
        json!({"code":"rule_elsewhere","rule":"Reading","folder":"Books"})
    );
    let exception = json!({"destination":"Newsletters","create":true,"exception":true});
    let picks = [
        (BOOKS, exception),
        (KITCHEN, to("Newsletters")),
        (TRAVEL, to("Newsletters")),
    ];
    let view = run(&app, &f.account, &picks).await;
    assert_eq!(rule(&view, BOOKS)["installed"]["exception"], true);
    assert_eq!(rule(&view, TRAVEL)["status"], "outcome_unknown");
    assert_eq!(rule(&view, KITCHEN)["status"], "active");

    let view = check().await;
    assert_eq!(rule(&view, BOOKS)["status"], "active");
    assert_eq!(rule(&view, TRAVEL)["status"], "active");
    assert_eq!(outcomes(rule(&view, TRAVEL)), ["active"]);
    let edited = rule(&view, KITCHEN);
    assert_eq!(edited["status"], "edited");
    let text = edited["installed"]["found"]["text"].as_str().unwrap();
    assert!(text.contains("\"Recipes\""), "{text}");

    // The next scan finds a new message in the folder, and Mailroom left it unread.
    scan();
    let view = opened(&app, &f.account).await;
    let arrivals = &rule(&view, TRAVEL)["arrivals"];
    assert_eq!(arrivals["in_destination"], 1, "{arrivals}");
    assert_eq!(arrivals["unread_in_destination"], 1);
    assert_eq!(arrivals["in_inbox"], 0);
    let (_, _, review) = preview(&app, &f.account, &[(BOOKS, Value::Null)]).await;
    assert_eq!(
        review["previews"][0]["actions"][0]["filing"]["next_mail"],
        json!({"to":"folder","folder":"Books","rule":"Reading"})
    );
}

#[tokio::test]
async fn removing_the_workspace_rules_keeps_every_filing_rule_as_it_is() {
    let p = provided(OX_HOST);
    p.check().await;
    p.run(&[(OFFERS, to("Newsletters"))]).await;
    let own = p.script();
    let removal = || {
        let store = p.f.repo.store(&p.f.account).unwrap();
        let mut saved = store.load_state().unwrap();
        let repo = &p.f.repo;
        let request = || Request::Removal;
        let cancel = Cancellation::default;
        let review = repo.transaction_review(&p.f.account, &store, &saved, request(), cancel());
        match review.unwrap() {
            Previewed::Ready(preview) => repo
                .transaction_confirm(
                    &p.f.account,
                    &store,
                    &mut saved,
                    request(),
                    &preview.receipt,
                    cancel(),
                    |_| Ok(()),
                )
                .map(|()| None)
                .unwrap(),
            Previewed::Refused { refusal, .. } => Some(refusal),
        }
    };
    assert_eq!(removal(), Some(Refusal::NothingToRemove));

    // Someone changed the filing rule. Removing the workspace leaves that alone too.
    let edited = own.replace("\"Newsletters\"", "\"Elsewhere\"");
    assert_ne!(edited, own);
    for filed in [&own, &edited] {
        let workspace = "\n# mailroom:block-begin v1\n\n## Flag: |UniqueId:90|Rulename: Mailroom system.unmatched\n#@ system.unmatched\nif true {\n  keep;\n  stop;\n}\n# mailroom:block-end v1\n";
        p.write_script(format!("{filed}{workspace}").as_bytes());
        assert_eq!(removal(), None);
        assert_eq!(p.script(), **filed);
    }
}

#[tokio::test]
async fn a_choice_alone_never_makes_a_rule_at_the_provider_mailrooms_own() {
    let p = provided(OX_HOST);
    p.check().await;
    p.run(&[(OFFERS, to("Newsletters"))]).await;
    let same = p.script();
    p.run(&[(OFFERS, Value::Null)]).await;
    p.mode("transaction-mode", "put_quota");
    p.run(&[(OFFERS, to("Newsletters"))]).await;
    p.mode("transaction-mode", "");

    // Someone else adds the same rule, which Mailroom only wanted.
    p.write_script(same.as_bytes());
    let view = p.check().await;
    let filed = rule(&view, OFFERS);
    assert_eq!(filed["status"], "saved", "{filed}");
    assert_eq!(filed["installed"], Value::Null);
    assert_eq!(
        p.obstacle(OFFERS, to("Newsletters")).await,
        json!({"code":"edited"})
    );
}

#[tokio::test]
async fn a_stop_is_set_aside_when_the_users_own_rules_changed_since_the_review() {
    let p = provided(OX_HOST);
    p.check().await;
    p.run(&[(OFFERS, to("Newsletters"))]).await;
    let shop = "\r\nif address :is \"from\" \"news@shop.example\" { discard; stop; }\r\n";
    let changed = p.script() + shop;
    p.write_script(changed.as_bytes());
    let view = p.run(&[(OFFERS, Value::Null)]).await;
    let stop = rule(&view, OFFERS);
    assert_eq!(stop["status"], "stop_pending", "{stop}");
    assert_eq!(stop["failed"]["reason"], "changed");
    assert_eq!(p.script(), changed);
}

#[tokio::test]
async fn a_folder_is_created_only_when_the_review_showed_that() {
    let p = provided(OX_HOST);
    p.check().await;
    p.run(&[(OFFERS, to("Newsletters"))]).await;
    // The folder goes, and Mailroom still knows it.
    p.at_provider(|state| {
        let folders = &mut state.synthetic_folders.as_mut().unwrap().inventory;
        folders.mailboxes.retain(|m| m.name.wire != "Newsletters");
    });
    let (_, _, review) = p.preview(&[(UPDATES, to("Newsletters"))]).await;
    let plan = &review["previews"][0]["actions"][0]["filing"];
    assert_eq!(plan["create_folder"], false, "{review}");
    let view = p.run(&[(UPDATES, to("Newsletters"))]).await;
    let filed = rule(&view, UPDATES);
    assert_eq!(filed["status"], "saved", "{filed}");
    assert_eq!(filed["failed"]["reason"], "changed");
    assert!(!p.folders().contains(&"Newsletters".to_owned()));
}

#[tokio::test]
async fn a_folder_that_a_newer_scan_misses_can_be_created_again() {
    let p = provided(OX_HOST);
    p.check().await;
    p.run(&[(OFFERS, to("Newsletters"))]).await;
    p.at_provider(|state| {
        let folders = &mut state.synthetic_folders.as_mut().unwrap().inventory;
        folders.mailboxes.retain(|m| m.name.wire != "Newsletters");
    });
    let script = p.script();
    // The rule and its folder are a minute old, and the scan is new.
    let store = p.f.repo.store(&p.f.account).unwrap();
    let mut state = store.load_state().unwrap();
    let now = crate::census::acquisition::now();
    state.folder_provisioning.history[0].finished_at = Some(now - 60);
    for filing in state.unsubscribe.filings.values_mut() {
        filing.installed.as_mut().unwrap().since = now - 60;
    }
    state.census.last_completed_at = Some(now);
    store.save_state(&mut state).unwrap();
    drop(store);

    // A later scan that did not finish does not bring the folder back.
    use crate::census::ScanState::{Cancelled, Complete};
    for latest in [Cancelled, Complete] {
        let store = p.f.repo.store(&p.f.account).unwrap();
        let mut state = store.load_state().unwrap();
        state.census.acquisition_state = latest;
        store.save_state(&mut state).unwrap();
        drop(store);
        let view = p.open().await;
        assert_eq!(rule(&view, OFFERS)["status"], "destination_missing");
    }
    let picks = [(OFFERS, to("Newsletters"))];
    let (_, _, review) = p.preview(&picks).await;
    let plan = &review["previews"][0]["actions"][0]["filing"];
    assert_eq!(plan["create_folder"], true, "{review}");
    let view = p.run(&picks).await;
    let filed = rule(&view, OFFERS);
    assert_eq!(filed["status"], "active", "{filed}");
    assert_eq!(outcomes(filed)[0], "active");
    assert!(p.folders().contains(&"Newsletters".to_owned()));
    assert_eq!(p.script(), script);
}

/// Confirms `picks` and waits until the first action has started.
async fn started(p: &Provided, picks: &[(&str, Value)]) -> tokio::task::JoinHandle<Value> {
    let (status, input, preview) = p.preview(picks).await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    let running = tokio::spawn({
        let (app, confirm) = (p.app.clone(), combined_confirm(&input, &preview));
        async move { combined(&app, confirm).await.1 }
    });
    for _ in 0..500 {
        let (_, progress) = combined(&p.app, json!({"action":"progress"})).await;
        if progress["batch"]["actions"][0]["state"] == "started" {
            return running;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("the batch never started");
}

async fn cancel(p: &Provided) {
    let (_, progress) = combined(&p.app, json!({"action":"progress"})).await;
    let cancel = json!({"action":"cancel","batch":progress["batch"]["id"]});
    assert_eq!(combined(&p.app, cancel).await.0, StatusCode::OK);
}

#[tokio::test]
async fn a_stop_while_the_server_checks_the_script_leaves_the_rules_alone() {
    let p = provided(OX_HOST);
    p.check().await;
    p.run(&[(UPDATES, to("Newsletters"))]).await;
    let script = p.script();
    p.mode("transaction-mode", "slow_check");
    let running = started(&p, &[(OFFERS, to("Newsletters"))]).await;
    let checking = p.f.root.path().join("checking");
    for _ in 0..2000 {
        if checking.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(checking.exists(), "the upload was never checked");
    cancel(&p).await;
    let view = running.await.unwrap();
    let batches = view["batches"].as_array().unwrap().iter();
    let mut actions = batches.flat_map(|b| b["actions"].as_array().unwrap());
    let stopped = actions.find(|a| a["reason"] == "cancelled");
    assert!(stopped.is_some(), "{}", view["batches"]);
    let view = in_account(&view, &p.f.account);
    assert_eq!(rule(&view, OFFERS)["status"], "saved");
    assert_eq!(p.script(), script);
}

#[tokio::test]
async fn a_stop_while_the_folder_is_created_leaves_the_rules_alone() {
    let p = provided(OX_HOST);
    p.check().await;
    p.mode("folder-mode", "slow_create");
    let running = started(&p, &[(OFFERS, to("Newsletters"))]).await;
    cancel(&p).await;
    let view = running.await.unwrap();
    let action = &view["batches"][0]["actions"][0];
    assert_eq!(action["reason"], "cancelled", "{action}");
    let view = in_account(&view, &p.f.account);
    let filed = rule(&view, OFFERS);
    assert_eq!(filed["status"], "saved");
    assert_eq!(outcomes(filed)[0], "not_run");
    let folder = &filed["activity"][0]["folder"];
    assert_eq!(
        (&folder["name"], &folder["outcome"]),
        (&json!("Newsletters"), &json!("created"))
    );
    assert!(p.folders().contains(&"Newsletters".to_owned()));
    assert_eq!(p.script(), own_rules());
}

#[tokio::test]
async fn a_folder_without_an_answer_is_unclear_until_a_check_reads_the_folders() {
    let p = provided(OX_HOST);
    p.check().await;
    p.mode("folder-mode", "lost");
    let view = p.run(&[(OFFERS, to("Newsletters"))]).await;
    let folder = |view: &Value| rule(view, OFFERS)["activity"][0]["folder"]["outcome"].clone();
    assert_eq!(folder(&view), "no_answer", "{}", rule(&view, OFFERS));
    assert_eq!(outcomes(rule(&view, OFFERS))[0], "not_run");
    p.mode("folder-mode", "");
    let view = p.check().await;
    assert_eq!(folder(&view), "created");
    assert_eq!(outcomes(rule(&view, OFFERS))[0], "not_run");
    assert_eq!(p.script(), own_rules());
}

#[tokio::test]
async fn a_batch_ends_with_the_live_writes_that_it_was_approved_in() {
    let p = provided(OX_HOST);
    p.app.accounts.set_live_writes(true);
    p.check().await;
    p.mode("folder-mode", "slow_create");
    let picks = [(OFFERS, to("Newsletters")), (UPDATES, to("Newsletters"))];
    let running = started(&p, &picks).await;
    let creating = p.f.root.path().join("creating");
    for _ in 0..2000 {
        if creating.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(creating.exists(), "the folder was never created");
    p.app.accounts.set_live_writes(false);
    p.app.accounts.set_live_writes(true);
    let view = running.await.unwrap();
    for action in view["batches"][0]["actions"].as_array().unwrap() {
        assert_eq!(action["reason"], "live_writes_off", "{action}");
    }
    assert_eq!(p.script(), own_rules());
}

#[tokio::test]
async fn choices_that_a_failed_batch_left_are_taken_back() {
    let p = provided(OX_HOST);
    p.check().await;
    p.run(&[(OFFERS, to("Newsletters"))]).await;
    let script = p.script();
    // These stay choices, as the ones of a batch that never started do.
    p.mode("transaction-mode", "put_quota");
    let view = p
        .run(&[(OFFERS, to("Angebote")), (UPDATES, to("Angebote"))])
        .await;
    p.mode("transaction-mode", "");
    assert_eq!(rule(&view, OFFERS)["status"], "change_pending");
    let store = p.f.repo.store(&p.f.account).unwrap();
    let mut saved = store.load_state().unwrap();
    for action in saved.unsubscribe.actions.iter_mut().skip(1) {
        action.events.truncate(1);
    }
    store.save_state(&mut saved).unwrap();
    drop(store);
    let left = subscription_batches::left_behind(&p.f);
    let (_, view) = combined(&p.app, json!({"action":"open","as_of":AS_OF})).await;
    let leftovers = |view: &Value| {
        let mut batches = view["batches"].as_array().unwrap().iter();
        batches.find(|b| b["id"] == left).unwrap()["leftovers"].clone()
    };
    assert_eq!(leftovers(&view), true);
    let remove = json!({"action":"remove_leftovers","batch":left,"as_of":AS_OF});
    let (status, view) = combined(&p.app, remove).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(leftovers(&view), false);
    let view = in_account(&view, &p.f.account);
    let rules = view["filing"]["rules"].as_array().unwrap();
    assert_eq!(rules.len(), 1, "the new choice is gone");
    let earlier = rule(&view, OFFERS);
    assert_eq!(earlier["status"], "active", "{earlier}");
    assert_eq!(earlier["installed"]["destination"], "Newsletters");
    assert_eq!(p.script(), script);
}

#[tokio::test]
async fn a_later_choice_outlives_the_leftovers_of_a_failed_batch() {
    let p = provided(OX_HOST);
    p.check().await;
    p.mode("transaction-mode", "put_quota");
    p.run(&[(OFFERS, to("Newsletters"))]).await;
    p.mode("transaction-mode", "");
    let left = subscription_batches::left_behind(&p.f);
    p.run(&[(OFFERS, to("Angebote"))]).await;
    let remove = json!({"action":"remove_leftovers","batch":left,"as_of":AS_OF});
    combined(&p.app, remove).await;
    let view = p.open().await;
    let filed = rule(&view, OFFERS);
    assert_eq!(filed["status"], "active", "{filed}");
    assert_eq!(filed["installed"]["destination"], "Angebote");
}

#[tokio::test]
async fn an_interrupted_batch_never_activates_a_choice_that_the_user_forgot() {
    let (p, batch) = interrupted().await;
    let view = p.run(&[(UPDATES, Value::Null)]).await;
    let mut rules = view["filing"]["rules"].as_array().unwrap().iter();
    assert!(!rules.any(|r| r["list_id"] == UPDATES));
    let (_, view) = combined(&p.app, json!({"action":"open","as_of":AS_OF})).await;
    let older = view["batches"].as_array().unwrap().iter();
    let older = older.into_iter().find(|b| b["id"] == batch["id"]).unwrap();
    assert_eq!(continues(older), [""; 0], "{older}");

    let (_, view) = resume(&p.app, &batch["id"]).await;
    assert_eq!(p.script(), own_rules(), "{view}");
}

#[tokio::test]
async fn a_rule_change_that_never_started_continues_or_is_left_out() {
    let (p, batch) = interrupted().await;
    let (status, view) = resume(&p.app, &batch["id"]).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert!(p.script().contains("fileinto \"Newsletters\""), "{view}");

    let (p, batch) = interrupted().await;
    let entry = batch["actions"][1]["entry"].clone();
    let leave = json!({"action":"dismiss","account":p.f.account.id,"entry":entry,"as_of":AS_OF});
    let (status, view) = combined(&p.app, leave).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    let batches = view["batches"].as_array().unwrap();
    let left = batches.iter().find(|b| b["id"] == batch["id"]).unwrap();
    assert_eq!(left["actions"][1]["reason"], "cancelled", "{left}");
    assert_eq!(left["actions"][1]["open"], false);
    let (status, _) = resume(&p.app, &batch["id"]).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(p.script(), own_rules());
}

/// The provider and the batch after Mailroom closed while it created the folder for
/// `OFFERS`. The rule for `UPDATES` never started.
async fn interrupted() -> (Provided, Value) {
    let p = provided(OX_HOST);
    p.check().await;
    p.run(&[(UPDATES, to("Newsletters"))]).await;
    p.run(&[(UPDATES, Value::Null)]).await;

    p.mode("folder-mode", "slow_create");
    let picks = [(OFFERS, to("Angebote")), (UPDATES, to("Newsletters"))];
    // Read before the fake folder server saves its own state.
    let provider = p.script();
    let running = started(&p, &picks).await;
    let (data, saved) = (p.f.root.path().join("data"), p.f.root.path().join("saved"));
    subscription_batches::copy(&data, &saved);
    running.await.unwrap();
    std::fs::remove_dir_all(&data).unwrap();
    subscription_batches::copy(&saved, &data);
    p.write_script(provider.as_bytes());
    p.mode("folder-mode", "");

    let (_, view) = combined(&p.app, json!({"action":"open","as_of":AS_OF})).await;
    let batches = view["batches"].as_array().unwrap().iter();
    let waiting: Vec<_> = batches.filter(|b| !continues(b).is_empty()).collect();
    assert_eq!(waiting.len(), 1, "{}", view["batches"]);
    let second = &waiting[0]["actions"][1];
    assert_eq!(second["state"], "waiting");
    assert_eq!(second["open"], true, "the user still has to decide");
    let batch = waiting[0].clone();
    assert_eq!(continues(&batch), [second["entry"].as_str().unwrap()]);
    (p, batch)
}

#[tokio::test]
async fn a_rule_change_asks_in_the_dialog_and_a_saved_choice_does_not() {
    let mut p = provided(OX_HOST);
    p.app = with_dialog(p.app);
    p.check().await;
    let asked = Asked::default();
    answers(&p.app, &asked, Outcome::Cancelled, Meanwhile::Nothing);
    let file = [(OFFERS, to("Newsletters"))];
    let (_, input, review) = p.preview(&file).await;
    let (status, refused) = combined(&p.app, combined_confirm(&input, &review)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused["code"], "approval_cancelled");
    assert_eq!(p.writes(), 0);
    let said = asked.lock().unwrap()[0].en.actions.clone();
    assert!(
        said[0].contains("Create the folder Newsletters"),
        "{said:?}"
    );

    answers(&p.app, &asked, Outcome::Approved, Meanwhile::Nothing);
    p.run(&file).await;
    assert_eq!(asked.lock().unwrap().len(), 2);

    // The stop is only saved while the user's own rules are not known.
    drop(p.sieve.take());
    p.check().await;
    p.sieve = Some(Sieve::start(p.f.root.path(), &p.f.account.id, true));
    let own = "\r\nif address :is \"from\" \"news@shop.example\" { discard; stop; }\r\n";
    p.write_script((p.script() + own).as_bytes());
    let (stop, writes) = ([(OFFERS, Value::Null)], p.writes());
    let view = p.run(&stop).await;
    assert_eq!(rule(&view, OFFERS)["status"], "stop_pending");
    assert_eq!(asked.lock().unwrap().len(), 2, "a saved choice stays here");
    assert_eq!(p.writes(), writes);

    p.check().await;
    p.run(&stop).await;
    assert_eq!(asked.lock().unwrap().len(), 3);
    assert_ne!(p.writes(), writes);
}

#[tokio::test]
async fn switching_live_writes_while_a_rule_waits_for_approval_needs_a_fresh_review() {
    let mut p = provided(OX_HOST);
    p.app = with_dialog(p.app);
    p.app.accounts.set_live_writes(true);
    p.check().await;
    let asked = Asked::default();
    answers(
        &p.app,
        &asked,
        Outcome::Approved,
        Meanwhile::LiveWritesSwitch,
    );
    let (_, input, review) = p.preview(&[(OFFERS, to("Newsletters"))]).await;
    let (_, answer) = combined(&p.app, combined_confirm(&input, &review)).await;
    assert_eq!(answer["set_aside"], json!([]), "{answer}");
    assert!(answer["review"]["receipt"].is_string(), "{answer}");
    assert_eq!(p.writes(), 0);
}

#[tokio::test]
async fn a_lost_stop_is_not_done_while_an_edited_rule_is_there() {
    let p = provided(OX_HOST);
    p.check().await;
    p.run(&[(OFFERS, to("Newsletters"))]).await;
    let edited = p.script().replace("\"Newsletters\"", "\"Elsewhere\"");
    p.mode("transaction-mode", "put_lost");
    p.run(&[(OFFERS, Value::Null)]).await;
    p.mode("transaction-mode", "");
    p.write_script(edited.as_bytes());
    let view = p.check().await;
    let stop = rule(&view, OFFERS);
    assert_eq!(stop["status"], "edited", "{stop}");
    assert_eq!(outcomes(stop)[0], "not_run");
    assert_eq!(stop["failed"]["reason"], "changed");
    assert_eq!(p.script(), edited);
}

#[tokio::test]
async fn a_lost_stop_is_not_done_while_the_rule_runs_without_its_marks() {
    let p = provided(OX_HOST);
    p.check().await;
    p.run(&[(OFFERS, to("Newsletters"))]).await;
    let unmarked: String = (p.script().split_inclusive('\n'))
        .filter(|row| !row.starts_with("# mailroom:") && !row.starts_with("#@ "))
        .collect();
    assert!(unmarked.contains("offers.shop.example"));
    p.mode("transaction-mode", "put_lost");
    p.run(&[(OFFERS, Value::Null)]).await;
    p.mode("transaction-mode", "");
    p.write_script(unmarked.as_bytes());
    let view = p.check().await;
    let stop = rule(&view, OFFERS);
    assert_eq!(stop["status"], "edited", "{stop}");
    assert_eq!(outcomes(stop)[0], "not_run");
    assert_eq!(p.script(), unmarked);

    // Once the rule itself is gone, the list is no longer filed.
    p.write_script(OX_HOST);
    let view = p.check().await;
    let rules = view["filing"]["rules"].as_array().unwrap().iter();
    assert!(
        !rules.into_iter().any(|r| r["status"] == "edited"),
        "{view}"
    );
}

#[tokio::test]
async fn a_failed_check_needs_attention_and_keeps_the_last_successful_one() {
    let mut p = provided(OX_HOST);
    p.check().await;
    let view = p.run(&[(OFFERS, to("Newsletters"))]).await;
    let filed = rule(&view, OFFERS);
    assert_eq!(filed["installed"]["check_failed_at"], Value::Null);
    assert_eq!(filed["needs_attention"], false, "{filed}");
    let checked = filed["installed"]["checked_at"].clone();

    drop(p.sieve.take());
    let view = p.check().await;
    let filed = rule(&view, OFFERS);
    assert_eq!(filed["status"], "active", "nothing says that it stopped");
    assert_eq!(filed["installed"]["checked_at"], checked);
    assert!(filed["installed"]["check_failed_at"].is_i64(), "{filed}");
    assert_eq!(filed["needs_attention"], true);

    p.sieve = Some(Sieve::start(p.f.root.path(), &p.f.account.id, true));
    let view = p.check().await;
    let filed = rule(&view, OFFERS);
    assert_eq!(filed["installed"]["check_failed_at"], Value::Null);
    assert_eq!(filed["needs_attention"], false);
}

#[tokio::test]
async fn the_page_learns_who_gets_a_list_that_only_its_rule_still_names() {
    let p = provided(own_rules().as_bytes());
    p.check().await;
    let view = p.run(&[(OFFERS, to("Shops"))]).await;
    let rule = rule(&view, OFFERS);
    let (key, address) = (&rule["list_key"], rule["recipient"].as_str().unwrap());
    let elsewhere = vec!["zoe@elsewhere.example".to_owned()];
    let listing = [(address.to_owned(), elsewhere.clone())].into();
    shared_alias::change(&p.f, &p.f.account, |state| {
        let folders = state.census.folders.values_mut();
        for message in folders.flat_map(|f| f.messages.values_mut()) {
            let lists = message.headers.evidence.get_mut("list-id");
            for list in lists.into_iter().flatten().filter(|l| *l == OFFERS) {
                *list = "<other.shop.example>".into();
            }
        }
        let at = super::super::subscription_run::now() - 3600;
        record_forwarding(state, &listing, KeySlot::A, at);
    });

    let (status, view) = combined(&p.app, json!({"action":"open","as_of":AS_OF})).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    let account = in_account(&view, &p.f.account);
    let rows = account["report"]["rows"].as_array().unwrap();
    assert!(rows.iter().all(|r| r["list_key"] != *key), "{rows:?}");
    assert_eq!(
        view["reaches"][key.as_str().unwrap()],
        json!({"accounts":[],"other_mailboxes":elsewhere})
    );
}

use super::*;
use axum::{body::Body, http::Request};
use http_body_util::BodyExt;
use tower::ServiceExt;

async fn command(
    state: &Arc<AppState>,
    account: &str,
    value: serde_json::Value,
    expected: StatusCode,
) -> serde_json::Value {
    let response = super::super::super::router(state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/accounts/backlog")
                .header("Host", crate::server::ADDRESS)
                .header("Origin", crate::server::ORIGIN)
                .header("Content-Type", "application/json")
                .header("X-Mailroom-Token", state.token.as_str())
                .body(Body::from(
                    json!({"account":account,"command":value}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), expected);
    assert_eq!(response.headers()["cache-control"], "no-store");
    serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap()
}

#[tokio::test]
async fn separate_archive_http_preview_confirmation_execution_and_undo() {
    for provider in [Provider::MailboxOrg, Provider::Gmail] {
        let state = Arc::new(AppState::new(true));
        let repo = state.accounts.repository().unwrap();
        let account = repo
            .create(
                provider,
                "archive-owner@example.test".into(),
                &SecretValue::new(b"invented".to_vec()),
            )
            .unwrap();
        {
            let store = repo.store(&account).unwrap();
            let mut saved = store.load_state().unwrap();
            let mut input: crate::engine::PreviewInput =
                serde_json::from_str(include_str!("../../../examples/sample.json")).unwrap();
            input.context.account = account.id.as_str().into();
            input.messages.truncate(1);
            input.messages[0].current_folder = "INBOX".into();
            input.messages[0].headers = "From: archive-person@unmatched.example.test\r\nTo: owner@home.example.test\r\nDelivered-To: owner@home.example.test\r\nSubject: Personal note\r\nMessage-ID: <archive-http@example.test>\r\n\r\n".into();
            let mut census = crate::engine::synthetic_census(&input).unwrap();
            census.folder_roles.insert(
                if provider == Provider::Gmail {
                    "[Gmail]/All Mail"
                } else {
                    "Archiv"
                }
                .into(),
                [if provider == Provider::Gmail {
                    "all"
                } else {
                    "archive"
                }
                .into()]
                .into(),
            );
            for message in census
                .folders
                .get_mut("INBOX")
                .unwrap()
                .messages
                .values_mut()
            {
                message.internal_date = "01-May-2024 00:00:00 +0000".into();
                message.flags = [r"\Answered".into()].into();
                message.gmail_message_id = Some("1001".into());
                message.gmail_labels = [r"\Inbox".into(), "Other".into()].into();
            }
            saved.census = census.into();
            saved.workspace = Some(crate::rules::workspace::Workspace {
                revision: 1,
                input: crate::rules::workspace::WorkspaceInput {
                    documents: input.documents,
                    pins: vec![],
                    as_of: input.as_of,
                    baseline: crate::rules::proof::Baseline::Current,
                },
            });
            store.save_state(&mut saved).unwrap();
        }
        let id = account.id.as_str();
        let sort = json!({"scope":"inbox","protect_flagged":true,"selected":null});
        let archive = json!({"scope":"inbox","protect_flagged":true,"selected":null,"intent":"archive_unmatched"});
        let ordinary = command(
            &state,
            id,
            json!({"action":"preview","options":sort}),
            StatusCode::OK,
        )
        .await;
        assert_eq!(ordinary["plan"]["changes"].as_array().unwrap().len(), 0);
        let p = command(
            &state,
            id,
            json!({"action":"preview","options":archive}),
            StatusCode::OK,
        )
        .await;
        assert_eq!(p["plan"]["changes"].as_array().unwrap().len(), 1);
        assert_ne!(p["receipt"], ordinary["receipt"]);
        for (receipt, confirmed) in [(&ordinary["receipt"], true), (&p["receipt"], false)] {
            command(
                &state,
                id,
                json!({"action":"start","options":archive,"receipt":receipt,"confirmed":confirmed}),
                StatusCode::UNPROCESSABLE_ENTITY,
            )
            .await;
        }
        command(
            &state,
            id,
            json!({"action":"start","options":archive,"receipt":p["receipt"],"confirmed":true}),
            StatusCode::OK,
        )
        .await;
        let done = command(
            &state,
            id,
            json!({"action":"advance","run":p["receipt"]}),
            StatusCode::OK,
        )
        .await;
        assert_eq!(done["runs"][0]["status"], "completed");
        assert_eq!(
            done["runs"][0]["plan"]["options"]["intent"],
            "archive_unmatched"
        );
        let undo = command(
            &state,
            id,
            json!({"action":"undo_preview","run":p["receipt"]}),
            StatusCode::OK,
        )
        .await;
        let undone = command(
            &state,
            id,
            json!({"action":"undo","run":p["receipt"],"receipt":undo["receipt"],"confirmed":true}),
            StatusCode::OK,
        )
        .await;
        assert_eq!(undone["runs"][0]["undo"][0]["state"], "restored");
        println!(
            "MAILROOM_ARCHIVE_FIXTURE {}",
            json!({"provider":provider,"ordinary":ordinary,"preview":p,"completed":done,"undone":undone})
        );
    }
}

#[tokio::test]
async fn a_list_cleanup_lists_previews_runs_and_undoes_over_http() {
    let state = Arc::new(AppState::new(true));
    let repo = state.accounts.repository().unwrap();
    let account = repo
        .create(
            Provider::MailboxOrg,
            "cleanup-owner@example.test".into(),
            &SecretValue::new(b"invented".to_vec()),
        )
        .unwrap();
    let id = account.id.as_str();
    let scope = json!({"list_id":"offers.shop.example","recipient":"alias@home.example.test"});
    let list = json!({"action":"list","scope":scope});
    let unscanned = command(&state, id, list.clone(), StatusCode::UNPROCESSABLE_ENTITY).await;
    assert_eq!(unscanned["code"], "scan_incomplete");
    {
        let store = repo.store(&account).unwrap();
        let mut saved = store.load_state().unwrap();
        let mut input: crate::engine::PreviewInput =
            serde_json::from_str(include_str!("../../../examples/sample.json")).unwrap();
        input.context.account = id.into();
        input.messages.truncate(1);
        input.messages[0].current_folder = "INBOX".into();
        input.messages[0].headers = "From: news@shop.example\r\nTo: alias@home.example.test\r\nDelivered-To: alias@home.example.test\r\nSubject: Offers\r\nList-Id: <offers.shop.example>\r\nMessage-ID: <cleanup-http@example.test>\r\n\r\n".into();
        saved.census = crate::engine::synthetic_census(&input).unwrap().into();
        saved.workspace = Some(crate::rules::workspace::Workspace {
            revision: 1,
            input: crate::rules::workspace::WorkspaceInput {
                documents: input.documents,
                pins: vec![],
                as_of: input.as_of,
                baseline: crate::rules::proof::Baseline::Current,
            },
        });
        store.save_state(&mut saved).unwrap();
    }
    let nameless = json!({"action":"list","scope":{"list_id":"","recipient":"a@example.test"}});
    let refused = command(&state, id, nameless, StatusCode::UNPROCESSABLE_ENTITY).await;
    assert_eq!(refused["code"], "list_scope");
    let listed = command(&state, id, list, StatusCode::OK).await;
    assert_eq!(listed["messages"][0]["subject"], "Offers");
    assert_eq!(listed["actions"]["mark_read"], serde_json::Value::Null);
    let options = |placement| {
        let message = &listed["messages"][0];
        json!({"scope":"inbox","protect_flagged":false,"selected":null,"intent":{"clean_up_list":{
            "scope": listed["scope"], "placement": placement, "uidvalidity": listed["uidvalidity"],
            "messages": [{"uid":message["uid"],"state":message["state"],"read":message["read"],"flagged":message["flagged"]}]
        }}})
    };
    let elsewhere = options(json!({"kind":"file","folder":"Missing"}));
    let refused = command(
        &state,
        id,
        json!({"action":"preview","options":elsewhere}),
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await;
    assert_eq!(refused["code"], "cleanup_unavailable");
    let trash = options(json!({"kind":"trash"}));
    let p = command(
        &state,
        id,
        json!({"action":"preview","options":trash}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(p["plan"]["changes"][0]["destination"], "Trash");
    let run = &p["receipt"];
    for (action, expected) in [
        (
            json!({"action":"start","options":trash,"receipt":run,"confirmed":false}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            json!({"action":"start","options":trash,"receipt":run,"confirmed":true}),
            StatusCode::OK,
        ),
    ] {
        command(&state, id, action, expected).await;
    }
    let done = command(
        &state,
        id,
        json!({"action":"advance","run":run}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(done["runs"][0]["status"], "completed");
    assert_eq!(done["undo_deadlines"][0]["run"], *run);
    let undo = json!({"action":"undo_preview","run":run});
    let undo = command(&state, id, undo, StatusCode::OK).await;
    let undone = command(
        &state,
        id,
        json!({"action":"undo","run":run,"receipt":undo["receipt"],"confirmed":true}),
        StatusCode::OK,
    )
    .await;
    assert_eq!(undone["runs"][0]["undo"][0]["state"], "restored");
}

/// An account of `provider` with one scanned, unread mail of a mailing list.
fn with_offer(state: &AppState, provider: Provider) -> String {
    let repo = state.accounts.repository().unwrap();
    let password = SecretValue::new(b"invented".to_vec());
    let account = repo
        .create(provider, "cleanup-owner@example.test".into(), &password)
        .unwrap();
    let store = repo.store(&account).unwrap();
    let mut saved = store.load_state().unwrap();
    let mut input: crate::engine::PreviewInput =
        serde_json::from_str(include_str!("../../../examples/sample.json")).unwrap();
    input.context.account = account.id.as_str().into();
    input.messages.truncate(1);
    input.messages[0].current_folder = "INBOX".into();
    input.messages[0].headers = "From: news@shop.example\r\nTo: alias@home.example.test\r\nDelivered-To: alias@home.example.test\r\nSubject: Offers\r\nList-Id: <offers.shop.example>\r\nMessage-ID: <cleanup-http@example.test>\r\n\r\n".into();
    let mut census = crate::engine::synthetic_census(&input).unwrap();
    let inbox = census.folders.get_mut("INBOX").unwrap();
    for message in inbox.messages.values_mut() {
        message.flags.clear();
        message.gmail_message_id = Some("1001".into());
        message.gmail_labels = [r"\Inbox".into()].into();
    }
    saved.census = census.into();
    saved.workspace = Some(crate::rules::workspace::Workspace {
        revision: 1,
        input: crate::rules::workspace::WorkspaceInput {
            documents: input.documents,
            pins: vec![],
            as_of: input.as_of,
            baseline: crate::rules::proof::Baseline::Current,
        },
    });
    store.save_state(&mut saved).unwrap();
    account.id.as_str().into()
}

async fn cleanup(
    state: &Arc<AppState>,
    id: &str,
    placement: &str,
    mark_read: bool,
) -> (serde_json::Value, serde_json::Value) {
    let scope = json!({"list_id":"offers.shop.example","recipient":"alias@home.example.test"});
    let list = json!({"action":"list","scope":scope});
    let listed = command(state, id, list, StatusCode::OK).await;
    let message = &listed["messages"][0];
    let mut cleanup = json!({
        "scope": listed["scope"], "placement": {"kind": placement},
        "uidvalidity": listed["uidvalidity"],
        "messages": [{"uid":message["uid"],"state":message["state"],"read":message["read"],"flagged":message["flagged"]}]
    });
    if mark_read {
        cleanup["mark_read"] = true.into();
    }
    let options = json!({"scope":"inbox","protect_flagged":false,"selected":null,"intent":{"clean_up_list":cleanup}});
    let preview = json!({"action":"preview","options":options});
    let preview = command(state, id, preview, StatusCode::OK).await;
    (options, preview)
}

#[tokio::test]
async fn the_read_state_is_approved_and_undone_on_its_own_over_http() {
    for (provider, undoable) in [(Provider::MailboxOrg, true), (Provider::Gmail, false)] {
        let state = Arc::new(AppState::new(true));
        let id = with_offer(&state, provider);
        let (options, preview) = cleanup(&state, &id, "archive", true).await;
        assert_eq!(preview["read_undo"], undoable);
        let run = &preview["receipt"];
        let start = |without_undo: bool| json!({"action":"start","options":options,"receipt":run,"confirmed":true,"without_undo":without_undo});
        let unprocessable = StatusCode::UNPROCESSABLE_ENTITY;
        command(&state, &id, start(undoable), unprocessable).await;
        command(&state, &id, start(!undoable), StatusCode::OK).await;
        let advance = json!({"action":"advance","run":run});
        let done = command(&state, &id, advance, StatusCode::OK).await;
        let read = &done["read_state"][run.as_str().unwrap()];
        assert_eq!(read["marked"], 1);
        assert_eq!(read["undoable"], u32::from(undoable));
        let part = json!({"action":"undo_preview","run":run,"part":"read_state"});
        if !undoable {
            command(&state, &id, part, unprocessable).await;
            continue;
        }
        let part = command(&state, &id, part, StatusCode::OK).await;
        assert_eq!(part["messages"].as_array().unwrap().len(), 1);
        let undo = |confirmed: bool| json!({"action":"undo","run":run,"part":"read_state","receipt":part["receipt"],"confirmed":confirmed});
        command(&state, &id, undo(false), unprocessable).await;
        let undone = command(&state, &id, undo(true), StatusCode::OK).await;
        let read = &undone["read_state"][run.as_str().unwrap()];
        assert_eq!(read["undo"]["restored"], 1);
        assert_eq!(
            undone["runs"][0]["undo"],
            json!([{"state":"not_requested"}])
        );
        let filing = json!({"action":"undo_preview","run":run});
        let filing = command(&state, &id, filing, StatusCode::OK).await;
        assert_eq!(filing["eligible"], json!([0]));
    }
}

#[tokio::test]
async fn gmail_trash_can_be_undone_for_30_days_over_http() {
    let state = Arc::new(AppState::new(true));
    let id = with_offer(&state, Provider::Gmail);
    let (options, preview) = cleanup(&state, &id, "trash", false).await;
    let run = &preview["receipt"];
    let start = json!({"action":"start","options":options,"receipt":run,"confirmed":true});
    command(&state, &id, start, StatusCode::OK).await;
    let advance = json!({"action":"advance","run":run});
    let done = command(&state, &id, advance, StatusCode::OK).await;
    let completed = done["runs"][0]["completed_at"].as_i64().unwrap();
    let until = done["undo_deadlines"][0]["undo_until"].as_i64().unwrap();
    assert_eq!(until - completed, 30 * 86_400);
}

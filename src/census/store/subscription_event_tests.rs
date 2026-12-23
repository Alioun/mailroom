use super::agent_rejection_tests::{append_frame, stage};
use super::*;
use serde_json::json;

#[test]
fn subscription_events_require_schema_thirty_four_in_snapshots_and_frames() {
    let (_root, store, saved) = crate::rules::landing::tests::fixture_for(
        "subscription-event-schema",
        "",
        crate::rules::composition::Placement::Block {},
    );
    let approved = json!([{"at": 1, "source": "user", "step": {"approved": {"facts": "digest"}}}]);
    let mut acted = saved.clone();
    acted.unsubscribe.actions = serde_json::from_value(json!([{
        "id": "request", "subscription": "list", "sender": "news@shop.example",
        "recipient": "alias@me.example", "list_id": null, "method": "one_click",
        "host": "shop.example", "target": {"link": {"uri": "https://shop.example/leave"}},
        "payload_digest": "", "source_ids": [], "events": approved
    }]))
    .unwrap();
    let mut continued = saved.clone();
    continued.unsubscribe.later = serde_json::from_value(json!({"earlier": approved})).unwrap();

    for changed in [&acted, &continued] {
        stage(&store, 33, changed);
        assert!(
            matches!(store.load_state(), Err(CensusError::UnsupportedVersion)),
            "schema 33 snapshot with events"
        );
        stage(&store, 33, &saved);
        assert!(store.load_state().is_ok(), "schema 33 without events");
        append_frame(
            &store,
            saved.revision + 1,
            "unsubscribe",
            (&saved.unsubscribe, &changed.unsubscribe),
        );
        assert!(
            matches!(store.load_state(), Err(CensusError::UnsupportedVersion)),
            "schema 33 frame adding events"
        );
        stage(&store, 34, changed);
        let loaded = store.load_state().unwrap().unsubscribe;
        assert!(loaded.actions == changed.unsubscribe.actions);
        assert_eq!(loaded.later, changed.unsubscribe.later);
    }
}

#[test]
fn cleared_choices_require_schema_thirty_six_in_snapshots_and_frames() {
    let (_root, store, saved) = crate::rules::landing::tests::fixture_for(
        "cleared-choice-schema",
        "",
        crate::rules::composition::Placement::Block {},
    );
    for step in [
        json!({"keep_cleared": {"seen": ["message"]}}),
        json!("dismissed"),
    ] {
        let mut changed = saved.clone();
        changed.unsubscribe.later =
            serde_json::from_value(json!({"earlier": [{"at": 1, "source": "user", "step": step}]}))
                .unwrap();
        stage(&store, 35, &changed);
        assert!(
            matches!(store.load_state(), Err(CensusError::UnsupportedVersion)),
            "schema 35 snapshot with a cleared choice"
        );
        stage(&store, 35, &saved);
        assert!(store.load_state().is_ok(), "schema 35 without one");
        append_frame(
            &store,
            saved.revision + 1,
            "unsubscribe",
            (&saved.unsubscribe, &changed.unsubscribe),
        );
        assert!(
            matches!(store.load_state(), Err(CensusError::UnsupportedVersion)),
            "schema 35 frame adding one"
        );
        stage(&store, 36, &changed);
        let loaded = store.load_state().unwrap().unsubscribe;
        assert_eq!(loaded.later, changed.unsubscribe.later);
    }
}

#[test]
fn aliases_in_actions_require_schema_thirty_nine_in_snapshots_and_frames() {
    let (_root, store, saved) = crate::rules::landing::tests::fixture_for(
        "shared-request-schema",
        "",
        crate::rules::composition::Placement::Block {},
    );
    let own = json!([{
        "id": "request", "subscription": "list", "sender": "news@shop.example",
        "recipient": "alias@me.example", "list_id": null, "method": "one_click",
        "host": "shop.example", "target": null, "payload_digest": "", "source_ids": [],
        "events": [{"at": 1, "source": "user", "step": {"approved": {"facts": "digest"}}}]
    }]);
    let mut earlier = saved.clone();
    earlier.unsubscribe.actions = serde_json::from_value(own.clone()).unwrap();
    let refused =
        |store: &EncryptedStore| matches!(store.load_state(), Err(CensusError::UnsupportedVersion));
    let mut changed = saved.clone();
    let name = json!({"account": "a", "login": "me@me.example"});
    for (field, value) in [
        (
            "relayed",
            json!({"alias": "alias@me.example", "list_id": null}),
        ),
        ("lifted_keeps", json!([name])),
        (
            "reaches",
            json!({"accounts": [name], "other_mailboxes": ["family@me.example"]}),
        ),
        (
            "shared",
            json!({
                "alias": "alias@me.example", "list_id": "offers.shop.example",
                "accounts": [name], "sent_by": name
            }),
        ),
    ] {
        let mut action = own.clone();
        action[0][field] = value;
        changed.unsubscribe.actions = serde_json::from_value(action).unwrap();
        stage(&store, 38, &changed);
        assert!(refused(&store), "{field}");
    }
    stage(&store, 38, &earlier);
    assert!(
        store.load_state().is_ok(),
        "schema 38 with an account's own request"
    );
    append_frame(
        &store,
        saved.revision + 1,
        "unsubscribe",
        (&earlier.unsubscribe, &changed.unsubscribe),
    );
    assert!(refused(&store));
    stage(&store, 39, &changed);
    let loaded = store.load_state().unwrap().unsubscribe;
    assert!(loaded.actions == changed.unsubscribe.actions);
}

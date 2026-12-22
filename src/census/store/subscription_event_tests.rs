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

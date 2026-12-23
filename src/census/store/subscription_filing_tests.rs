use super::agent_rejection_tests::{append_frame, stage};
use super::*;
use serde_json::json;

#[test]
fn filing_rules_require_schema_forty_in_snapshots_and_frames() {
    let (_root, store, saved) = crate::rules::landing::tests::fixture_for(
        "subscription-filing-schema",
        "",
        crate::rules::composition::Placement::Block {},
    );
    let rule = json!({
        "id": "user.file.0123456789abcdef", "list_id": "<news.shop.example>",
        "recipient": "alias@me.example", "folder": "Newsletters", "exception": false
    });
    let mut chosen = saved.clone();
    chosen.unsubscribe.filings = serde_json::from_value(json!({"user.file.0123456789abcdef": {
        "subscription": "list", "sender": "news@shop.example",
        "recipient": "alias@me.example", "list_id": "<news.shop.example>",
        "manager": "mailroom", "wanted": rule
    }}))
    .unwrap();
    // The rule is gone, and its history stays.
    let mut stopped = saved.clone();
    stopped.unsubscribe.later = serde_json::from_value(json!({"earlier": [
        {"at": 1, "source": "provider", "step": {"filing": {"outcome": "stopped"}}}
    ]}))
    .unwrap();

    for changed in [&chosen, &stopped] {
        stage(&store, 39, changed);
        assert!(
            matches!(store.load_state(), Err(CensusError::UnsupportedVersion)),
            "schema 39 snapshot with a filing rule"
        );
        stage(&store, 39, &saved);
        assert!(store.load_state().is_ok(), "schema 39 without one");
        append_frame(
            &store,
            saved.revision + 1,
            "unsubscribe",
            (&saved.unsubscribe, &changed.unsubscribe),
        );
        assert!(
            matches!(store.load_state(), Err(CensusError::UnsupportedVersion)),
            "schema 39 frame adding one"
        );
        stage(&store, 40, changed);
        let loaded = store.load_state().unwrap().unsubscribe;
        assert!(loaded.filings == changed.unsubscribe.filings);
        assert_eq!(loaded.later, changed.unsubscribe.later);
    }
}

use super::agent_rejection_tests::{append_frame, stage};
use super::*;

#[test]
fn subscription_setup_requires_schema_thirty_seven_in_snapshots_and_frames() {
    let (_root, store, saved) = crate::rules::landing::tests::fixture_for(
        "subscription-setup-schema",
        "",
        crate::rules::composition::Placement::Block {},
    );
    let mut changed = saved.clone();
    crate::unsubscribe::setup::tests::prove(
        &mut changed,
        crate::acquisition::Provider::MailboxOrg,
        &["alias@me.example"],
    );
    stage(&store, 36, &changed);
    assert!(matches!(
        store.load_state(),
        Err(CensusError::UnsupportedVersion)
    ));
    stage(&store, 36, &saved);
    assert!(store.load_state().is_ok(), "schema 36 without setup");
    append_frame(
        &store,
        saved.revision + 1,
        "setup",
        (&saved.setup, &changed.setup),
    );
    assert!(matches!(
        store.load_state(),
        Err(CensusError::UnsupportedVersion)
    ));
    stage(&store, 37, &changed);
    assert_eq!(store.load_state().unwrap().setup, changed.setup);
}

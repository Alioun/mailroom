use super::*;
use crate::acquisition::Provider;
use crate::rules::workspace::{self, Workspace, WorkspaceInput};
fn input() -> WorkspaceInput {
    let sample: serde_json::Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/pre-core-sample.json")).unwrap();
    let mut documents: crate::engine::Documents =
        serde_json::from_value(sample["documents"].clone()).unwrap();
    documents.override_yaml = documents.override_yaml.replace(
        "archive@example.net",
        "synthetic-accounting-marker@example.test",
    );
    documents
        .override_yaml
        .push_str("\n# synthetic private workspace document marker\n");
    WorkspaceInput {
        documents,
        pins: vec![],
        as_of: 1792886400,
        baseline: crate::rules::proof::Baseline::Current,
    }
}
#[test]
fn migrates_actual_v1_sqlite_keeps_census_and_adds_no_approval() {
    let dir = tempfile::tempdir().unwrap();
    let account = AccountId::new("migration-fixture").unwrap();
    let secret = LocalSecret::from_bytes(vec![19; 32]).unwrap();
    let store =
        EncryptedStore::new(dir.path().into(), CensusKeys::derive(&secret, &account)).unwrap();
    let mut original = Census::new(account.clone());
    original.account_login = Some("synthetic-owner@example.test".into());
    original
        .confirm_address("synthetic-owner@example.test", true)
        .unwrap();
    original
        .reconcile_folder("synthetic-private-folder", 7, [1].into_iter().collect())
        .unwrap();
    original
        .folders
        .get_mut("synthetic-private-folder")
        .unwrap()
        .insert(crate::census::demo::fixture(1).unwrap())
        .unwrap();
    store
        .stage_snapshot(1, &serde_json::to_string(&original).unwrap())
        .unwrap()
        .persist(store.path())
        .unwrap();
    let mut migrated = store.load_state().unwrap();
    assert_eq!(migrated.census, original);
    assert!(migrated.workspace.is_none());
    assert!(migrated.exports.is_empty());
    migrated.workspace = Some(Workspace {
        revision: 1,
        input: input(),
    });
    store.save_state(&mut migrated).unwrap();
    let mut census = store.load().unwrap();
    census.account_login = Some("synthetic-second@example.test".into());
    census
        .confirm_address("synthetic-second@example.test", true)
        .unwrap();
    store.save(&census).unwrap();
    assert_eq!(store.load_state().unwrap().workspace.unwrap().revision, 1);
    let mut stale = migrated.clone();
    assert!(store.save_state(&mut stale).is_err());
    drop(store);
    let reopened =
        EncryptedStore::new(dir.path().into(), CensusKeys::derive(&secret, &account)).unwrap();
    let state = reopened.load_state().unwrap();
    assert!(
        state
            .census
            .confirmed_own_addresses
            .contains("synthetic-second@example.test")
    );
    assert_eq!(state.workspace.unwrap().input.documents, input().documents);
    let bytes = fs::read(reopened.path()).unwrap();
    for marker in [
        b"synthetic-private-folder".as_slice(),
        b"synthetic-accounting-marker@example.test",
        b"preset_yaml",
        b"synthetic private workspace document marker",
        b"synthetic-second@example.test",
    ] {
        assert!(!bytes.windows(marker.len()).any(|w| w == marker));
    }
    reopened
        .stage_snapshot(2, "{invalid-json")
        .unwrap()
        .persist(reopened.path())
        .unwrap();
    let corrupt = fs::read(reopened.path()).unwrap();
    assert!(matches!(reopened.load_state(), Err(CensusError::Storage)));
    assert!(reopened.save_state(&mut migrated).is_err());
    assert_eq!(fs::read(reopened.path()).unwrap(), corrupt);
    reopened
        .stage_snapshot(999, "{}")
        .unwrap()
        .persist(reopened.path())
        .unwrap();
    assert!(matches!(
        reopened.load_state(),
        Err(CensusError::UnsupportedVersion)
    ));
    assert!(reopened.save_state(&mut migrated).is_err());
}
#[test]
fn receipts_bind_raw_documents_state_pins_proof_and_exact_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let account = AccountId::new("receipt-fixture").unwrap();
    let store = EncryptedStore::new(
        dir.path().into(),
        CensusKeys::derive(&LocalSecret::random(), &account),
    )
    .unwrap();
    store.save(&Census::new(account.clone())).unwrap();
    let mut state = store.load_state().unwrap();
    state.workspace = Some(Workspace {
        revision: 1,
        input: input(),
    });
    store.save_state(&mut state).unwrap();
    let preview = workspace::preview(
        &state,
        &crate::rules::workspace::WorkspaceContext::local(Provider::MailboxOrg),
        store.keys(),
    )
    .unwrap();
    let rejects = |state: &mut AccountState| {
        assert!(
            workspace::confirm_export(
                state,
                &crate::rules::workspace::WorkspaceContext::local(Provider::MailboxOrg),
                store.keys(),
                &preview.receipt
            )
            .is_err()
        );
    };
    let before = state.clone();
    state
        .workspace
        .as_mut()
        .unwrap()
        .input
        .documents
        .override_yaml
        .push_str("\n# formatting only\n");
    assert_eq!(
        workspace::preview(
            &state,
            &crate::rules::workspace::WorkspaceContext::local(Provider::MailboxOrg),
            store.keys()
        )
        .unwrap()
        .proof
        .artifact
        .identity(),
        preview.proof.artifact.identity()
    );
    rejects(&mut state);
    state = before.clone();
    state.workspace.as_mut().unwrap().input.as_of += 1;
    rejects(&mut state);
    state = before.clone();
    state.workspace.as_mut().unwrap().revision += 1;
    rejects(&mut state);
    state = before.clone();
    state.revision += 1;
    rejects(&mut state);
    state = before.clone();
    state.census.account_login = Some("synthetic@example.test".into());
    state
        .census
        .confirm_address("synthetic@example.test", true)
        .unwrap();
    rejects(&mut state);
    state = before.clone();
    state
        .workspace
        .as_mut()
        .unwrap()
        .input
        .pins
        .push(crate::rules::proof::Pin {
            account: account.as_str().into(),
            message_id_hash: "a".repeat(64),
            expected: crate::rules::proof::Destination::Inbox,
        });
    rejects(&mut state);
    let stale = workspace::preview(
        &state,
        &crate::rules::workspace::WorkspaceContext::local(Provider::MailboxOrg),
        store.keys(),
    )
    .unwrap();
    assert_eq!(stale.proof.pins[0].status, "stale");
    assert!(stale.download_available);
    state = before.clone();
    assert!(
        workspace::confirm_export(
            &mut state,
            &crate::rules::workspace::WorkspaceContext::local(Provider::Gmail),
            store.keys(),
            &preview.receipt
        )
        .is_err()
    );
    assert!(
        workspace::confirm_export(
            &mut state,
            &crate::rules::workspace::WorkspaceContext::local(Provider::MailboxOrg),
            store.keys(),
            &"0".repeat(64)
        )
        .is_err()
    );
    let export = workspace::confirm_export(
        &mut state,
        &crate::rules::workspace::WorkspaceContext::local(Provider::MailboxOrg),
        store.keys(),
        &preview.receipt,
    )
    .unwrap();
    assert_eq!(
        export.proof.artifact.executable().as_bytes(),
        preview.proof.artifact.executable().as_bytes()
    );
    store.save_state(&mut state).unwrap();
    rejects(&mut state);
    let saved = store.load_state().unwrap();
    assert_eq!(
        saved.exports[0].artifact.executable(),
        preview.proof.artifact.executable()
    );
    assert_eq!(
        saved.exports[0].artifact.identity(),
        preview.proof.artifact.identity()
    );
    for _ in 0..12 {
        let fresh = workspace::preview(
            &state,
            &crate::rules::workspace::WorkspaceContext::local(Provider::MailboxOrg),
            store.keys(),
        )
        .unwrap();
        workspace::confirm_export(
            &mut state,
            &crate::rules::workspace::WorkspaceContext::local(Provider::MailboxOrg),
            store.keys(),
            &fresh.receipt,
        )
        .unwrap();
        store.save_state(&mut state).unwrap();
    }
    assert_eq!(state.exports.len(), workspace::HISTORY_LIMIT);
    state.workspace.as_mut().unwrap().input.baseline = crate::rules::proof::Baseline::Previous;
    assert_eq!(
        workspace::preview(
            &state,
            &crate::rules::workspace::WorkspaceContext::local(Provider::MailboxOrg),
            store.keys()
        )
        .unwrap()
        .previous
        .unwrap()
        .identity,
        preview.proof.artifact.identity()
    );
    state.exports.last_mut().unwrap().semantics = "obsolete-test".into();
    assert!(
        workspace::preview(
            &state,
            &crate::rules::workspace::WorkspaceContext::local(Provider::MailboxOrg),
            store.keys()
        )
        .is_err()
    );
}
#[test]
fn synthetic_lock_worker() {
    let Some(path) = std::env::var_os("MAILROOM_DURABLE_LOCK_TEST") else {
        return;
    };
    let account = AccountId::new("lock-fixture").unwrap();
    assert!(
        EncryptedStore::new(
            PathBuf::from(path),
            CensusKeys::derive(&LocalSecret::from_bytes(vec![21; 32]).unwrap(), &account)
        )
        .is_err()
    );
}
#[test]
fn actual_competing_process_cannot_open_locked_account_and_release_recovers() {
    let dir = tempfile::tempdir().unwrap();
    let account = AccountId::new("lock-fixture").unwrap();
    let secret = LocalSecret::from_bytes(vec![21; 32]).unwrap();
    let store =
        EncryptedStore::new(dir.path().into(), CensusKeys::derive(&secret, &account)).unwrap();
    store.save(&Census::new(account.clone())).unwrap();
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "census::store::durable_tests::synthetic_lock_worker",
        ])
        .env("MAILROOM_DURABLE_LOCK_TEST", dir.path())
        .output()
        .unwrap();
    assert!(child.status.success(), "Synthetic lock subprocess failed");
    drop(store);
    let reopened =
        EncryptedStore::new(dir.path().into(), CensusKeys::derive(&secret, &account)).unwrap();
    assert_eq!(reopened.load().unwrap().account, account);
}

#[test]
fn reopened_store_rejects_old_census_without_a_current_load_even_on_retry() {
    let dir = tempfile::tempdir().unwrap();
    let account = AccountId::new("stale-census-fixture").unwrap();
    let secret = LocalSecret::from_bytes(vec![22; 32]).unwrap();
    let store =
        EncryptedStore::new(dir.path().into(), CensusKeys::derive(&secret, &account)).unwrap();
    let old = Census::new(account.clone());
    store.save(&old).unwrap();
    let mut current = store.load().unwrap();
    current.account_login = Some("synthetic-current@example.test".into());
    store.save(&current).unwrap();
    drop(store);
    let store =
        EncryptedStore::new(dir.path().into(), CensusKeys::derive(&secret, &account)).unwrap();
    assert!(store.save(&old).is_err());
    assert!(store.save(&old).is_err());
    assert_eq!(store.load().unwrap(), current);
}

#[test]
fn migrates_v2_without_inventing_runs_and_preserves_prior_fields() {
    let dir = tempfile::tempdir().unwrap();
    let id = AccountId::new("synthetic-v2-migration").unwrap();
    let store = EncryptedStore::new(
        dir.path().into(),
        CensusKeys::derive(&LocalSecret::random(), &id),
    )
    .unwrap();
    let census = Census::new(id);
    let mut state = AccountState::new(census);
    state.revision = 9;
    state.workspace = Some(Workspace {
        revision: 3,
        input: input(),
    });
    let mut old = serde_json::to_value(&state).unwrap();
    old.as_object_mut().unwrap().remove("backlog");
    old.as_object_mut().unwrap().remove("synthetic_effects");
    old.as_object_mut().unwrap().remove("synthetic_uid_next");
    old["census"]
        .as_object_mut()
        .unwrap()
        .remove("folder_roles");
    store
        .stage_snapshot(2, &serde_json::to_string(&old).unwrap())
        .unwrap()
        .persist(store.path())
        .unwrap();
    let mut migrated = store.load_state().unwrap();
    assert!(migrated.backlog.is_empty());
    assert!(migrated.synthetic_effects.is_empty());
    assert_eq!(migrated.revision, 9);
    assert_eq!(migrated.workspace.as_ref().unwrap().revision, 3);
    store.save_state(&mut migrated).unwrap();
    let reopened = store.load_state().unwrap();
    assert_eq!(reopened.revision, 10);
    assert!(reopened.backlog.is_empty());
    assert_eq!(
        reopened.workspace.unwrap().input.documents,
        input().documents
    );
}

#[test]
fn older_account_states_preserve_fields_without_inventing_invoice_evidence() {
    let dir = tempfile::tempdir().unwrap();
    let id = AccountId::new("invoice-migration").unwrap();
    let secret = LocalSecret::random();
    let store = EncryptedStore::new(dir.path().into(), CensusKeys::derive(&secret, &id)).unwrap();
    store.save(&Census::new(id)).unwrap();
    let mut state = store.load_state().unwrap();
    state.workspace = Some(Workspace {
        revision: 4,
        input: input(),
    });
    state.synthetic_uid_next.insert("fixture".into(), 73);
    for version in [2, 3] {
        let mut encoded = serde_json::to_value(&state).unwrap();
        encoded.as_object_mut().unwrap().remove("invoices");
        store
            .stage_snapshot(version, &serde_json::to_string(&encoded).unwrap())
            .unwrap()
            .persist(store.path())
            .unwrap();
        let migrated = store.load_state().unwrap();
        assert!(migrated.invoices.sources.is_empty());
        assert!(migrated.invoices.sends.is_empty());
        assert!(migrated.invoices.synthetic_received.is_empty());
        assert_eq!(migrated.workspace.unwrap().revision, 4);
        assert_eq!(migrated.synthetic_uid_next["fixture"], 73);
    }
}

#[test]
fn obsolete_copy_semantics_do_not_become_a_usable_export_baseline() {
    let dir = tempfile::tempdir().unwrap();
    let id = AccountId::new("invoice-old-baseline").unwrap();
    let store = EncryptedStore::new(
        dir.path().into(),
        CensusKeys::derive(&LocalSecret::random(), &id),
    )
    .unwrap();
    store.save(&Census::new(id)).unwrap();
    let mut state = store.load_state().unwrap();
    state.workspace = Some(Workspace {
        revision: 1,
        input: input(),
    });
    let preview = workspace::preview(
        &state,
        &crate::rules::workspace::WorkspaceContext::local(Provider::MailboxOrg),
        store.keys(),
    )
    .unwrap();
    workspace::confirm_export(
        &mut state,
        &crate::rules::workspace::WorkspaceContext::local(Provider::MailboxOrg),
        store.keys(),
        &preview.receipt,
    )
    .unwrap();
    state.exports[0].semantics = "mailroom-sieve-subset-v2".into();
    state.exports[0].proof_semantics = "parsed-emitted-sieve-subset-v2".into();
    assert!(
        !workspace::view(
            &state,
            &crate::rules::workspace::WorkspaceContext::local(Provider::MailboxOrg)
        )
        .exports[0]
            .usable
    );
    state.workspace.as_mut().unwrap().input.baseline = crate::rules::proof::Baseline::Previous;
    assert!(
        workspace::preview(
            &state,
            &crate::rules::workspace::WorkspaceContext::local(Provider::MailboxOrg),
            store.keys()
        )
        .is_err()
    );
    state.workspace.as_mut().unwrap().input.baseline = crate::rules::proof::Baseline::Current;
    assert!(
        workspace::preview(
            &state,
            &crate::rules::workspace::WorkspaceContext::local(Provider::MailboxOrg),
            store.keys()
        )
        .is_ok()
    );
}

#[test]
fn v4_migration_defaults_unsubscribe_and_flag_coverage_without_inventing_authority() {
    let dir = tempfile::tempdir().unwrap();
    let id = AccountId::new("unsubscribe-migration").unwrap();
    let store = EncryptedStore::new(
        dir.path().into(),
        CensusKeys::derive(&LocalSecret::random(), &id),
    )
    .unwrap();
    let mut census = Census::new(id);
    census
        .reconcile_folder("INBOX", 7, [1].into_iter().collect())
        .unwrap();
    census
        .folders
        .get_mut("INBOX")
        .unwrap()
        .insert(crate::census::demo::fixture(1).unwrap())
        .unwrap();
    let mut state = AccountState::new(census);
    state.workspace = Some(Workspace {
        revision: 4,
        input: input(),
    });
    let mut old = serde_json::to_value(&state).unwrap();
    old.as_object_mut().unwrap().remove("unsubscribe");
    old["census"]["folders"]["INBOX"]["messages"]["1"]
        .as_object_mut()
        .unwrap()
        .remove("flags_observed");
    store
        .stage_snapshot(4, &serde_json::to_string(&old).unwrap())
        .unwrap()
        .persist(store.path())
        .unwrap();
    let mut migrated = store.load_state().unwrap();
    assert!(migrated.unsubscribe.history.is_empty());
    assert!(migrated.unsubscribe.mutes.is_empty());
    assert!(!migrated.census.folders["INBOX"].messages[&1].flags_observed);
    migrated
        .unsubscribe
        .history
        .push(crate::unsubscribe::Entry {
            id: "opaque-fixture".into(),
            subscription: "exact-fixture".into(),
            sender_key: "news@example.test".into(),
            method: crate::unsubscribe::Method::Keep,
            time: 1792886400,
            status: crate::unsubscribe::Status::Kept,
            host: None,
            payload_digest: "opaque-digest".into(),
            source_ids: vec!["opaque-source".into()],
            http_status: None,
            success: "unknown".into(),
            smtp: None,
            resolved: None,
        });
    store.save_state(&mut migrated).unwrap();
    let census = store.load().unwrap();
    store.save(&census).unwrap();
    let preserved = store.load_state().unwrap();
    assert_eq!(preserved.unsubscribe.history.len(), 1);
    assert_eq!(preserved.workspace.unwrap().revision, 4);

    let mut requested = store.load_state().unwrap();
    let entry = &mut requested.unsubscribe.history[0];
    entry.method = crate::unsubscribe::Method::OneClick;
    entry.status = crate::unsubscribe::Status::HttpObserved;
    entry.http_status = Some(103);
    store.save_state(&mut requested).unwrap();
    assert!(
        store.load_state().unwrap().unsubscribe.records()[0]
            .entry
            .status
            == crate::unsubscribe::Status::Uncertain,
        "A saved interim reply is no answer"
    );
    requested.unsubscribe.history[0].resolved = Some(crate::send::Resolution::Sent);
    store.save_state(&mut requested).unwrap();
    assert!(
        store.load_state().unwrap().unsubscribe.records()[0]
            .entry
            .status
            == crate::unsubscribe::Status::HttpObserved,
        "The user already settled the request"
    );
}

#[test]
fn v6_migration_preserves_ledger_and_histories_without_winddown_approval() {
    let dir = tempfile::tempdir().unwrap();
    let account = AccountId::new("winddown-migration").unwrap();
    let store = EncryptedStore::new(
        dir.path().into(),
        CensusKeys::derive(&LocalSecret::random(), &account),
    )
    .unwrap();
    store.save(&Census::new(account)).unwrap();
    let mut old = serde_json::to_value(store.load_state().unwrap()).unwrap();
    old.as_object_mut().unwrap().remove("winddown");
    old["census"]
        .as_object_mut()
        .unwrap()
        .remove("winddown_evidence");
    old["ledger"]["source_version"] = "v6-authoritative-projection".into();
    store
        .stage_snapshot(6, &serde_json::to_string(&old).unwrap())
        .unwrap()
        .persist(store.path())
        .unwrap();
    let mut migrated = store.load_state().unwrap();
    assert!(!migrated.winddown.settings.winding_down);
    assert!(migrated.winddown.settings.comparisons.is_empty());
    assert!(migrated.winddown.dismissed.is_empty());
    assert!(migrated.winddown.history.is_empty());
    assert_eq!(
        migrated.ledger.source_version,
        "v6-authoritative-projection"
    );
    assert_eq!(migrated.census.winddown_evidence, Default::default());
    migrated.winddown.settings.winding_down = true;
    store.save_state(&mut migrated).unwrap();
    assert!(store.load_state().unwrap().winddown.settings.winding_down);
    assert_eq!(
        store.load_state().unwrap().ledger.source_version,
        "v6-authoritative-projection"
    );
}

#[test]
fn schema_21_files_stay_readable_and_refuse_send_adapter_records() {
    let dir = tempfile::tempdir().unwrap();
    let id = AccountId::new("send-adapters-migration").unwrap();
    let store = EncryptedStore::new(
        dir.path().into(),
        CensusKeys::derive(&LocalSecret::random(), &id),
    )
    .unwrap();
    store.save(&Census::new(id)).unwrap();
    let mut state = store.load_state().unwrap();
    state.synthetic_uid_next.insert("fixture".into(), 9);
    let plain = serde_json::to_string(&state).unwrap();
    store
        .stage_snapshot(21, &plain)
        .unwrap()
        .persist(store.path())
        .unwrap();
    let migrated = store.load_state().unwrap();
    assert_eq!(migrated.synthetic_uid_next["fixture"], 9);
    assert!(migrated.invoices.sends.is_empty() && migrated.unsubscribe.history.is_empty());
    let mut entry: serde_json::Value = serde_json::json!({
        "id": "e", "subscription": "s", "sender_key": "news@example.test", "method": "local_mail",
        "time": 1792886400, "status": "submitted", "host": "example.test", "payload_digest": "d",
        "source_ids": [], "http_status": null, "success": "unknown",
        "smtp": {"kind": "accepted", "code": 250, "enhanced": "2.0.0"}
    });
    let mut with_entry = serde_json::to_value(&state).unwrap();
    with_entry["unsubscribe"]["history"] = serde_json::json!([entry.clone()]);
    store
        .stage_snapshot(21, &with_entry.to_string())
        .unwrap()
        .persist(store.path())
        .unwrap();
    assert!(matches!(
        store.load_state(),
        Err(CensusError::UnsupportedVersion)
    ));
    store
        .stage_snapshot(22, &with_entry.to_string())
        .unwrap()
        .persist(store.path())
        .unwrap();
    let current = store.load_state().unwrap();
    assert_eq!(
        current.unsubscribe.history[0].status,
        crate::unsubscribe::Status::Submitted
    );
    entry["status"] = "kept".into();
    entry.as_object_mut().unwrap().remove("smtp");
    with_entry["unsubscribe"]["history"] = serde_json::json!([entry]);
    store
        .stage_snapshot(21, &with_entry.to_string())
        .unwrap()
        .persist(store.path())
        .unwrap();
    assert!(
        store.load_state().is_ok(),
        "older records keep their meaning"
    );
}

#[test]
fn schema_22_files_stay_readable_and_refuse_owner_resolutions() {
    let dir = tempfile::tempdir().unwrap();
    let id = AccountId::new("resolution-migration").unwrap();
    let store = EncryptedStore::new(
        dir.path().into(),
        CensusKeys::derive(&LocalSecret::random(), &id),
    )
    .unwrap();
    store.save(&Census::new(id)).unwrap();
    let state = store.load_state().unwrap();
    let entry = |resolved: Option<&str>| {
        let mut entry = serde_json::json!({
            "id": "e", "subscription": "s", "sender_key": "news@example.test", "method": "local_mail",
            "time": 1792886400, "status": "not_sent", "host": "example.test", "payload_digest": "d",
            "source_ids": [], "http_status": null, "success": "unknown",
        });
        if let Some(resolved) = resolved {
            entry["resolved"] = resolved.into();
        }
        let mut with_entry = serde_json::to_value(&state).unwrap();
        with_entry["unsubscribe"]["history"] = serde_json::json!([entry]);
        with_entry.to_string()
    };
    for (version, resolved, readable) in [
        (22, None, true),
        (22, Some("not_sent"), false),
        (23, Some("not_sent"), true),
    ] {
        store
            .stage_snapshot(version, &entry(resolved))
            .unwrap()
            .persist(store.path())
            .unwrap();
        let loaded = store.load_state();
        assert_eq!(loaded.is_ok(), readable, "{version} {resolved:?}");
        if let Ok(mut loaded) = loaded {
            assert_eq!(
                loaded.unsubscribe.history[0].resolved,
                resolved.map(|_| crate::send::Resolution::NotSent)
            );
            store.save_state(&mut loaded).unwrap();
            assert_eq!(store.schema_version().unwrap(), crate::census::SCHEMA);
        } else {
            assert!(matches!(loaded, Err(CensusError::UnsupportedVersion)));
        }
    }
}

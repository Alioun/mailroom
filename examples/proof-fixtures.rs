use mailroom::{
    engine::{self, PreviewInput},
    rules::config,
};
use serde_json::json;
use std::{fs, path::PathBuf};
fn main() {
    let directory = PathBuf::from(std::env::args().nth(1).expect("synthetic output directory"));
    fs::create_dir_all(&directory).unwrap();
    let source: serde_json::Value = serde_json::from_str(include_str!("sample.json")).unwrap();
    let input: PreviewInput = serde_json::from_value(source.clone()).unwrap();
    let proof = engine::preview(&input).unwrap();
    fs::write(
        directory.join("proof.json"),
        serde_json::to_vec_pretty(&proof).unwrap(),
    )
    .unwrap();
    let schema = json!({"preset": schemars::schema_for!(config::Preset), "overrides": schemars::schema_for!(config::Overrides)});
    fs::write(
        directory.join("schema.json"),
        serde_json::to_vec_pretty(&schema).unwrap(),
    )
    .unwrap();
    for variant in [
        "envelope-keyword",
        "ledger-projection",
        "standard",
        "german-read",
        "unknown-trust",
        "gmail-backlog",
        "limited",
        "overlap",
        "aliases",
        "distinct",
        "mute-exact",
        "mute-no-flags",
        "mute-unknown",
        "mute-from",
        "mute-relayed",
        "mute-relayed-from",
    ] {
        let case_dir = directory.join(variant);
        fs::create_dir_all(&case_dir).unwrap();
        let mut source = source.clone();
        match variant {
            "envelope-keyword" => {
                source["context"]["recipient_evidence"] = json!({"synthetic_envelope":{"source":{"account":source["context"]["account"],"provider":"mailbox_org","identity":"independent-envelope-fixture","profile":"synthetic-envelope/v1","epoch":"one","authority":"explicit-preview-only"}}});
                source["context"]["capabilities"].as_array_mut().unwrap().push(json!("envelope"));
                let account=source["context"]["account"].as_str().unwrap();
                source["documents"]["override_yaml"]=format!("{}\ndelivery_tags:\n  - id: user.route\n    accounts: [{account}]\n    envelope_to: invoices@work.example.test\n    add_keyword: $route\n  - id: user.held-route\n    accounts: [{account}]\n    envelope_to: unknown@work.example.test\n    add_keyword: $held-route\n",source["documents"]["override_yaml"].as_str().unwrap()).into();
                source["messages"]=json!([
                    {"id":"envelope-match","headers":"From: shop@example.test\nDelivered-To: forged@unknown.example.test\nSubject: Invoice\nMessage-ID: <independent-match@example.test>\nDate: Sat, 24 Oct 2026 00:00:00 +0000", "current_folder":"INBOX", "delivery":{"status":"known","recipient":"invoices@work.example.test"}},
                    {"id":"envelope-no-match","headers":"From: shop@example.test\nDelivered-To: invoices@work.example.test\nSubject: Invoice\nMessage-ID: <independent-other@example.test>\nDate: Sat, 24 Oct 2026 00:00:00 +0000", "current_folder":"INBOX", "delivery":{"status":"known","recipient":"team@work.example.test"}},
                    {"id":"envelope-held-match","headers":"From: shop@example.test\nDelivered-To: invoices@work.example.test\nSubject: Invoice\nMessage-ID: <independent-held@example.test>\nDate: Sat, 24 Oct 2026 00:00:00 +0000", "current_folder":"INBOX", "delivery":{"status":"known","recipient":"unknown@work.example.test"}}
                ]);
            }

            "ledger-projection" => {
                let input: PreviewInput = serde_json::from_value(source.clone()).unwrap();
                let root = tempfile::tempdir().unwrap();
                let adapter = mailroom::ledger::InstalledLedger::install(root.path().join("private")).unwrap();
                let guard = adapter.lock().unwrap();
                let initial = guard.read().unwrap();
                let mut document = initial.document;
                document.enabled = true;
                for (address, status, invoice) in [("active@home.example.test", "active", false), ("retired@home.example.test", "retired", false), ("retired-invoice@work.example.test", "retired", true)] {
                    document.entries.push(serde_json::from_value(json!({"address":address,"service":"Synthetic service", "folder":"Ledger filing","first_seen":"synthetic historical value","note":"synthetic only","status":status,"category":"orders","invoice":invoice})).unwrap());
                }
                let snapshot = guard.replace(&initial.content_version, &document).unwrap();
                let account = mailroom::census::AccountId::new(&input.context.account).unwrap();
                let store = mailroom::census::EncryptedStore::new(root.path().join("account"), mailroom::census::CensusKeys::derive(&mailroom::census::LocalSecret::random(), &account)).unwrap();
                store.save(&mailroom::engine::synthetic_census(&input).unwrap()).unwrap();
                let mut state = store.load_state().unwrap();
                state.workspace = Some(mailroom::rules::workspace::Workspace {revision:1,input:mailroom::rules::workspace::WorkspaceInput{documents:input.documents,pins:vec![],as_of:input.as_of,baseline:mailroom::rules::proof::Baseline::Current}});
                let w = &mut state.workspace.as_mut().unwrap().input.documents;
                let (_, mut overrides) = config::documents(&w.preset_yaml, &w.override_yaml).unwrap();
                overrides.additions.insert(0, serde_json::from_value(json!({"id":"user.mute.ledger","category":"newsletters","stage":"from","folder":"Quiet","mark_read":true,"when":[{"kind":"list_id_exact","value":"<ledger-muted.example.test>"}]})).unwrap());
                w.override_yaml = serde_yaml_ng::to_string(&overrides).unwrap();
                mailroom::ledger::reconcile(&mut state,&snapshot,&mailroom::rules::workspace::WorkspaceContext::local(mailroom::acquisition::Provider::MailboxOrg)).unwrap();
                source["documents"]["override_yaml"] = state.workspace.unwrap().input.documents.override_yaml.into();
                for (id, recipient, subject, list) in [
                    ("ledger-active","active@home.example.test","Order",""),
                    ("ledger-retired","retired@home.example.test","Order",""),
                    ("ledger-invoice","retired-invoice@work.example.test","Invoice",""),
                    ("ledger-guard","active@home.example.test","Your login code",""),
                    ("ledger-override","active@home.example.test","Release","List-Id: <studio.example.net>\n"),
                    ("ledger-mute","active@home.example.test","Order","List-Id: <ledger-muted.example.test>\n"),
                    ("ledger-mixed","active@home.example.test, team@work.example.test","Order",""),
                    ("ledger-unknown","active@unknown.example.test","Order",""),
                    ("ordinary-classified","other@work.example.test","Invoice",""),
                ] {
                    let sender = if id == "ledger-invoice" { "invoicing@separate.example.net" } else { "billing@shop.example.org" };
                    source["messages"].as_array_mut().unwrap().push(json!({"id":id,"headers":format!("From: {sender}\nDelivered-To: {recipient}\nTo: {recipient}\nSubject: {subject}\n{list}Message-ID: <{id}@example.test>\nDate: Sat, 24 Oct 2026 00:00:00 +0000"),"current_folder":"INBOX"}));
                }
            },
            "german-read" => source["documents"]["override_yaml"] = format!("{}\nlayout:\n  language: de\n  personal_root: Beispiel\n  business_root: Büro\n  new_addresses: Neue Adressen\n  retired_addresses: Alte Adressen\n", source["documents"]["override_yaml"].as_str().unwrap().replace("    folder: Studio", "    folder: Stille\n    mark_read: true")).into(),
            "unknown-trust" => source["context"]["recipient_evidence"] = "unknown".into(),
            "gmail-backlog" => source["context"]["engine"] = "gmail_backlog".into(),
            "overlap" | "aliases" | "distinct" => {
                source["messages"][2]["headers"] = source["messages"][2]["headers"].as_str().unwrap().replace("Delivered-To: team@work.example.test", "Delivered-To: invoices@work.example.test").into();
                if variant == "aliases" || variant == "distinct" {
                    let yaml = source["documents"]["override_yaml"].as_str().unwrap().replace("  accounting: {address: archive@example.net}", "  accounting: {address: archive@example.net}\n  alias: {address: ARCHIVE@example.net}").replace("id: forward.invoice_address\n    target: accounting", "id: forward.invoice_address\n    target: alias");
                    source["documents"]["override_yaml"] = if variant == "distinct" { yaml.replace("ARCHIVE@example.net", "distinct@example.test") } else { yaml }.into();
                }
            },
            "mute-exact" | "mute-no-flags" | "mute-unknown" | "mute-from" => {
                let mut overrides: serde_json::Value = serde_yaml_ng::from_str(source["documents"]["override_yaml"].as_str().unwrap()).unwrap();
                let condition = if variant == "mute-from" { json!({"kind":"from_address", "value":"billing@shop.example.org"}) } else { json!({"kind":"list_id_exact", "value":"<letters.example.net>"}) };
                let conditions = if variant == "mute-from" { vec![condition, json!({"kind":"list_id_absent"})] } else { vec![condition] };
                overrides["additions"].as_array_mut().unwrap().insert(0, json!({"id":"user.mute.fixture", "category":"newsletters", "stage":"from", "folder":"Muted", "mark_read":true, "when":conditions}));
                source["documents"]["override_yaml"] = serde_yaml_ng::to_string(&overrides).unwrap().into();
                let additions = [
                    ("exact-list", "billing@shop.example.org", "team@work.example.test", "<letters.example.net>", "Invoice with list"),
                    ("other-list", "billing@shop.example.org", "team@work.example.test", "<other.example.net>", "Invoice other list"),
                    ("substring-list", "billing@shop.example.org", "team@work.example.test", "prefix<letters.example.net>suffix", "Invoice substring"),
                    ("unknown-role-list", "billing@shop.example.org", "unknown@work.example.test", "<letters.example.net>", "Invoice unknown"),
                    ("mixed-list", "billing@shop.example.org", "team@work.example.test, owner@home.example.test", "<letters.example.net>", "Invoice mixed"),
                    ("personal-list", "news@letters.example.net", "owner@home.example.test", "<letters.example.net>", "Personal mail"),
                    ("case-list", "news@letters.example.net", "owner@home.example.test", "<LETTERS.EXAMPLE.NET>", "ASCII casemap exact semantics"),
                    ("guard-list", "billing@shop.example.org", "team@work.example.test", "<letters.example.net>", "Invoice login code"),
                ];
                for (id, sender, recipient, list, subject) in additions {
                    source["messages"].as_array_mut().unwrap().push(json!({"id":id, "headers":format!("From: {sender}\nDelivered-To: {recipient}\nTo: {recipient}\nSubject: {subject}\nList-Id: {list}\nMessage-ID: <{id}@example.test>\nDate: Sat, 24 Oct 2026 00:00:00 +0000"), "current_folder":"INBOX"}));
                }
                if variant == "mute-no-flags" { source["context"]["capabilities"].as_array_mut().unwrap().retain(|v| v != "imap4flags"); }
                if variant == "mute-unknown" { source["context"]["recipient_evidence"] = "unknown".into(); }
            },
            "mute-relayed" | "mute-relayed-from" => {
                let mut overrides: serde_json::Value = serde_yaml_ng::from_str(source["documents"]["override_yaml"].as_str().unwrap()).unwrap();
                let list = if variant == "mute-relayed" { json!({"kind":"original_list_id_exact", "value":"<letters.example.net>"}) } else { json!({"kind":"original_list_id_absent"}) };
                let conditions = json!([{"kind":"from_address", "value":"news@letters.example.net"}, {"kind":"list_id_absent"}, {"kind":"relayed_to_address", "value":"news@alias.example"}, list]);
                overrides["additions"].as_array_mut().unwrap().insert(0, json!({"id":"user.mute.fixture", "category":"newsletters", "stage":"from", "folder":"Muted", "mark_read":true, "when":conditions}));
                source["documents"]["override_yaml"] = serde_yaml_ng::to_string(&overrides).unwrap().into();
                for (id, alias, list) in [
                    ("own-alias", "news@alias.example", Some("<letters.example.net>")),
                    ("bracketed-alias", "<News@alias.example>", Some("<letters.example.net>")),
                    ("other-alias", "shop@alias.example", Some("<letters.example.net>")),
                    ("longer-alias", "old.news@alias.example", Some("<letters.example.net>")),
                    ("other-relayed-list", "news@alias.example", Some("<other.example.net>")),
                    ("no-relayed-list", "news@alias.example", None),
                    ("other-alias-no-list", "shop@alias.example", None),
                ] {
                    let list = list.map(|l| format!("X-SimpleLogin-Original-List-ID: {l}\n")).unwrap_or_default();
                    source["messages"].as_array_mut().unwrap().push(json!({"id":id, "headers":format!("From: news@letters.example.net\nDelivered-To: owner@home.example.test\nTo: owner@home.example.test\nSubject: Letters\nX-SimpleLogin-Envelope-To: {alias}\n{list}Message-ID: <{id}@example.test>\nDate: Sat, 24 Oct 2026 00:00:00 +0000"), "current_folder":"INBOX"}));
                }
            },
            "limited" => source["context"]["capabilities"] = json!([]), _ => (),
        }
        let input: PreviewInput = serde_json::from_value(source.clone()).unwrap();
        let artifact = engine::artifact(&input.documents, &input.context).unwrap();
        fs::write(case_dir.join("rules.sieve"), artifact.executable()).unwrap();
        if variant == "envelope-keyword" {
            fs::write(
                case_dir.join("envelope.json"),
                serde_json::to_vec_pretty(
                    &source["messages"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|m| m["delivery"]["recipient"].clone())
                        .collect::<Vec<_>>(),
                )
                .unwrap(),
            )
            .unwrap();
        }
        let fixtures = source["messages"].as_array().unwrap().clone();
        let mut expected = Vec::new();
        for (i, fixture) in fixtures.iter().enumerate() {
            source["messages"] = json!([fixture]);
            source["pins"] = json!([]);
            source["baseline"] = "current".into();
            let input: PreviewInput = serde_json::from_value(source.clone()).unwrap();
            let proof = engine::preview(&input).unwrap();
            if variant == "ledger-projection" {
                let decision = &proof.decisions[0];
                let expected_folder = match fixture["id"].as_str().unwrap() {
                    "ledger-active" => Some("Personal/Ledger filing"),
                    "ledger-retired" => Some("Personal/Retired addresses"),
                    "ledger-invoice" => Some("Business/Retired addresses"),
                    "ledger-guard" | "ledger-mixed" | "ledger-unknown" => Some("INBOX"),
                    "ledger-override" => Some("Personal/Releases"),
                    "ledger-mute" => Some("Personal/Quiet"),
                    "ordinary-classified" => Some("Business/Money"),
                    _ => None,
                };
                if let Some(folder) = expected_folder {
                    let actual = serde_json::to_value(&decision.destination).unwrap();
                    assert_eq!(
                        actual
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("INBOX"),
                        folder,
                        "explicit ledger behavior"
                    );
                }
                if fixture["id"] == "ledger-mute" {
                    assert!(decision.mark_read);
                }
                if fixture["id"] == "ledger-invoice" {
                    assert_eq!(decision.copies.len(), 1);
                }
                if fixture["id"] == "ledger-mixed" || fixture["id"] == "ledger-unknown" {
                    assert!(decision.copies.is_empty());
                    assert!(decision.review);
                }
            }
            expected.push(serde_json::to_value(&proof.decisions[0]).unwrap());
            fs::write(
                case_dir.join(format!("{i}.eml")),
                format!(
                    "{}\r\n\r\nSynthetic body for isolated engine verification only.\r\n",
                    input.messages[0].headers.replace('\n', "\r\n")
                ),
            )
            .unwrap();
        }
        fs::write(
            case_dir.join("expected.json"),
            serde_json::to_vec_pretty(&expected).unwrap(),
        )
        .unwrap();
    }
    list_filing(&directory.join("list-filing"));
    println!(
        "Synthetic artifacts generated, including private-file ledger projection. Artifact {}.",
        proof.artifact.identity()
    );
}

/// The rule that files one mailing list, which no preset produces.
fn list_filing(case_dir: &std::path::Path) {
    let rule = mailroom::rules::composition::ListRule {
        id: "user.file.offers".into(),
        list_id: "<offers.shop.example>".into(),
        recipient: "owner@home.example.test".into(),
        folder: "Newsletters".into(),
        exception: false,
    };
    fs::create_dir_all(case_dir).unwrap();
    fs::write(case_dir.join("rules.sieve"), rule.script()).unwrap();
    let (own, other) = ("owner@home.example.test", "other@home.example.test");
    let filed = json!({"kind": "folder", "name": rule.folder});
    let inbox = json!({"kind": "inbox"});
    let cases: [(&[&str], &[&str], _); 8] = [
        (&[own], &["offers"], &filed),
        (&[other], &["offers"], &inbox),
        // Forwarded mail carries the record of each address on its way.
        (&[other, own], &["offers"], &inbox),
        (&[own, other], &["offers"], &inbox),
        (&[], &["offers"], &inbox),
        (&[own], &["updates"], &inbox),
        // Mail that names two lists belongs to neither for certain.
        (&[own], &["updates", "offers"], &inbox),
        (&[own], &["offers", "updates"], &inbox),
    ];
    let mut expected = Vec::new();
    for (i, (delivered, lists, destination)) in cases.into_iter().enumerate() {
        let records: String = (delivered.iter())
            .map(|address| format!("Delivered-To: {address}\r\n"))
            .collect();
        let lists: String = (lists.iter())
            .map(|list| format!("List-Id: Shop <{list}.shop.example>\r\n"))
            .collect();
        fs::write(
            case_dir.join(format!("{i}.eml")),
            format!("{records}From: news@shop.example\r\nTo: {own}\r\nSubject: Offers\r\n{lists}Message-ID: <list-{i}@example.test>\r\nDate: Sat, 24 Oct 2026 00:00:00 +0000\r\n\r\nSynthetic body for isolated engine verification only.\r\n"),
        )
        .unwrap();
        expected.push(json!({"destination": destination, "copies": [], "mark_read": false}));
    }
    fs::write(
        case_dir.join("expected.json"),
        serde_json::to_vec_pretty(&expected).unwrap(),
    )
    .unwrap();
}

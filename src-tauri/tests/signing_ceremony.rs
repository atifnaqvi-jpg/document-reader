//! P3.5.2 / P3.9.2: a signing ceremony is a persisted local state, not a dialog's memory.
//!
//! The row's acceptance is two facts: closing and reopening mid-ceremony resumes, and a rejected
//! ceremony is a state rather than a lost file. Both are properties of the stored row and the
//! file on disk, so these tests close the database (and reopen it from the same file) and compare
//! the document's bytes before and after a rejection.

use document_reader_lib::db::audit::{self, AuditStep};
use document_reader_lib::db::ceremony::{self, CeremonyDraft, CeremonyState};
use rusqlite::{params, Connection};
use std::path::PathBuf;

fn setup() -> Connection {
    let connection = Connection::open_in_memory().expect("in-memory database");
    document_reader_lib::db::schema::apply(&connection).expect("schema");
    connection
        .execute(
            "INSERT INTO Document (id, path, format, added_at) VALUES ('doc-1', '/tmp/doc.pdf', 'pdf', 1)",
            params![],
        )
        .expect("seed a document");
    connection
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("src-tauri must have a parent directory")
        .to_path_buf()
}

fn read(relative: &str) -> String {
    let path = repo_root().join(relative);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

fn draft() -> CeremonyDraft {
    CeremonyDraft {
        pfx_path: Some("/tmp/signer.pfx".to_string()),
        store_certificate_der_hex: None,
        certification_level: Some(2),
        reason: Some("approve the report".to_string()),
        location: Some("Leeds".to_string()),
    }
}

#[test]
fn a_document_without_a_ceremony_reads_as_unsigned() {
    let connection = setup();
    let row = ceremony::get(&connection, "doc-1").expect("read ceremony");
    assert_eq!(row.state, CeremonyState::Unsigned);
    assert_eq!(row.state.code(), "unsigned");
    assert_eq!(row.document_id, "doc-1");
    assert!(row.pfx_path.is_none());
    assert!(row.signed_path.is_none());
}

#[test]
fn closing_and_reopening_mid_ceremony_resumes_the_same_state_and_draft() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("library.db");
    {
        let connection = Connection::open(&path).expect("open database");
        document_reader_lib::db::schema::apply(&connection).expect("schema");
        connection
            .execute(
                "INSERT INTO Document (id, path, format, added_at) VALUES ('doc-1', '/tmp/doc.pdf', 'pdf', 1)",
                params![],
            )
            .expect("seed a document");
        let started = ceremony::begin(&connection, "doc-1", draft(), 100).expect("begin");
        assert_eq!(started.state, CeremonyState::PartiallySigned);
    }

    let reopened = Connection::open(&path).expect("reopen database");
    let resumed = ceremony::get(&reopened, "doc-1").expect("read ceremony after reopen");
    assert_eq!(
        resumed.state,
        CeremonyState::PartiallySigned,
        "a ceremony in progress must resume after the database is closed and reopened"
    );
    assert_eq!(resumed.pfx_path.as_deref(), Some("/tmp/signer.pfx"));
    assert_eq!(resumed.certification_level, Some(2));
    assert_eq!(resumed.reason.as_deref(), Some("approve the report"));
    assert_eq!(resumed.location.as_deref(), Some("Leeds"));
}

#[test]
fn sealing_records_the_sealed_state_and_the_written_copy() {
    let connection = setup();
    ceremony::begin(&connection, "doc-1", draft(), 100).expect("begin");
    let sealed = ceremony::seal(&connection, "doc-1", "/tmp/doc (signed).pdf", 200).expect("seal");
    assert_eq!(sealed.state, CeremonyState::Sealed);
    assert_eq!(sealed.signed_path.as_deref(), Some("/tmp/doc (signed).pdf"));
    // The seal does not erase the draft: a reopened panel can still say which identity and level
    // produced the sealed copy.
    assert_eq!(sealed.pfx_path.as_deref(), Some("/tmp/signer.pfx"));
    assert_eq!(sealed.certification_level, Some(2));
}

#[test]
fn a_rejected_ceremony_is_a_state_and_does_not_touch_the_file() {
    let dir = tempfile::tempdir().expect("temp dir");
    let document_path = dir.path().join("doc.pdf");
    let original = b"%PDF-1.7\nnot really a pdf but bytes we can hash\n";
    std::fs::write(&document_path, original).expect("write the document");

    let connection = setup();
    ceremony::begin(&connection, "doc-1", draft(), 100).expect("begin");
    let rejected = ceremony::reject(&connection, "doc-1", 200).expect("reject");

    assert_eq!(rejected.state, CeremonyState::Rejected);
    assert_eq!(rejected.state.code(), "rejected");
    // The file is still there and byte-identical: rejecting is a ceremony decision, not a delete.
    let after = std::fs::read(&document_path).expect("the document must still exist");
    assert_eq!(after, original);
}

#[test]
fn a_sealed_ceremony_cannot_be_rejected() {
    let connection = setup();
    ceremony::begin(&connection, "doc-1", draft(), 100).expect("begin");
    ceremony::seal(&connection, "doc-1", "/tmp/doc (signed).pdf", 200).expect("seal");
    let error = ceremony::reject(&connection, "doc-1", 300)
        .expect_err("a sealed ceremony must not be rewritten as rejected");
    assert!(
        error.to_string().contains("sealed"),
        "the refusal must name the sealed state: {error}"
    );
    assert_eq!(
        ceremony::get(&connection, "doc-1").expect("read").state,
        CeremonyState::Sealed
    );
}

#[test]
fn starting_again_after_rejection_reopens_the_ceremony() {
    let connection = setup();
    ceremony::begin(&connection, "doc-1", draft(), 100).expect("begin");
    ceremony::reject(&connection, "doc-1", 200).expect("reject");
    let restarted =
        ceremony::begin(&connection, "doc-1", CeremonyDraft::default(), 300).expect("restart");
    assert_eq!(restarted.state, CeremonyState::PartiallySigned);
    assert!(
        restarted.pfx_path.is_none(),
        "a new draft replaces the old one"
    );
}

#[test]
fn the_badge_wire_shape_defaults_the_ceremony_to_unsigned() {
    let rendered = document_reader_lib::commands::badge_for(None);
    assert_eq!(rendered.ceremony, "unsigned");
    assert_eq!(rendered.badge, "unsigned");
}

#[test]
fn every_state_code_round_trips() {
    for (state, code) in [
        (CeremonyState::Unsigned, "unsigned"),
        (CeremonyState::PartiallySigned, "partially-signed"),
        (CeremonyState::Sealed, "sealed"),
        (CeremonyState::Rejected, "rejected"),
    ] {
        assert_eq!(state.code(), code);
        assert_eq!(CeremonyState::parse(code).unwrap(), state);
    }
    assert!(CeremonyState::parse("signed-ish").is_err());
}

#[test]
fn every_ceremony_step_is_appended_in_order_with_a_timestamp() {
    let connection = setup();
    connection
        .execute(
            "INSERT INTO Document (id, path, format, added_at) VALUES ('doc-2', '/tmp/doc2.pdf', 'pdf', 1)",
            params![],
        )
        .expect("seed a second document");

    ceremony::begin(&connection, "doc-1", draft(), 100).expect("begin");
    ceremony::seal(&connection, "doc-1", "/tmp/doc (signed).pdf", 200).expect("seal");
    assert!(
        ceremony::record_verification(&connection, "doc-1", "valid", 250).expect("verify"),
        "the first verification is a new step"
    );

    ceremony::begin(&connection, "doc-2", CeremonyDraft::default(), 300).expect("begin doc-2");
    ceremony::reject(&connection, "doc-2", 400).expect("reject");

    let entries = audit::list(&connection, "doc-1").expect("list doc-1 audit");
    let observed: Vec<(AuditStep, i64)> =
        entries.iter().map(|entry| (entry.step, entry.at)).collect();
    assert_eq!(
        observed,
        vec![
            (AuditStep::Opened, 100),
            (AuditStep::IdentityChosen, 100),
            (AuditStep::LevelChosen, 100),
            (AuditStep::Signed, 200),
            (AuditStep::Verified, 250),
        ]
    );
    let codes: Vec<&str> = entries.iter().map(|entry| entry.step.code()).collect();
    assert_eq!(
        codes,
        vec![
            "opened",
            "identity-chosen",
            "level-chosen",
            "signed",
            "verified"
        ]
    );
    assert!(
        entries[1]
            .detail
            .as_deref()
            .is_some_and(|detail| detail.contains("/tmp/signer.pfx")),
        "the identity step must say which non-secret identity was chosen: {:?}",
        entries[1].detail
    );
    assert!(entries[3]
        .detail
        .as_deref()
        .is_some_and(|detail| detail.contains("(signed).pdf")));
    assert_eq!(entries[4].detail.as_deref(), Some("valid"));

    let second = audit::list(&connection, "doc-2").expect("list doc-2 audit");
    let second_steps: Vec<(AuditStep, i64)> =
        second.iter().map(|entry| (entry.step, entry.at)).collect();
    assert_eq!(
        second_steps,
        vec![(AuditStep::Opened, 300), (AuditStep::Rejected, 400)]
    );
}

#[test]
fn the_audit_trail_survives_closing_and_reopening_the_database() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("library.db");
    {
        let connection = Connection::open(&path).expect("open database");
        document_reader_lib::db::schema::apply(&connection).expect("schema");
        connection
            .execute(
                "INSERT INTO Document (id, path, format, added_at) VALUES ('doc-1', '/tmp/doc.pdf', 'pdf', 1)",
                params![],
            )
            .expect("seed a document");
        ceremony::begin(&connection, "doc-1", draft(), 100).expect("begin");
        ceremony::seal(&connection, "doc-1", "/tmp/doc (signed).pdf", 200).expect("seal");
        ceremony::record_verification(&connection, "doc-1", "unknown", 250).expect("verify");
    }

    let reopened = Connection::open(&path).expect("reopen database");
    let entries = audit::list(&reopened, "doc-1").expect("read audit after reopen");
    let observed: Vec<(AuditStep, i64)> =
        entries.iter().map(|entry| (entry.step, entry.at)).collect();
    assert_eq!(
        observed,
        vec![
            (AuditStep::Opened, 100),
            (AuditStep::IdentityChosen, 100),
            (AuditStep::LevelChosen, 100),
            (AuditStep::Signed, 200),
            (AuditStep::Verified, 250),
        ],
        "every audit step must still be there, in order, with its own timestamp after a reopen"
    );
}

#[test]
fn the_audit_trail_refuses_update_and_delete_at_the_database() {
    let connection = setup();
    ceremony::begin(&connection, "doc-1", draft(), 100).expect("begin");
    let before = audit::list(&connection, "doc-1").expect("list audit");
    assert!(
        !before.is_empty(),
        "the trail must have entries to try to edit"
    );

    let update = connection
        .execute(
            "UPDATE CeremonyAudit SET step = 'rejected' WHERE id = ?1",
            params![before[0].id],
        )
        .expect_err("an UPDATE must be refused by the append-only trigger");
    assert!(
        update.to_string().contains("append-only"),
        "the refusal must name the append-only rule: {update}"
    );

    let delete = connection
        .execute(
            "DELETE FROM CeremonyAudit WHERE id = ?1",
            params![before[0].id],
        )
        .expect_err("a DELETE must be refused by the append-only trigger");
    assert!(
        delete.to_string().contains("append-only"),
        "the refusal must name the append-only rule: {delete}"
    );

    let after = audit::list(&connection, "doc-1").expect("list audit again");
    assert_eq!(
        after, before,
        "the refused edits must leave every row intact"
    );
}

#[test]
fn repeated_draft_persists_do_not_duplicate_steps_and_changes_are_recorded() {
    let connection = setup();
    ceremony::begin(&connection, "doc-1", draft(), 100).expect("begin");
    ceremony::begin(&connection, "doc-1", draft(), 110).expect("repeat begin");
    let steps = |connection: &Connection| -> Vec<AuditStep> {
        audit::list(connection, "doc-1")
            .expect("list")
            .into_iter()
            .map(|entry| entry.step)
            .collect()
    };
    assert_eq!(
        steps(&connection),
        vec![
            AuditStep::Opened,
            AuditStep::IdentityChosen,
            AuditStep::LevelChosen
        ],
        "re-persisting the same draft is not a second choice of identity or level"
    );

    let changed = CeremonyDraft {
        pfx_path: None,
        store_certificate_der_hex: Some("aabbccddeeff00112233445566778899".to_string()),
        certification_level: Some(3),
        reason: None,
        location: None,
    };
    ceremony::begin(&connection, "doc-1", changed, 120).expect("change draft");
    assert_eq!(
        steps(&connection),
        vec![
            AuditStep::Opened,
            AuditStep::IdentityChosen,
            AuditStep::LevelChosen,
            AuditStep::IdentityChosen,
            AuditStep::LevelChosen
        ],
        "a changed identity and a changed level are new steps"
    );

    assert!(ceremony::record_verification(&connection, "doc-1", "unknown", 130).expect("verify"));
    assert!(
        !ceremony::record_verification(&connection, "doc-1", "unknown", 140)
            .expect("repeat verify"),
        "the same verdict read twice is the same verification, not a new step"
    );
    assert!(
        ceremony::record_verification(&connection, "doc-1", "valid", 150).expect("changed verify"),
        "a changed verdict is a new verification step"
    );
    let verified: Vec<Option<String>> = audit::list(&connection, "doc-1")
        .expect("list")
        .into_iter()
        .filter(|entry| entry.step == AuditStep::Verified)
        .map(|entry| entry.detail)
        .collect();
    assert_eq!(
        verified,
        vec![Some("unknown".to_string()), Some("valid".to_string())]
    );
}

#[test]
fn the_audit_trail_cannot_be_edited_through_the_ui() {
    let audit_source = read("src-tauri/src/db/audit.rs");
    assert!(
        audit_source.contains("INSERT INTO CeremonyAudit"),
        "the guard must be reading the audit module, not an empty or renamed file"
    );
    for forbidden in ["UPDATE CeremonyAudit", "DELETE FROM CeremonyAudit"] {
        assert!(
            !audit_source.contains(forbidden),
            "`db/audit.rs` must never contain `{forbidden}`; the trail is append-only"
        );
    }

    let invoke = read("src/api/invoke.ts");
    assert!(
        invoke.contains("invoke<"),
        "the guard must be reading the frontend IPC boundary"
    );
    for line in invoke.lines() {
        if line.contains("invoke<") || line.trim_start().starts_with("invoke(") {
            assert!(
                !line.to_lowercase().contains("audit"),
                "the UI must have no audit IPC call (P3.9.3: the audit trail is not a UI in v1): \
                 {line}"
            );
        }
    }

    let commands = read("src-tauri/src/commands/mod.rs");
    assert!(
        commands.contains("signature_badge"),
        "the guard must be reading the command module"
    );
    let lower = commands.to_lowercase();
    for forbidden in [
        "delete_audit",
        "update_audit",
        "edit_audit",
        "clear_audit",
        "remove_audit",
        "set_audit",
    ] {
        assert!(
            !lower.contains(forbidden),
            "no `{forbidden}` command may exist; the audit trail cannot be edited through the UI"
        );
    }
}

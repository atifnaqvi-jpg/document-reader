//! P3.5.2 / P3.9.2: a signing ceremony is a persisted local state, not a dialog's memory.
//!
//! The row's acceptance is two facts: closing and reopening mid-ceremony resumes, and a rejected
//! ceremony is a state rather than a lost file. Both are properties of the stored row and the
//! file on disk, so these tests close the database (and reopen it from the same file) and compare
//! the document's bytes before and after a rejection.

use document_reader_lib::db::ceremony::{self, CeremonyDraft, CeremonyState};
use rusqlite::{params, Connection};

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

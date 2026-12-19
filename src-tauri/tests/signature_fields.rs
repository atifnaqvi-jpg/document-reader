//! P3.9.5: a signature field has an owner and a state.
//!
//! Before this row a signature was only a blob on a page. A field says which signer it belongs to
//! and whether it is still unsigned or has been filled by the sealed signature. The model lives in
//! SQLite beside the ceremony so it survives closing the app, and sealing the ceremony moves the
//! document's unsigned fields to signed while rejecting leaves them unsigned.

use document_reader_lib::db::ceremony::{self, CeremonyDraft};
use document_reader_lib::db::signature_field::{self, FieldState};
use rusqlite::{params, Connection};
use std::path::PathBuf;

fn seed(connection: &Connection, id: &str) {
    connection
        .execute(
            "INSERT INTO Document (id, path, format, added_at) VALUES (?1, ?2, 'pdf', 1)",
            params![id, format!("/tmp/{id}.pdf")],
        )
        .expect("seed a document");
}

fn setup() -> Connection {
    let connection = Connection::open_in_memory().expect("in-memory database");
    document_reader_lib::db::schema::apply(&connection).expect("schema");
    seed(&connection, "doc-1");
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

#[test]
fn a_signature_field_has_an_owner_and_starts_unsigned() {
    let connection = setup();
    let field = signature_field::add(&connection, "doc-1", "  Ada Lovelace  ", 100)
        .expect("add a signature field");

    assert_eq!(field.document_id, "doc-1");
    assert_eq!(field.owner, "Ada Lovelace");
    assert_eq!(field.state, FieldState::Unsigned);
    assert_eq!(field.state.code(), "unsigned");
    assert_eq!(field.created_at, 100);
    assert_eq!(field.signed_at, None);
    assert!(!field.id.is_empty(), "a field needs its own identifier");

    let listed = signature_field::list(&connection, "doc-1").expect("list fields");
    assert_eq!(listed, vec![field]);
}

#[test]
fn a_signature_field_refuses_a_blank_owner() {
    let connection = setup();
    for owner in ["", "   "] {
        let error = signature_field::add(&connection, "doc-1", owner, 100)
            .expect_err("a field without an owner must be refused");
        assert!(
            error.to_string().to_lowercase().contains("owner"),
            "the refusal must name the missing owner: {error}"
        );
    }
    assert!(
        signature_field::list(&connection, "doc-1")
            .expect("list")
            .is_empty(),
        "a refused field must not be stored"
    );
}

#[test]
fn signature_fields_survive_closing_and_reopening_the_database() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("library.db");
    {
        let connection = Connection::open(&path).expect("open database");
        document_reader_lib::db::schema::apply(&connection).expect("schema");
        seed(&connection, "doc-1");
        signature_field::add(&connection, "doc-1", "Ada Lovelace", 100).expect("add");
    }

    let reopened = Connection::open(&path).expect("reopen database");
    let fields = signature_field::list(&reopened, "doc-1").expect("list after reopen");
    assert_eq!(fields.len(), 1);
    assert_eq!(fields[0].owner, "Ada Lovelace");
    assert_eq!(fields[0].state, FieldState::Unsigned);
}

#[test]
fn sealing_the_ceremony_marks_the_documents_fields_signed() {
    let connection = setup();
    let first = signature_field::add(&connection, "doc-1", "Ada Lovelace", 100).expect("add");
    let second = signature_field::add(&connection, "doc-1", "Grace Hopper", 110).expect("add");

    ceremony::begin(&connection, "doc-1", draft(), 120).expect("begin");
    let sealed = ceremony::seal(&connection, "doc-1", "/tmp/doc (signed).pdf", 200).expect("seal");
    assert_eq!(
        sealed.state,
        ceremony::CeremonyState::Sealed,
        "the precondition is a sealed ceremony"
    );

    let fields = signature_field::list(&connection, "doc-1").expect("list");
    assert_eq!(fields.len(), 2);
    for field in &fields {
        assert_eq!(
            field.state,
            FieldState::Signed,
            "sealing the ceremony signs its fields"
        );
        assert_eq!(field.signed_at, Some(200));
    }
    let ids: Vec<&str> = fields.iter().map(|field| field.id.as_str()).collect();
    assert!(ids.contains(&first.id.as_str()) && ids.contains(&second.id.as_str()));
}

#[test]
fn rejecting_the_ceremony_leaves_signature_fields_unsigned() {
    let connection = setup();
    signature_field::add(&connection, "doc-1", "Ada Lovelace", 100).expect("add");
    ceremony::begin(&connection, "doc-1", draft(), 120).expect("begin");
    ceremony::reject(&connection, "doc-1", 200).expect("reject");

    let fields = signature_field::list(&connection, "doc-1").expect("list");
    assert_eq!(fields.len(), 1);
    assert_eq!(fields[0].state, FieldState::Unsigned);
    assert_eq!(fields[0].signed_at, None);
}

#[test]
fn a_field_belongs_to_its_document_and_every_state_round_trips() {
    let connection = setup();
    seed(&connection, "doc-2");
    signature_field::add(&connection, "doc-1", "Ada Lovelace", 100).expect("add");

    assert_eq!(
        signature_field::list(&connection, "doc-2").expect("list doc-2"),
        Vec::new(),
        "a field belongs to the document it was added to"
    );

    for (state, code) in [
        (FieldState::Unsigned, "unsigned"),
        (FieldState::Signed, "signed"),
    ] {
        assert_eq!(state.code(), code);
        assert_eq!(FieldState::parse(code).unwrap(), state);
    }
    assert!(FieldState::parse("partially-signed").is_err());

    connection
        .execute("DELETE FROM Document WHERE id = 'doc-1'", [])
        .expect("delete document");
    let remaining: i64 = connection
        .query_row("SELECT count(*) FROM SignatureField", [], |row| row.get(0))
        .expect("count fields");
    assert_eq!(
        remaining, 0,
        "removing a library row must not orphan its signature fields"
    );
}

#[test]
fn the_panel_and_boundary_name_the_signature_field_commands() {
    let panel = read("src/components/SigningCeremonyPanel.tsx");
    assert!(
        panel.contains("addSignatureField("),
        "the signing ceremony panel must call the add command"
    );
    assert!(
        panel.contains("listSignatureFields("),
        "the signing ceremony panel must read the fields"
    );
    let invoke = read("src/api/invoke.ts");
    assert!(
        invoke.contains(r#""list_signature_fields""#)
            && invoke.contains(r#""add_signature_field""#),
        "the frontend boundary must name both signature-field commands"
    );
    let lib = read("src-tauri/src/lib.rs");
    assert!(
        lib.contains("commands::list_signature_fields")
            && lib.contains("commands::add_signature_field"),
        "both commands must be registered with Tauri"
    );
}

//! P3.9.2 signed copy: the signed file is its own document row and carries the ceremony.
//!
//! Signing writes a sibling `(signed).pdf`. Opening that copy used to read `ceremony:
//! unsigned` -- the ceremony was stored only against the original's document id, and the copy
//! is a new document (its content hash differs). `finish_signing` now seals the copy's
//! ceremony and carries its signature fields across, so the copy shows `sealed` and its
//! fields `signed`.

use std::path::PathBuf;
use std::sync::Mutex;

use document_reader_lib::commands::finish_signing;
use document_reader_lib::db::ceremony::{self, CeremonyDraft, CeremonyState};
use document_reader_lib::db::signature_field::{self, FieldState};
use document_reader_lib::db::{schema, Db};
use document_reader_lib::editor::signature::pfx::import_bytes;
use document_reader_lib::editor::signature::sign::{sign_save_with, SignOptions};
use lopdf::{dictionary, Document as PdfDocument, Object};
use rusqlite::{params, Connection};

fn fixture_identity() -> document_reader_lib::editor::signature::pfx::ImportedIdentity {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/signing/signer.pfx");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    import_bytes(&bytes, "correct-horse")
        .expect("the fixture PFX opens")
        .identities
        .into_iter()
        .next()
        .expect("the fixture PFX carries one identity")
}

fn source_on_disk(name: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join(name);
    let mut document = PdfDocument::with_version("1.7");
    let pages_id = document.new_object_id();
    let content_id = document.add_object(lopdf::Stream::new(
        dictionary! {},
        b"BT /F1 24 Tf 72 720 Td (sign me) Tj ET".to_vec(),
    ));
    let page_id = document.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        "Contents" => content_id,
    });
    document.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => vec![Object::Reference(page_id)],
            "Count" => 1,
        }),
    );
    let catalog_id = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    document.trailer.set("Root", catalog_id);
    document.save(&path).expect("save the source");
    (dir, path)
}

fn draft() -> CeremonyDraft {
    CeremonyDraft {
        pfx_path: Some("/tmp/signer.pfx".to_string()),
        store_certificate_der_hex: None,
        certification_level: Some(2),
        reason: Some("approve".to_string()),
        location: None,
    }
}

#[test]
#[ignore = "requires a real PDFium library; `cargo test -- --include-ignored` after fetching it"]
fn the_signed_copy_has_its_own_sealed_ceremony_and_signed_fields() {
    let (dir, source) = source_on_disk("doc.pdf");
    let source_str = source.display().to_string();

    // The library row for the original, as the app would have created it on import.
    let db = Db(Mutex::new(Connection::open_in_memory().expect("db")));
    db.with(|connection| {
        schema::apply(connection)?;
        connection.execute(
            "INSERT INTO Document (id, path, format, added_at) VALUES (?1, ?2, 'pdf', 1)",
            params!["doc-1", source_str],
        )?;
        signature_field::add(connection, "doc-1", "Ada Lovelace", 100)?;
        ceremony::begin(connection, "doc-1", draft(), 120)?;
        Ok(())
    })
    .expect("seed the original");

    // A real signed outcome through the shipped signer.
    let outcome = sign_save_with(
        &source,
        &fixture_identity(),
        SignOptions {
            certification: None,
            reason: Some("approve".to_string()),
            location: None,
        },
    )
    .expect("the source signs");
    let signed_path = outcome.path.clone();

    finish_signing(&db, "doc-1", Ok(outcome), 200).expect("finish_signing seals the copy");

    db.with(|connection| {
        // The signed copy is its own document row, at the signed path.
        let copy_id: String = connection.query_row(
            "SELECT id FROM Document WHERE path = ?1",
            params![signed_path],
            |row| row.get(0),
        )?;
        assert_ne!(copy_id, "doc-1", "the signed copy is a separate document");

        // Its ceremony is sealed, and points at the signed file.
        let copy_ceremony = ceremony::get(connection, &copy_id)?;
        assert_eq!(copy_ceremony.state, CeremonyState::Sealed);
        assert_eq!(
            copy_ceremony.signed_path.as_deref(),
            Some(signed_path.as_str())
        );

        // Its signature field is the one the user added, now Signed.
        let fields = signature_field::list(connection, &copy_id)?;
        assert_eq!(fields.len(), 1);
        assert_eq!(fields[0].owner, "Ada Lovelace");
        assert_eq!(fields[0].state, FieldState::Signed);
        Ok(())
    })
    .expect("assert the signed copy's state");

    drop(dir);
}

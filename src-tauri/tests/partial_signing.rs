//! P3.9.6: a signing ceremony can stop halfway and the persisted state says so.
//!
//! A signing attempt that fails must not disappear: the ceremony stays `partially-signed`, its
//! signature fields stay unsigned, no partial signed copy is left on disk, and the failure is
//! recorded in the append-only audit trail with its non-secret reason. A sealed copy is never
//! rewritten by a later failure, and sealing or rejecting clears the transient reason while keeping
//! the audit row.

use std::path::{Path, PathBuf};

use document_reader_lib::commands::finish_signing;
use document_reader_lib::db::audit::{self, AuditStep};
use document_reader_lib::db::ceremony::{self, CeremonyDraft, CeremonyState};
use document_reader_lib::db::signature_field::{self, FieldState};
use document_reader_lib::db::{schema, Db};
use document_reader_lib::editor::signature::pfx::import_bytes;
use document_reader_lib::editor::signature::sign::{sign_save_with, SignOptions};
use document_reader_lib::editor::signature::signer::Signer;
use document_reader_lib::model::AppError;
use lopdf::{dictionary, Document as PdfDocument};
use rusqlite::{params, Connection};

fn seed(connection: &Connection, id: &str, path: &str) {
    connection
        .execute(
            "INSERT INTO Document (id, path, format, added_at) VALUES (?1, ?2, 'pdf', 1)",
            params![id, path],
        )
        .expect("seed a document");
}

fn setup() -> Connection {
    let connection = Connection::open_in_memory().expect("in-memory database");
    schema::apply(&connection).expect("schema");
    seed(&connection, "doc-1", "/tmp/doc.pdf");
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

fn write_plain_pdf(path: &Path) {
    let mut document = PdfDocument::with_version("1.4");
    let pages_id = document.new_object_id();
    let page_id = document.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
    });
    document.objects.insert(
        pages_id,
        lopdf::Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => vec![page_id.into()],
            "Count" => 1,
        }),
    );
    let catalog_id = document.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    document
        .trailer
        .set("Root", lopdf::Object::Reference(catalog_id));
    document.save(path).expect("save the source PDF");
}

struct RefusingSigner {
    chain: Vec<Vec<u8>>,
}

impl Signer for RefusingSigner {
    fn label(&self) -> &str {
        "refusing transport"
    }

    fn chain(&self) -> &[Vec<u8>] {
        &self.chain
    }

    fn sign_rsa_sha256(&self, _message: &[u8]) -> Result<Vec<u8>, AppError> {
        Err(AppError::SignatureBuildFailed(
            "the store key refused the signature".to_string(),
        ))
    }
}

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

#[test]
fn a_failed_signing_attempt_keeps_the_ceremony_partial_and_records_the_reason() {
    let connection = setup();
    signature_field::add(&connection, "doc-1", "Ada Lovelace", 100).expect("add a field");
    ceremony::begin(&connection, "doc-1", draft(), 120).expect("begin");

    let failed = ceremony::record_failure(
        &connection,
        "doc-1",
        "the store key refused the signature",
        200,
    )
    .expect("record the failed signing attempt");

    assert_eq!(failed.state, CeremonyState::PartiallySigned);
    assert_eq!(
        failed.last_failure.as_deref(),
        Some("the store key refused the signature")
    );
    assert_eq!(failed.signed_path, None);

    let fields = signature_field::list(&connection, "doc-1").expect("list fields");
    assert_eq!(fields.len(), 1);
    assert_eq!(fields[0].state, FieldState::Unsigned);
    assert_eq!(fields[0].signed_at, None);

    let entries = audit::list(&connection, "doc-1").expect("list audit");
    let last = entries.last().expect("the failure must be recorded");
    assert_eq!(last.step, AuditStep::Failed);
    assert_eq!(last.at, 200);
    assert!(
        last.detail
            .as_deref()
            .is_some_and(|detail| detail.contains("refused the signature")),
        "the failed step must carry the non-secret reason: {:?}",
        last.detail
    );
}

#[test]
fn a_failure_reason_survives_closing_and_reopening_the_database() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("library.db");
    {
        let connection = Connection::open(&path).expect("open database");
        schema::apply(&connection).expect("schema");
        seed(&connection, "doc-1", "/tmp/doc.pdf");
        ceremony::begin(&connection, "doc-1", draft(), 100).expect("begin");
        ceremony::record_failure(&connection, "doc-1", "the PFX password was wrong", 200)
            .expect("record failure");
    }

    let reopened = Connection::open(&path).expect("reopen database");
    let resumed = ceremony::get(&reopened, "doc-1").expect("read after reopen");
    assert_eq!(resumed.state, CeremonyState::PartiallySigned);
    assert_eq!(
        resumed.last_failure.as_deref(),
        Some("the PFX password was wrong")
    );
    let entries = audit::list(&reopened, "doc-1").expect("read audit after reopen");
    assert_eq!(
        entries.last().map(|entry| entry.step),
        Some(AuditStep::Failed)
    );
}

#[test]
fn a_failed_attempt_does_not_unseal_a_signed_copy() {
    let connection = setup();
    ceremony::begin(&connection, "doc-1", draft(), 100).expect("begin");
    let sealed = ceremony::seal(&connection, "doc-1", "/tmp/doc (signed).pdf", 200).expect("seal");
    assert_eq!(sealed.state, CeremonyState::Sealed);

    let failed = ceremony::record_failure(&connection, "doc-1", "a later attempt failed", 300)
        .expect("record failure");

    assert_eq!(failed.state, CeremonyState::Sealed);
    assert_eq!(
        failed.signed_path.as_deref(),
        Some("/tmp/doc (signed).pdf"),
        "a failed later attempt must not discard the signed copy that already exists"
    );
    let entries = audit::list(&connection, "doc-1").expect("list audit");
    assert_eq!(
        entries.last().map(|entry| entry.step),
        Some(AuditStep::Failed)
    );
}

#[test]
fn sealing_or_rejecting_clears_the_last_failure_but_keeps_the_audit_step() {
    let connection = setup();
    seed(&connection, "doc-2", "/tmp/doc2.pdf");

    ceremony::begin(&connection, "doc-1", draft(), 100).expect("begin doc-1");
    ceremony::record_failure(&connection, "doc-1", "wrong password", 150).expect("fail doc-1");
    let sealed = ceremony::seal(&connection, "doc-1", "/tmp/doc (signed).pdf", 200).expect("seal");
    assert_eq!(sealed.state, CeremonyState::Sealed);
    assert_eq!(
        sealed.last_failure, None,
        "a sealed ceremony must not keep a stale failure reason"
    );
    let steps: Vec<AuditStep> = audit::list(&connection, "doc-1")
        .expect("list doc-1")
        .into_iter()
        .map(|entry| entry.step)
        .collect();
    assert!(steps.contains(&AuditStep::Failed));
    assert_eq!(steps.last(), Some(&AuditStep::Signed));

    ceremony::begin(&connection, "doc-2", draft(), 100).expect("begin doc-2");
    ceremony::record_failure(&connection, "doc-2", "wrong password", 150).expect("fail doc-2");
    let rejected = ceremony::reject(&connection, "doc-2", 200).expect("reject doc-2");
    assert_eq!(rejected.state, CeremonyState::Rejected);
    assert_eq!(rejected.last_failure, None);
    let steps: Vec<AuditStep> = audit::list(&connection, "doc-2")
        .expect("list doc-2")
        .into_iter()
        .map(|entry| entry.step)
        .collect();
    assert_eq!(steps.last(), Some(&AuditStep::Rejected));
    assert!(steps.contains(&AuditStep::Failed));
}

#[test]
fn a_refused_signing_attempt_leaves_no_partial_pdf_and_the_ceremony_says_so() {
    let dir = tempfile::tempdir().expect("temp dir");
    let source = dir.path().join("report.pdf");
    write_plain_pdf(&source);
    let original = std::fs::read(&source).expect("read source");

    let db = Db::open_in_memory().expect("in-memory database");
    let source_text = source.to_string_lossy().to_string();
    db.with_mut(|connection| {
        seed(connection, "doc-1", &source_text);
        signature_field::add(connection, "doc-1", "Ada Lovelace", 100)?;
        ceremony::begin(connection, "doc-1", draft(), 120)?;
        Ok(())
    })
    .expect("seed the database");

    let signer = RefusingSigner {
        chain: fixture_identity().chain,
    };
    let error = sign_save_with(&source, &signer, SignOptions::default())
        .expect_err("the refusing transport must fail the save");
    let outcome = finish_signing(&db, "doc-1", Err(error), 200);
    assert!(
        outcome.is_err(),
        "the original signing error must reach the caller"
    );

    assert_eq!(
        std::fs::read(&source).expect("re-read source"),
        original,
        "a failed signing attempt must leave the original untouched"
    );
    let left: Vec<String> = std::fs::read_dir(dir.path())
        .expect("read temp dir")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .filter(|name| name != "report.pdf")
        .collect();
    assert!(
        left.is_empty(),
        "a failed signing attempt must not leave a partial signed copy: {left:?}"
    );

    let failed = db
        .with(|connection| ceremony::get(connection, "doc-1"))
        .expect("read ceremony");
    assert_eq!(failed.state, CeremonyState::PartiallySigned);
    assert!(
        failed
            .last_failure
            .as_deref()
            .is_some_and(|reason| reason.contains("the store key refused the signature")),
        "the ceremony must say why it stopped partway: {:?}",
        failed.last_failure
    );
    let entries = db
        .with(|connection| audit::list(connection, "doc-1"))
        .expect("list audit");
    assert_eq!(
        entries.last().map(|entry| entry.step),
        Some(AuditStep::Failed)
    );
    let fields = db
        .with(|connection| signature_field::list(connection, "doc-1"))
        .expect("list fields");
    assert_eq!(fields[0].state, FieldState::Unsigned);
}

#[test]
fn the_failed_audit_step_round_trips() {
    assert_eq!(AuditStep::Failed.code(), "failed");
    assert_eq!(AuditStep::parse("failed").unwrap(), AuditStep::Failed);
}

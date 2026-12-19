//! P3.9.4: the verification report is a printable PDF built from the audit trail and the badge's
//! evidence, and it must state the badge's limits rather than only its verdict.

use document_reader_lib::commands::{
    badge_for, build_verification_report, write_verification_report,
};
use document_reader_lib::db::audit::{self, AuditEntry, AuditStep};
use document_reader_lib::db::ceremony::{self, CeremonyState, SigningCeremony};
use document_reader_lib::db::{documents, Db};
use document_reader_lib::editor::signature::badge::{self, Integrity, SignatureEvidence};

use document_reader_lib::editor::signature::revocation::{NotCheckedReason, Revocation};
use document_reader_lib::editor::signature::store::Assessment;
use document_reader_lib::model::{DocumentMeta, Format};
use lopdf::{dictionary, Document};

fn plain_pdf() -> Vec<u8> {
    let mut document = Document::with_version("1.4");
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
    let mut bytes = Vec::new();
    document.save_to(&mut bytes).expect("write blank PDF");
    bytes
}

fn extract_text(bytes: &[u8]) -> String {
    let document = Document::load_mem(bytes).expect("the report must parse as a PDF");
    let mut text = String::new();
    for (_, page_id) in document.get_pages() {
        text.push_str(&String::from_utf8_lossy(
            &document.get_page_content(page_id),
        ));
        text.push('\n');
    }
    text.replace("\\(", "(")
        .replace("\\)", ")")
        .replace("\\\\", "\\")
}

fn unsigned_ceremony() -> SigningCeremony {
    SigningCeremony {
        document_id: "doc-1".to_string(),
        state: CeremonyState::Unsigned,
        pfx_path: None,
        store_certificate_der_hex: None,
        certification_level: None,
        reason: None,
        location: None,
        signed_path: None,
        last_failure: None,
        updated_at: 0,
    }
}

fn unknown_assessment() -> Assessment {
    let evidence = SignatureEvidence {
        integrity: Integrity::Intact,
        later_revision: false,
        anchored: false,
        revocation: Revocation::NotChecked {
            reason: NotCheckedReason::NoData,
        },
        certification_level: None,
    };
    let detail = badge::explain(&evidence);
    Assessment {
        badge: detail.badge,
        integrity: evidence.integrity,
        anchored: false,
        chain_depth: None,
        revocation: detail.revocation,
        certification_level: None,
        lines: detail.lines(),
        reason: "no trust anchors are imported, so this signature cannot be confirmed".to_string(),
    }
}

#[test]
fn the_report_is_a_printable_pdf_with_the_badge_and_its_limits() {
    let entries: Vec<AuditEntry> = Vec::new();
    let bytes = build_verification_report(
        "report.pdf",
        &badge_for(None),
        &unsigned_ceremony(),
        &entries,
        1_700_000_000,
    )
    .expect("build report");

    assert!(
        bytes.starts_with(b"%PDF-"),
        "the report must be a PDF, not a plain text file"
    );
    let text = extract_text(&bytes);
    for expected in [
        "Signature verification report",
        "Document: report.pdf",
        "Badge: unsigned",
        "this document carries no signature",
        "anchored to a local anchor",
        "no revocation data",
        "Ceremony: unsigned",
    ] {
        assert!(
            text.contains(expected),
            "the report must state `{expected}`; extracted text was:\n{text}"
        );
    }
}

#[test]
fn the_report_carries_the_verifiers_evidence_lines_not_only_the_verdict() {
    let assessment = unknown_assessment();
    let rendered = badge_for(Some(assessment));
    let entries: Vec<AuditEntry> = Vec::new();
    let bytes = build_verification_report(
        "signed.pdf",
        &rendered,
        &unsigned_ceremony(),
        &entries,
        1_700_000_000,
    )
    .expect("build report");

    let text = extract_text(&bytes);
    for expected in [
        "Badge: unknown",
        "certificate chain: not anchored in any local trust store",
        "revocation: not checked (offline, no data)",
        "no trust anchors are imported, so this signature cannot be confirmed",
    ] {
        assert!(
            text.contains(expected),
            "the report must carry the verifier's own evidence line `{expected}`; extracted text was:\n{text}"
        );
    }
}

#[test]
fn every_audit_step_and_timestamp_appears_in_order_in_the_report() {
    let entries = vec![
        AuditEntry {
            id: 1,
            document_id: "doc-1".to_string(),
            step: AuditStep::Opened,
            detail: None,
            at: 100,
        },
        AuditEntry {
            id: 2,
            document_id: "doc-1".to_string(),
            step: AuditStep::IdentityChosen,
            detail: Some("PKCS#12 /tmp/signer.pfx".to_string()),
            at: 200,
        },
        AuditEntry {
            id: 3,
            document_id: "doc-1".to_string(),
            step: AuditStep::LevelChosen,
            detail: Some("certification P=2".to_string()),
            at: 300,
        },
        AuditEntry {
            id: 4,
            document_id: "doc-1".to_string(),
            step: AuditStep::Signed,
            detail: Some("/out/signed.pdf".to_string()),
            at: 400,
        },
        AuditEntry {
            id: 5,
            document_id: "doc-1".to_string(),
            step: AuditStep::Verified,
            detail: Some("unknown".to_string()),
            at: 500,
        },
        AuditEntry {
            id: 6,
            document_id: "doc-1".to_string(),
            step: AuditStep::Rejected,
            detail: None,
            at: 600,
        },
    ];
    let sealed = SigningCeremony {
        state: CeremonyState::Sealed,
        signed_path: Some("/out/signed.pdf".to_string()),
        ..unsigned_ceremony()
    };

    let bytes = build_verification_report(
        "doc.pdf",
        &badge_for(None),
        &sealed,
        &entries,
        1_700_000_000,
    )
    .expect("build report");
    let text = extract_text(&bytes);

    let mut cursor = 0;
    for (step, timestamp, detail) in [
        ("opened", "1970-01-01T00:01:40Z", None),
        (
            "identity-chosen",
            "1970-01-01T00:03:20Z",
            Some("PKCS#12 /tmp/signer.pfx"),
        ),
        (
            "level-chosen",
            "1970-01-01T00:05:00Z",
            Some("certification P=2"),
        ),
        ("signed", "1970-01-01T00:06:40Z", Some("/out/signed.pdf")),
        ("verified", "1970-01-01T00:08:20Z", Some("unknown")),
        ("rejected", "1970-01-01T00:10:00Z", None),
    ] {
        let needle = format!("{timestamp} {step}");
        let found = text[cursor..].find(&needle).unwrap_or_else(|| {
            panic!("missing audit row `{needle}` in order; extracted text was:\n{text}")
        });
        cursor += found + needle.len();
        if let Some(detail) = detail {
            assert!(
                text.contains(detail),
                "the audit detail `{detail}` must be in the report"
            );
        }
    }
    assert!(
        text.contains("Ceremony: sealed"),
        "the report must state the ceremony state; extracted text was:\n{text}"
    );
    assert!(
        text.contains("/out/signed.pdf"),
        "the report must name the sealed copy"
    );
}

#[test]
fn writing_the_report_lands_a_pdf_on_disk_from_the_persisted_trail() {
    let dir = tempfile::tempdir().expect("temp dir");
    let document_path = dir.path().join("paper.pdf");
    std::fs::write(&document_path, plain_pdf()).expect("write source PDF");

    let db = Db::open_in_memory().expect("in-memory database");
    let meta = DocumentMeta {
        id: String::new(),
        title: Some("paper".to_string()),
        author: None,
        pages: Some(1),
        format: Format::Pdf,
        encrypted: false,
    };
    let path = document_path.to_string_lossy().to_string();
    let id = db
        .with_mut(|connection| {
            documents::upsert(
                connection,
                documents::Import {
                    path: &path,
                    meta: &meta,
                    size: 100,
                    content_hash: "hash-paper",
                },
                1,
            )
        })
        .expect("insert document")
        .meta
        .id;

    db.with(|connection| {
        ceremony::begin(
            connection,
            &id,
            ceremony::CeremonyDraft {
                pfx_path: Some("/tmp/signer.pfx".to_string()),
                store_certificate_der_hex: None,
                certification_level: Some(2),
                reason: Some("approve the report".to_string()),
                location: Some("Leeds".to_string()),
            },
            100,
        )?;
        audit::append(
            connection,
            &id,
            AuditStep::Verified,
            Some("unknown".to_string()),
            200,
        )
    })
    .expect("seed ceremony and audit");

    let out = dir.path().join("verification-report.pdf");
    let out_path = out.to_string_lossy().to_string();
    write_verification_report(&db, &id, &out_path, 1_700_000_000).expect("write report");

    let written = std::fs::read(&out).expect("the report file must exist");
    assert!(
        written.starts_with(b"%PDF-"),
        "the written file must be a PDF"
    );
    let text = extract_text(&written);
    for expected in [
        "Badge: unsigned",
        "Ceremony: partially-signed",
        "identity-chosen",
        "PKCS#12 /tmp/signer.pfx",
        "level-chosen",
        "certification P=2",
        "verified",
        "unknown",
        "anchored to a local anchor",
        "no revocation data",
    ] {
        assert!(
            text.contains(expected),
            "the written report must carry `{expected}`; extracted text was:\n{text}"
        );
    }
}

#[test]
fn a_stopped_or_rejected_ceremony_says_so_in_the_report() {
    let entries = vec![
        AuditEntry {
            id: 1,
            document_id: "doc-1".to_string(),
            step: AuditStep::Opened,
            detail: None,
            at: 100,
        },
        AuditEntry {
            id: 2,
            document_id: "doc-1".to_string(),
            step: AuditStep::Failed,
            detail: Some("the store key refused the signature".to_string()),
            at: 200,
        },
    ];
    let partial = SigningCeremony {
        state: CeremonyState::PartiallySigned,
        last_failure: Some("the store key refused the signature".to_string()),
        ..unsigned_ceremony()
    };
    let bytes = build_verification_report(
        "doc.pdf",
        &badge_for(None),
        &partial,
        &entries,
        1_700_000_000,
    )
    .expect("build partial report");
    let text = extract_text(&bytes);
    for expected in [
        "Ceremony: partially-signed",
        "The ceremony stopped partway",
        "Last signing attempt failed: the store key refused the signature",
        "1970-01-01T00:03:20Z failed: the store key refused the signature",
    ] {
        assert!(
            text.contains(expected),
            "a partially-signed report must carry `{expected}`; extracted text was:\n{text}"
        );
    }

    let rejected = SigningCeremony {
        state: CeremonyState::Rejected,
        last_failure: None,
        ..unsigned_ceremony()
    };
    let bytes = build_verification_report(
        "doc.pdf",
        &badge_for(None),
        &rejected,
        &entries,
        1_700_000_000,
    )
    .expect("build rejected report");
    let text = extract_text(&bytes);
    for expected in [
        "Ceremony: rejected",
        "The ceremony was rejected: the document file was not changed.",
    ] {
        assert!(
            text.contains(expected),
            "a rejected report must carry `{expected}`; extracted text was:\n{text}"
        );
    }
}

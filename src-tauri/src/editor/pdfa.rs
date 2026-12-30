//! PDF/A-2b save and DocuPro's own standards check (P3.16.1).
//!
//! The pass is deliberately the **minimal** one the design fixes (D4): an XMP `/Metadata`
//! stream identifying PDF/A-2b, an sRGB `/OutputIntent` when the catalog has none, a trailer
//! `/ID`, and the entries PDF/A-2b forbids dropped and named. It is not a certification, and
//! the check that follows it is DocuPro's own six-rule list (D5) — never presented as
//! veraPDF, and never reporting a rule it does not evaluate (font embedding) as a pass.
//!
//! Every write is one `write_atomically` to a new sibling copy; the source is only read.

use std::path::{Path, PathBuf};

use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};

use crate::model::AppError;

const STANDARD: &str = "PDF/A-2b";
const LIMITS_SENTENCE: &str =
    "These are DocuPro's own checks, not veraPDF and not a certification.";

/// One finding of DocuPro's PDF/A-2b rule list.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfaFinding {
    pub code: String,
    pub object: String,
    pub message: String,
}

/// A rule DocuPro does not evaluate. Listed so an unassessed rule is never read as a pass.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfaNotChecked {
    pub code: String,
    pub message: String,
}

/// The result of DocuPro's PDF/A-2b standards check.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfaCheck {
    pub standard: String,
    pub findings: Vec<PdfaFinding>,
    pub not_checked: Vec<PdfaNotChecked>,
}

/// What a PDF/A-2b save wrote and what the conformance pass dropped.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfaOutcome {
    pub path: String,
    pub standard: String,
    pub dropped: Vec<String>,
    pub check: PdfaCheck,
}

/// Where the exported HTML report was written.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfaReportOutcome {
    pub path: String,
}

fn catalog_id(document: &Document) -> Option<ObjectId> {
    document.trailer.get(b"Root").ok()?.as_reference().ok()
}

fn catalog_dict(document: &Document) -> Option<&Dictionary> {
    document
        .get_object(catalog_id(document)?)
        .ok()?
        .as_dict()
        .ok()
}

fn is_javascript_action(document: &Document, value: &Object) -> bool {
    let Ok((_, object)) = document.dereference(value) else {
        return false;
    };
    object
        .as_dict()
        .map(|dict| {
            dict.get(b"S")
                .and_then(Object::as_name)
                .map(|name| name == b"JavaScript")
                .unwrap_or(false)
        })
        .unwrap_or(false)
}

fn names_key_present(document: &Document, key: &[u8]) -> bool {
    let Some(catalog) = catalog_dict(document) else {
        return false;
    };
    let Ok(names_value) = catalog.get(b"Names") else {
        return false;
    };
    let Ok((_, names)) = document.dereference(names_value) else {
        return false;
    };
    names
        .as_dict()
        .map(|dict| dict.get(key).is_ok())
        .unwrap_or(false)
}

/// Removes `key` from the catalog's `/Names` dictionary. Returns whether it was present.
fn strip_names_key(document: &mut Document, key: &[u8]) -> bool {
    let Some(cat_id) = catalog_id(document) else {
        return false;
    };
    let Some(names_value) = catalog_dict(document)
        .and_then(|catalog| catalog.get(b"Names").ok())
        .cloned()
    else {
        return false;
    };
    match names_value {
        Object::Reference(names_id) => {
            let Some(mut names) = document
                .get_object(names_id)
                .ok()
                .and_then(|object| object.as_dict().ok())
                .cloned()
            else {
                return false;
            };
            if names.get(key).is_err() {
                return false;
            }
            names.remove(key);
            if names.is_empty() {
                if let Ok(Object::Dictionary(catalog)) = document.get_object_mut(cat_id) {
                    catalog.remove(b"Names");
                }
            } else if let Ok(Object::Dictionary(target)) = document.get_object_mut(names_id) {
                *target = names;
            }
            true
        }
        Object::Dictionary(mut names) => {
            if names.get(key).is_err() {
                return false;
            }
            names.remove(key);
            if let Ok(Object::Dictionary(catalog)) = document.get_object_mut(cat_id) {
                if names.is_empty() {
                    catalog.remove(b"Names");
                } else {
                    catalog.set("Names", Object::Dictionary(names));
                }
            }
            true
        }
        _ => false,
    }
}

fn has_embedded_files(document: &Document) -> bool {
    if names_key_present(document, b"EmbeddedFiles") {
        return true;
    }
    catalog_dict(document)
        .map(|catalog| catalog.get(b"AF").is_ok())
        .unwrap_or(false)
}

fn strip_embedded_files(document: &mut Document) -> bool {
    let mut removed = strip_names_key(document, b"EmbeddedFiles");
    if let Some(cat_id) = catalog_id(document) {
        let has_af = catalog_dict(document)
            .map(|catalog| catalog.get(b"AF").is_ok())
            .unwrap_or(false);
        if has_af {
            if let Ok(Object::Dictionary(catalog)) = document.get_object_mut(cat_id) {
                catalog.remove(b"AF");
            }
            removed = true;
        }
    }
    removed
}

fn need_appearances_true(document: &Document) -> bool {
    let Some(catalog) = catalog_dict(document) else {
        return false;
    };
    let Ok(acro_value) = catalog.get(b"AcroForm") else {
        return false;
    };
    let Ok((_, acro)) = document.dereference(acro_value) else {
        return false;
    };
    acro.as_dict()
        .ok()
        .and_then(|dict| dict.get(b"NeedAppearances").ok())
        .map(|value| matches!(value, Object::Boolean(true)))
        .unwrap_or(false)
}

fn strip_need_appearances(document: &mut Document) -> bool {
    let Some(cat_id) = catalog_id(document) else {
        return false;
    };
    let Some(acro_value) = catalog_dict(document)
        .and_then(|catalog| catalog.get(b"AcroForm").ok())
        .cloned()
    else {
        return false;
    };
    match acro_value {
        Object::Reference(acro_id) => {
            let Some(mut acro) = document
                .get_object(acro_id)
                .ok()
                .and_then(|object| object.as_dict().ok())
                .cloned()
            else {
                return false;
            };
            if acro.get(b"NeedAppearances").is_err() {
                return false;
            }
            acro.remove(b"NeedAppearances");
            if let Ok(Object::Dictionary(target)) = document.get_object_mut(acro_id) {
                *target = acro;
            }
            true
        }
        Object::Dictionary(mut acro) => {
            if acro.get(b"NeedAppearances").is_err() {
                return false;
            }
            acro.remove(b"NeedAppearances");
            if let Ok(Object::Dictionary(catalog)) = document.get_object_mut(cat_id) {
                catalog.set("AcroForm", Object::Dictionary(acro));
            }
            true
        }
        _ => false,
    }
}

fn has_javascript(document: &Document) -> bool {
    if names_key_present(document, b"JavaScript") {
        return true;
    }
    for object in document.objects.values() {
        let dict = match object {
            Object::Dictionary(dict) => dict,
            Object::Stream(stream) => &stream.dict,
            _ => continue,
        };
        for key in [b"OpenAction".as_slice(), b"A".as_slice()] {
            if let Ok(value) = dict.get(key) {
                if is_javascript_action(document, value) {
                    return true;
                }
            }
        }
        if let Ok(value) = dict.get(b"AA") {
            if let Ok((_, actions)) = document.dereference(value) {
                if let Ok(actions) = actions.as_dict() {
                    if actions
                        .iter()
                        .any(|(_, value)| is_javascript_action(document, value))
                    {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Strips JavaScript actions (catalog `/OpenAction`, `/A`, `/AA` anywhere, the named
/// JavaScript tree) from the document in place. Returns whether any was found.
fn strip_javascript(document: &mut Document) -> bool {
    let mut found = names_key_present(document, b"JavaScript");
    if found {
        strip_names_key(document, b"JavaScript");
    }
    let ids: Vec<ObjectId> = document.objects.keys().copied().collect();
    for id in ids {
        let (mut dict, _is_stream) = match document.objects.get(&id) {
            Some(Object::Dictionary(dict)) => (dict.clone(), false),
            Some(Object::Stream(stream)) => (stream.dict.clone(), true),
            _ => continue,
        };
        let mut changed = false;
        for key in [b"OpenAction".as_slice(), b"A".as_slice()] {
            if let Ok(value) = dict.get(key) {
                let value = value.clone();
                if is_javascript_action(document, &value) {
                    found = true;
                    dict.remove(key);
                    changed = true;
                }
            }
        }
        if let Ok(value) = dict.get(b"AA").cloned() {
            match &value {
                Object::Reference(aa_id) => {
                    let aa_id = *aa_id;
                    if let Some(mut actions) = document
                        .objects
                        .get(&aa_id)
                        .and_then(|object| object.as_dict().ok())
                        .cloned()
                    {
                        let js_keys: Vec<Vec<u8>> = actions
                            .iter()
                            .filter(|(_, value)| is_javascript_action(document, value))
                            .map(|(key, _)| key.clone())
                            .collect();
                        if !js_keys.is_empty() {
                            found = true;
                            for key in &js_keys {
                                actions.remove(key);
                            }
                            if actions.is_empty() {
                                dict.remove(b"AA");
                            } else if let Some(Object::Dictionary(target)) =
                                document.objects.get_mut(&aa_id)
                            {
                                *target = actions;
                            }
                            changed = true;
                        }
                    }
                }
                Object::Dictionary(actions) => {
                    let js_keys: Vec<Vec<u8>> = actions
                        .iter()
                        .filter(|(_, value)| is_javascript_action(document, value))
                        .map(|(key, _)| key.clone())
                        .collect();
                    if !js_keys.is_empty() {
                        found = true;
                        let mut actions = actions.clone();
                        for key in &js_keys {
                            actions.remove(key);
                        }
                        if actions.is_empty() {
                            dict.remove(b"AA");
                        } else {
                            dict.set("AA", Object::Dictionary(actions));
                        }
                        changed = true;
                    }
                }
                _ => {}
            }
        }
        if changed {
            match document.objects.get_mut(&id) {
                Some(Object::Dictionary(target)) => *target = dict,
                Some(Object::Stream(stream)) => stream.dict = dict,
                _ => {}
            }
        }
    }
    found
}

fn metadata_text(document: &Document) -> Option<String> {
    let catalog = catalog_dict(document)?;
    let metadata = catalog.get(b"Metadata").ok()?;
    let (_, object) = document.dereference(metadata).ok()?;
    let stream = object.as_stream().ok()?;
    let bytes = stream
        .decompressed_content()
        .unwrap_or_else(|_| stream.content.clone());
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn xmp_has(text: &str, name: &str, value: &str) -> bool {
    let mut rest = text;
    while let Some(at) = rest.find(name) {
        let after = &rest[at + name.len()..];
        let window: String = after.chars().take(24).collect();
        if window.contains(&format!(">{value}<"))
            || window.contains(&format!("\"{value}\""))
            || window.contains(&format!("'{value}'"))
        {
            return true;
        }
        rest = after;
    }
    false
}

fn xmp_declares_pdfa_2b(text: &str) -> bool {
    text.contains("http://www.aiim.org/pdfa/ns/id/")
        && xmp_has(text, "pdfaid:part", "2")
        && xmp_has(text, "pdfaid:conformance", "B")
}

fn has_output_intent(document: &Document) -> bool {
    let Some(catalog) = catalog_dict(document) else {
        return false;
    };
    let Ok(value) = catalog.get(b"OutputIntents") else {
        return false;
    };
    let Ok((_, object)) = document.dereference(value) else {
        return false;
    };
    let Ok(array) = object.as_array() else {
        return false;
    };
    array.iter().any(|entry| {
        let Ok((_, intent)) = document.dereference(entry) else {
            return false;
        };
        intent
            .as_dict()
            .map(|dict| {
                dict.get(b"S")
                    .and_then(Object::as_name)
                    .map(|name| name == b"GTS_PDFA1")
                    .unwrap_or(false)
            })
            .unwrap_or(false)
    })
}

fn not_checked_list() -> Vec<PdfaNotChecked> {
    vec![PdfaNotChecked {
        code: "FONT_EMBEDDING".to_string(),
        message: "Font embedding is not checked: DocuPro does not verify that every font \
                  is embedded or carries a Unicode mapping."
            .to_string(),
    }]
}

fn check_of(document: &Document, encrypted: bool) -> PdfaCheck {
    let mut findings = Vec::new();
    match metadata_text(document) {
        Some(text) if xmp_declares_pdfa_2b(&text) => {}
        Some(_) => findings.push(PdfaFinding {
            code: "PDFA_XMP".to_string(),
            object: "Catalog /Metadata".to_string(),
            message: "The XMP /Metadata stream does not declare PDF/A-2b (pdfaid:part 2, \
                      pdfaid:conformance B)."
                .to_string(),
        }),
        None => findings.push(PdfaFinding {
            code: "PDFA_XMP".to_string(),
            object: "Catalog /Metadata".to_string(),
            message: "The document has no XMP /Metadata stream identifying PDF/A-2b.".to_string(),
        }),
    }
    if !has_output_intent(document) {
        findings.push(PdfaFinding {
            code: "PDFA_OUTPUT_INTENT".to_string(),
            object: "Catalog /OutputIntents".to_string(),
            message: "The document has no sRGB /OutputIntent (GTS_PDFA1).".to_string(),
        });
    }
    if encrypted || document.trailer.get(b"Encrypt").is_ok() {
        findings.push(PdfaFinding {
            code: "PDFA_NO_ENCRYPTION".to_string(),
            object: "Trailer /Encrypt".to_string(),
            message: "The document is encrypted; PDF/A-2b forbids encryption.".to_string(),
        });
    }
    if has_javascript(document) {
        findings.push(PdfaFinding {
            code: "PDFA_NO_JS".to_string(),
            object: "Catalog /Names /JavaScript".to_string(),
            message: "The document contains JavaScript; PDF/A-2b forbids JavaScript actions."
                .to_string(),
        });
    }
    if has_embedded_files(document) {
        findings.push(PdfaFinding {
            code: "PDFA_NO_EMBEDDED_FILES".to_string(),
            object: "Catalog /Names /EmbeddedFiles".to_string(),
            message: "The document contains embedded files; PDF/A-2b forbids embedded files."
                .to_string(),
        });
    }
    if need_appearances_true(document) {
        findings.push(PdfaFinding {
            code: "PDFA_NEED_APPEARANCES".to_string(),
            object: "AcroForm /NeedAppearances".to_string(),
            message: "The form sets /NeedAppearances true; PDF/A-2b forbids it.".to_string(),
        });
    }
    PdfaCheck {
        standard: STANDARD.to_string(),
        findings,
        not_checked: not_checked_list(),
    }
}

/// Runs DocuPro's own PDF/A-2b rule list over the document bytes (read-only).
pub fn check_in_bytes(bytes: &[u8]) -> Result<PdfaCheck, AppError> {
    let encrypted = crate::editor::protect::is_encrypted_bytes(bytes)?;
    match Document::load_mem(bytes) {
        Ok(document) => Ok(check_of(&document, encrypted)),
        Err(_) if encrypted => Ok(PdfaCheck {
            standard: STANDARD.to_string(),
            findings: vec![PdfaFinding {
                code: "PDFA_NO_ENCRYPTION".to_string(),
                object: "Trailer /Encrypt".to_string(),
                message: "The document is encrypted; PDF/A-2b forbids encryption.".to_string(),
            }],
            not_checked: {
                let mut items = not_checked_list();
                items.push(PdfaNotChecked {
                    code: "PDFA_OTHER_RULES".to_string(),
                    message: "The document is encrypted; the other PDF/A-2b rules were not \
                              assessed without its password."
                        .to_string(),
                });
                items
            },
        }),
        Err(error) => Err(AppError::Other(format!("could not read PDF: {error}"))),
    }
}

fn build_xmp() -> String {
    "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n\
     <x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n\
      <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n\
       <rdf:Description rdf:about=\"\" xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\">\n\
        <pdfaid:part>2</pdfaid:part>\n\
        <pdfaid:conformance>B</pdfaid:conformance>\n\
       </rdf:Description>\n\
      </rdf:RDF>\n\
     </x:xmpmeta>\n\
     <?xpacket end=\"w\"?>\n"
        .to_string()
}

/// The minimal PDF/A-2b conformance pass (design D4). Returns the written bytes and the list
/// of forbidden entries that were dropped.
pub fn conform_in_bytes(bytes: &[u8]) -> Result<(Vec<u8>, Vec<String>), AppError> {
    let mut document = Document::load_mem(bytes)
        .map_err(|error| AppError::Other(format!("could not read PDF: {error}")))?;
    let mut dropped = Vec::new();

    if document.trailer.get(b"Encrypt").is_ok() {
        document.trailer.remove(b"Encrypt");
        document.encryption_state = None;
        dropped.push("encryption".to_string());
    }
    if strip_javascript(&mut document) {
        dropped.push("JavaScript".to_string());
    }
    if strip_embedded_files(&mut document) {
        dropped.push("embedded files".to_string());
    }
    if strip_need_appearances(&mut document) {
        dropped.push("/NeedAppearances".to_string());
    }

    let catalog_id = catalog_id(&document)
        .ok_or_else(|| AppError::Other("PDF has no document catalog".to_string()))?;

    let xmp = build_xmp();
    let metadata_id = document.add_object(Stream::new(
        dictionary! { "Type" => "Metadata", "Subtype" => "XML" },
        xmp.into_bytes(),
    ));
    if let Ok(Object::Dictionary(catalog)) = document.get_object_mut(catalog_id) {
        catalog.set("Metadata", Object::Reference(metadata_id));
    }

    if !has_output_intent(&document) {
        let intent_id = document.add_object(dictionary! {
            "Type" => "OutputIntent",
            "S" => "GTS_PDFA1",
            "OutputConditionIdentifier" => Object::string_literal("sRGB"),
            "Info" => Object::string_literal("sRGB IEC61966-2.1"),
            "RegistryName" => Object::string_literal("http://www.color.org"),
        });
        if let Ok(Object::Dictionary(catalog)) = document.get_object_mut(catalog_id) {
            catalog.set(
                "OutputIntents",
                Object::Array(vec![Object::Reference(intent_id)]),
            );
        }
    }

    let has_id = document
        .trailer
        .get(b"ID")
        .ok()
        .and_then(|value| value.as_array().ok())
        .map(|array| array.len() == 2)
        .unwrap_or(false);
    if !has_id {
        use sha2::{Digest, Sha256};
        let digest = Sha256::digest(bytes);
        let id = hex::encode(&digest[..16]);
        document.trailer.set(
            "ID",
            Object::Array(vec![
                Object::string_literal(id.clone()),
                Object::string_literal(id),
            ]),
        );
    }

    crate::editor::object_gc::sweep_unreachable(&mut document)?;
    document.renumber_objects();
    let mut out = Vec::new();
    document
        .save_to(&mut out)
        .map_err(|error| AppError::Other(format!("could not write PDF: {error}")))?;
    Ok((out, dropped))
}

/// Conforms `source` into a new sibling copy at `target` and leaves the source untouched.
pub fn conform_to<F>(source: &Path, target: &Path, exists: F) -> Result<PdfaOutcome, AppError>
where
    F: Fn(&Path) -> bool,
{
    let source_bytes = std::fs::read(source)
        .map_err(|error| AppError::Other(format!("could not read PDF: {error}")))?;
    let (conformed, dropped) = conform_in_bytes(&source_bytes)?;
    let final_path = if exists(target) {
        crate::editor::save::next_edited_path(target, exists)?
    } else {
        target.to_path_buf()
    };
    crate::editor::save::write_atomically(&final_path, &conformed)?;
    let written = std::fs::read(&final_path).map_err(|error| {
        AppError::Other(format!("could not read {}: {error}", final_path.display()))
    })?;
    Ok(PdfaOutcome {
        path: final_path.to_string_lossy().to_string(),
        standard: STANDARD.to_string(),
        dropped,
        check: check_in_bytes(&written)?,
    })
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// Builds the self-contained HTML report (design D6). No scripts, no network.
pub fn build_report_html(check: &PdfaCheck, document_name: &str, generated_at: i64) -> String {
    let date = crate::editor::signature::report::format_timestamp(generated_at);
    let mut html = String::new();
    html.push_str("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n");
    html.push_str(&format!(
        "<title>PDF/A-2b standards check report — {}</title>\n",
        escape_html(document_name)
    ));
    html.push_str(
        "<style>body{font-family:system-ui,sans-serif;margin:2rem;line-height:1.5}\
         h1{font-size:1.5rem}h2{font-size:1.15rem;margin-top:1.5rem}\
         .code{font-family:ui-monospace,monospace;font-weight:600}ul{padding-left:1.25rem}</style>\n",
    );
    html.push_str("</head>\n<body>\n");
    html.push_str("<h1>PDF/A-2b standards check report</h1>\n");
    html.push_str(&format!(
        "<p>Document: {}</p>\n",
        escape_html(document_name)
    ));
    html.push_str(&format!("<p>Generated: {}</p>\n", escape_html(&date)));
    html.push_str(&format!("<p>{LIMITS_SENTENCE}</p>\n"));
    html.push_str("<h2>Findings</h2>\n");
    if check.findings.is_empty() {
        html.push_str("<p>No findings from DocuPro's checks.</p>\n");
    } else {
        html.push_str("<ul>\n");
        for finding in &check.findings {
            html.push_str(&format!(
                "<li><span class=\"code\">{}</span> <strong>{}</strong> — {}</li>\n",
                escape_html(&finding.code),
                escape_html(&finding.object),
                escape_html(&finding.message),
            ));
        }
        html.push_str("</ul>\n");
    }
    html.push_str("<h2>Not checked</h2>\n<ul>\n");
    for item in &check.not_checked {
        html.push_str(&format!(
            "<li><span class=\"code\">{}</span> Not checked: {}</li>\n",
            escape_html(&item.code),
            escape_html(&item.message),
        ));
    }
    html.push_str("</ul>\n");
    html.push_str(
        "<p>This report lists DocuPro's own checks. It does not certify the document as \
         PDF/A and makes no PDF/A or PDF/UA claim.</p>\n",
    );
    html.push_str("</body>\n</html>\n");
    html
}

/// The path a PDF/A report takes beside its document, without overwriting one already there.
pub fn report_path_beside<F>(document_path: &Path, exists: F) -> PathBuf
where
    F: Fn(&Path) -> bool,
{
    let stem = document_path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("document");
    let parent = document_path.parent().unwrap_or_else(|| Path::new("."));
    let base = format!("{stem} PDFA report");
    let mut candidate = parent.join(format!("{base}.html"));
    let mut copy = 2usize;
    while exists(&candidate) {
        candidate = parent.join(format!("{base} ({copy}).html"));
        copy += 1;
    }
    candidate
}

/// Writes the PDF/A-2b report as a self-contained HTML file beside the document.
pub fn export_report_to<F>(
    document_path: &Path,
    generated_at: i64,
    exists: F,
) -> Result<PdfaReportOutcome, AppError>
where
    F: Fn(&Path) -> bool,
{
    let bytes = std::fs::read(document_path)
        .map_err(|error| AppError::Other(format!("could not read PDF: {error}")))?;
    let check = check_in_bytes(&bytes)?;
    let name = document_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("document")
        .to_string();
    let html = build_report_html(&check, &name, generated_at);
    let path = report_path_beside(document_path, exists);
    crate::editor::save::write_atomically(&path, html.as_bytes())?;
    Ok(PdfaReportOutcome {
        path: path.to_string_lossy().to_string(),
    })
}

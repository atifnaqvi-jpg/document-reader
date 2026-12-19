//! Local signing-ceremony state (P3.9.2).
//!
//! A signing ceremony is a workflow state per document, not a property of the PDF:
//! `unsigned -> partially-signed -> sealed` (or `rejected`). It lives in SQLite beside the
//! document so closing and reopening the app resumes a ceremony mid-way, and rejecting a
//! ceremony records the decision without touching the file — a rejected ceremony is a state, not
//! a lost file.
//!
//! Nothing secret is stored here. The PFX path and the store certificate's DER identify *which*
//! identity was chosen; the PFX password is asked for again at seal time and is never written to
//! disk (T10).

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::db::audit::{self, AuditStep};
use crate::db::signature_field;
use crate::model::AppError;

/// The four states a signing ceremony can be in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CeremonyState {
    Unsigned,
    PartiallySigned,
    Sealed,
    Rejected,
}

impl CeremonyState {
    /// The stored and serialised name. Deliberately spelled out rather than derived: this is a
    /// storage format and crosses the IPC boundary, so a variant rename must not silently change
    /// what older rows mean.
    pub fn code(self) -> &'static str {
        match self {
            CeremonyState::Unsigned => "unsigned",
            CeremonyState::PartiallySigned => "partially-signed",
            CeremonyState::Sealed => "sealed",
            CeremonyState::Rejected => "rejected",
        }
    }

    pub fn parse(value: &str) -> Result<Self, AppError> {
        match value {
            "unsigned" => Ok(CeremonyState::Unsigned),
            "partially-signed" => Ok(CeremonyState::PartiallySigned),
            "sealed" => Ok(CeremonyState::Sealed),
            "rejected" => Ok(CeremonyState::Rejected),
            other => Err(AppError::Other(format!(
                "stored signing ceremony state `{other}` is not one of the four known states"
            ))),
        }
    }
}

/// The draft a ceremony carries between openings, without any secret.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CeremonyDraft {
    pub pfx_path: Option<String>,
    pub store_certificate_der_hex: Option<String>,
    pub certification_level: Option<i64>,
    pub reason: Option<String>,
    pub location: Option<String>,
}

/// The full persisted ceremony row as the UI reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SigningCeremony {
    pub document_id: String,
    pub state: CeremonyState,
    pub pfx_path: Option<String>,
    pub store_certificate_der_hex: Option<String>,
    pub certification_level: Option<i64>,
    pub reason: Option<String>,
    pub location: Option<String>,
    pub signed_path: Option<String>,
    pub last_failure: Option<String>,
    pub updated_at: i64,
}

impl SigningCeremony {
    fn unsigned(document_id: &str) -> Self {
        Self {
            document_id: document_id.to_string(),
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
}

/// Read a document's ceremony, or the unsigned default when it has never had one.
pub fn get(connection: &Connection, document_id: &str) -> Result<SigningCeremony, AppError> {
    let row = connection
        .query_row(
            "SELECT document_id, state, pfx_path, store_certificate_der_hex,
                    certification_level, reason, location, signed_path, last_failure, updated_at
               FROM SigningCeremony WHERE document_id = ?1",
            params![document_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, Option<i64>>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, Option<String>>(6)?,
                    row.get::<_, Option<String>>(7)?,
                    row.get::<_, Option<String>>(8)?,
                    row.get::<_, i64>(9)?,
                ))
            },
        )
        .optional()?;

    let Some((
        document_id,
        state,
        pfx_path,
        store_certificate_der_hex,
        certification_level,
        reason,
        location,
        signed_path,
        last_failure,
        updated_at,
    )) = row
    else {
        return Ok(SigningCeremony::unsigned(document_id));
    };

    Ok(SigningCeremony {
        document_id,
        state: CeremonyState::parse(&state)?,
        pfx_path,
        store_certificate_der_hex,
        certification_level,
        reason,
        location,
        signed_path,
        last_failure,
        updated_at,
    })
}

/// Begin or update a ceremony, persisting the draft without touching the document.
///
/// Allowed from every state: `unsigned` starts a ceremony, `rejected` starts a fresh attempt
/// after a refusal, and `sealed` starts another ceremony over a document that already carries a
/// signature. The previous signed path is cleared because the new ceremony has not sealed yet.
pub fn begin(
    connection: &Connection,
    document_id: &str,
    draft: CeremonyDraft,
    now: i64,
) -> Result<SigningCeremony, AppError> {
    if let Some(level) = draft.certification_level {
        if !(1..=3).contains(&level) {
            return Err(AppError::Other(format!(
                "certification level {level} is not defined; the levels are 1 (no changes), \
                 2 (form filling and signatures) and 3 (annotations as well)"
            )));
        }
    }

    let reason = normalise(draft.reason);
    let location = normalise(draft.location);
    let previous = get(connection, document_id)?;
    let previous_identity = identity_key(
        previous.pfx_path.as_deref(),
        previous.store_certificate_der_hex.as_deref(),
    );
    let new_identity = identity_key(
        draft.pfx_path.as_deref(),
        draft.store_certificate_der_hex.as_deref(),
    );
    // A draft edit while partially signed must not erase why the last attempt stopped; a fresh
    // attempt after sealing or rejecting starts clean.
    let carried_failure = match previous.state {
        CeremonyState::PartiallySigned => previous.last_failure.clone(),
        _ => None,
    };

    connection.execute(
        "INSERT INTO SigningCeremony
            (document_id, state, pfx_path, store_certificate_der_hex, certification_level,
             reason, location, signed_path, last_failure, updated_at)
         VALUES (?1, 'partially-signed', ?2, ?3, ?4, ?5, ?6, NULL, ?7, ?8)
         ON CONFLICT(document_id) DO UPDATE SET
            state = excluded.state,
            pfx_path = excluded.pfx_path,
            store_certificate_der_hex = excluded.store_certificate_der_hex,
            certification_level = excluded.certification_level,
            reason = excluded.reason,
            location = excluded.location,
            signed_path = NULL,
            last_failure = excluded.last_failure,
            updated_at = excluded.updated_at",
        params![
            document_id,
            draft.pfx_path,
            draft.store_certificate_der_hex,
            draft.certification_level,
            reason,
            location,
            carried_failure,
            now,
        ],
    )?;

    if previous.state != CeremonyState::PartiallySigned {
        audit::append(connection, document_id, AuditStep::Opened, None, now)?;
    }
    if new_identity.is_some() && new_identity != previous_identity {
        let detail = new_identity.as_deref().map(identity_detail);
        audit::append(
            connection,
            document_id,
            AuditStep::IdentityChosen,
            detail,
            now,
        )?;
    }
    if draft.certification_level != previous.certification_level
        && (draft.certification_level.is_some() || previous.certification_level.is_some())
    {
        let detail = match draft.certification_level {
            Some(level) => format!("certification P={level}"),
            None => "approval signature".to_string(),
        };
        audit::append(
            connection,
            document_id,
            AuditStep::LevelChosen,
            Some(detail),
            now,
        )?;
    }

    get(connection, document_id)
}

/// Record that the confirm-seal step wrote a signed copy.
pub fn seal(
    connection: &Connection,
    document_id: &str,
    signed_path: &str,
    now: i64,
) -> Result<SigningCeremony, AppError> {
    connection.execute(
        "INSERT INTO SigningCeremony (document_id, state, signed_path, last_failure, updated_at)
         VALUES (?1, 'sealed', ?2, NULL, ?3)
         ON CONFLICT(document_id) DO UPDATE SET
            state = excluded.state,
            signed_path = excluded.signed_path,
            last_failure = NULL,
            updated_at = excluded.updated_at",
        params![document_id, signed_path, now],
    )?;
    // Multi-signer routing is out of scope for v1, so the ceremony's sealed signature fills the
    // document's signature fields. Rejecting does not: it never reaches this point.
    signature_field::mark_all_signed(connection, document_id, now)?;
    audit::append(
        connection,
        document_id,
        AuditStep::Signed,
        Some(signed_path.to_string()),
        now,
    )?;
    get(connection, document_id)
}

/// Record a rejection without touching the document file.
pub fn reject(
    connection: &Connection,
    document_id: &str,
    now: i64,
) -> Result<SigningCeremony, AppError> {
    let current = get(connection, document_id)?;
    if current.state == CeremonyState::Sealed {
        return Err(AppError::Other(
            "a sealed signing ceremony cannot be rejected; the signed copy is already written"
                .to_string(),
        ));
    }
    connection.execute(
        "INSERT INTO SigningCeremony (document_id, state, last_failure, updated_at)
         VALUES (?1, 'rejected', NULL, ?2)
         ON CONFLICT(document_id) DO UPDATE SET
            state = excluded.state,
            last_failure = NULL,
            updated_at = excluded.updated_at",
        params![document_id, now],
    )?;
    audit::append(connection, document_id, AuditStep::Rejected, None, now)?;
    get(connection, document_id)
}

/// Record that a signing attempt stopped halfway without sealing (P3.9.6).
///
/// The ceremony stays `partially-signed` (or keeps a sealed/rejected state it already had), the
/// non-secret reason is persisted for the panel and the report, and the append-only audit trail
/// gets a `failed` row. A failed attempt never marks a signature field signed.
pub fn record_failure(
    connection: &Connection,
    document_id: &str,
    reason: &str,
    now: i64,
) -> Result<SigningCeremony, AppError> {
    let current = get(connection, document_id)?;
    let detail = normalise(Some(reason.to_string()))
        .unwrap_or_else(|| "signing did not complete".to_string());
    let state = match current.state {
        CeremonyState::Unsigned | CeremonyState::PartiallySigned => CeremonyState::PartiallySigned,
        CeremonyState::Sealed => CeremonyState::Sealed,
        CeremonyState::Rejected => CeremonyState::Rejected,
    };
    connection.execute(
        "INSERT INTO SigningCeremony (document_id, state, last_failure, updated_at)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(document_id) DO UPDATE SET
            state = excluded.state,
            last_failure = excluded.last_failure,
            updated_at = excluded.updated_at",
        params![document_id, state.code(), detail.as_str(), now],
    )?;
    audit::append(
        connection,
        document_id,
        AuditStep::Failed,
        Some(detail),
        now,
    )?;
    get(connection, document_id)
}

/// Record a verification verdict as a ceremony step.
///
/// The badge re-reads on every mount and after each save, so the same verdict read again is not
/// a new step. Only a verdict that differs from the last recorded verification is appended, and
/// it returns whether a row was appended.
pub fn record_verification(
    connection: &Connection,
    document_id: &str,
    verdict: &str,
    now: i64,
) -> Result<bool, AppError> {
    let last: Option<Option<String>> = connection
        .query_row(
            "SELECT detail FROM CeremonyAudit
              WHERE document_id = ?1 AND step = ?2
              ORDER BY id DESC LIMIT 1",
            params![document_id, AuditStep::Verified.code()],
            |row| row.get::<_, Option<String>>(0),
        )
        .optional()?;
    if last.flatten().as_deref() == Some(verdict) {
        return Ok(false);
    }
    audit::append(
        connection,
        document_id,
        AuditStep::Verified,
        Some(verdict.to_string()),
        now,
    )?;
    Ok(true)
}

/// The non-secret identity key used to detect whether the chosen identity changed.
fn identity_key(pfx_path: Option<&str>, store_certificate_der_hex: Option<&str>) -> Option<String> {
    match (store_certificate_der_hex, pfx_path) {
        (Some(der), _) => Some(format!("store:{der}")),
        (None, Some(path)) => Some(format!("pkcs12:{path}")),
        (None, None) => None,
    }
}

/// A readable label for an identity key, without any secret and without a full DER dump.
fn identity_detail(key: &str) -> String {
    if let Some(der) = key.strip_prefix("store:") {
        let prefix: String = der.chars().take(16).collect();
        format!("Windows certificate store {prefix}")
    } else if let Some(path) = key.strip_prefix("pkcs12:") {
        format!("PKCS#12 {path}")
    } else {
        key.to_string()
    }
}

/// Blank text is absence, not a value stored as spaces.
fn normalise(value: Option<String>) -> Option<String> {
    value
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
}

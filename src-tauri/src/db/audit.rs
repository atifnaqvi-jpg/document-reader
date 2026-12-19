//! The local signing-ceremony audit trail (P3.9.3).
//!
//! Each ceremony step is appended as its own row with the time it happened. The trail is local,
//! not an in-PDF audit, and survives closing and reopening the library database. The schema's
//! `CeremonyAudit` triggers refuse UPDATE and DELETE, so append-only is enforced by SQLite rather
//! than by this module merely not offering those operations.
//!
//! Nothing secret is stored here: the detail is a non-secret identity label, the level, the signed
//! output path or a verification verdict, never a password or private key.

use rusqlite::{params, Connection};
use serde::Serialize;

use crate::model::AppError;

/// One step a signing ceremony can record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum AuditStep {
    Opened,
    IdentityChosen,
    LevelChosen,
    Signed,
    Verified,
    Rejected,
    Failed,
}

impl AuditStep {
    /// The stored and serialised name, spelled out so a variant rename cannot silently change
    /// what older rows mean.
    pub fn code(self) -> &'static str {
        match self {
            AuditStep::Opened => "opened",
            AuditStep::IdentityChosen => "identity-chosen",
            AuditStep::LevelChosen => "level-chosen",
            AuditStep::Signed => "signed",
            AuditStep::Verified => "verified",
            AuditStep::Rejected => "rejected",
            AuditStep::Failed => "failed",
        }
    }

    pub fn parse(value: &str) -> Result<Self, AppError> {
        match value {
            "opened" => Ok(AuditStep::Opened),
            "identity-chosen" => Ok(AuditStep::IdentityChosen),
            "level-chosen" => Ok(AuditStep::LevelChosen),
            "signed" => Ok(AuditStep::Signed),
            "verified" => Ok(AuditStep::Verified),
            "rejected" => Ok(AuditStep::Rejected),
            "failed" => Ok(AuditStep::Failed),
            other => Err(AppError::Other(format!(
                "stored signing audit step `{other}` is not one of the known steps"
            ))),
        }
    }
}

/// One appended audit row as a reader sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditEntry {
    pub id: i64,
    pub document_id: String,
    pub step: AuditStep,
    pub detail: Option<String>,
    pub at: i64,
}

/// Append one ceremony step. There is deliberately no update or delete counterpart.
pub fn append(
    connection: &Connection,
    document_id: &str,
    step: AuditStep,
    detail: Option<String>,
    at: i64,
) -> Result<AuditEntry, AppError> {
    connection.execute(
        "INSERT INTO CeremonyAudit (document_id, step, detail, at) VALUES (?1, ?2, ?3, ?4)",
        params![document_id, step.code(), detail, at],
    )?;
    Ok(AuditEntry {
        id: connection.last_insert_rowid(),
        document_id: document_id.to_string(),
        step,
        detail,
        at,
    })
}

/// Every step for a document, in the order it was appended.
pub fn list(connection: &Connection, document_id: &str) -> Result<Vec<AuditEntry>, AppError> {
    let mut statement = connection.prepare(
        "SELECT id, document_id, step, detail, at
           FROM CeremonyAudit
          WHERE document_id = ?1
          ORDER BY id ASC",
    )?;
    let rows = statement.query_map(params![document_id], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, i64>(4)?,
        ))
    })?;
    let mut entries = Vec::new();
    for row in rows {
        let (id, document_id, step, detail, at) = row?;
        entries.push(AuditEntry {
            id,
            document_id,
            step: AuditStep::parse(&step)?,
            detail,
            at,
        });
    }
    Ok(entries)
}

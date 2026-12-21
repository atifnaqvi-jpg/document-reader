//! Signature fields: an owner and a state per field (P3.9.5).
//!
//! Before this row a signature was only a blob on a page. A field belongs to a named signer and
//! starts unsigned; sealing the document's ceremony fills the documents' fields, moving them to
//! signed. The rows live in SQLite beside the ceremony so they survive closing the app.

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::model::AppError;

/// The two states a signature field can be in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum FieldState {
    Unsigned,
    Signed,
}

impl FieldState {
    /// The stored and serialised name, spelled out so a variant rename cannot silently change
    /// what older rows mean.
    pub fn code(self) -> &'static str {
        match self {
            FieldState::Unsigned => "unsigned",
            FieldState::Signed => "signed",
        }
    }

    pub fn parse(value: &str) -> Result<Self, AppError> {
        match value {
            "unsigned" => Ok(FieldState::Unsigned),
            "signed" => Ok(FieldState::Signed),
            other => Err(AppError::Other(format!(
                "stored signature field state `{other}` is not one of the known states"
            ))),
        }
    }
}

/// One signature field as the UI reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignatureField {
    pub id: String,
    pub document_id: String,
    pub owner: String,
    pub state: FieldState,
    pub created_at: i64,
    pub signed_at: Option<i64>,
}

/// Add a signature field owned by `owner`, initially unsigned.
pub fn add(
    connection: &Connection,
    document_id: &str,
    owner: &str,
    now: i64,
) -> Result<SignatureField, AppError> {
    let owner = owner.trim();
    if owner.is_empty() {
        return Err(AppError::Other(
            "a signature field needs an owner: name the signer it belongs to".to_string(),
        ));
    }
    let exists: Option<String> = connection
        .query_row(
            "SELECT id FROM Document WHERE id = ?1",
            params![document_id],
            |row| row.get(0),
        )
        .optional()?;
    if exists.is_none() {
        return Err(AppError::Other("document not found".to_string()));
    }

    let field = SignatureField {
        id: uuid::Uuid::new_v4().to_string(),
        document_id: document_id.to_string(),
        owner: owner.to_string(),
        state: FieldState::Unsigned,
        created_at: now,
        signed_at: None,
    };
    connection.execute(
        "INSERT INTO SignatureField (id, document_id, owner, state, created_at, signed_at)
         VALUES (?1, ?2, ?3, ?4, ?5, NULL)",
        params![
            field.id,
            field.document_id,
            field.owner,
            field.state.code(),
            field.created_at
        ],
    )?;
    Ok(field)
}

/// Every signature field of a document, in the order they were added.
pub fn list(connection: &Connection, document_id: &str) -> Result<Vec<SignatureField>, AppError> {
    let mut statement = connection.prepare(
        "SELECT id, document_id, owner, state, created_at, signed_at
           FROM SignatureField
          WHERE document_id = ?1
          ORDER BY created_at ASC, rowid ASC",
    )?;
    let rows = statement.query_map(params![document_id], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, i64>(4)?,
            row.get::<_, Option<i64>>(5)?,
        ))
    })?;
    let mut fields = Vec::new();
    for row in rows {
        let (id, document_id, owner, state, created_at, signed_at) = row?;
        fields.push(SignatureField {
            id,
            document_id,
            owner,
            state: FieldState::parse(&state)?,
            created_at,
            signed_at,
        });
    }
    Ok(fields)
}

/// Copy every signature field of `from_document` onto `to_document` (P3.9.2 signed copy).
///
/// The signed copy is a new file with its own document id; the fields the user added to the
/// original must read the same on the copy -- an owner and a state, and for a sealed ceremony
/// that state is `signed`. New ids are minted so the copy owns its rows; `created_at` and
/// `signed_at` are carried so the timestamps do not move. Returns how many fields were copied.
pub fn copy_to_document(
    connection: &Connection,
    from_document: &str,
    to_document: &str,
) -> Result<usize, AppError> {
    let fields = list(connection, from_document)?;
    let mut copied = 0;
    for field in fields {
        connection.execute(
            "INSERT INTO SignatureField (id, document_id, owner, state, created_at, signed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                uuid::Uuid::new_v4().to_string(),
                to_document,
                field.owner,
                field.state.code(),
                field.created_at,
                field.signed_at
            ],
        )?;
        copied += 1;
    }
    Ok(copied)
}

/// Mark every unsigned field of a document signed after its ceremony seals.
///
/// Returns how many fields changed. Already-signed fields keep the timestamp of their first
/// signing so a second ceremony over the same document does not rewrite history.
pub fn mark_all_signed(
    connection: &Connection,
    document_id: &str,
    now: i64,
) -> Result<usize, AppError> {
    let changed = connection.execute(
        "UPDATE SignatureField
            SET state = ?1, signed_at = ?2
          WHERE document_id = ?3 AND state = ?4",
        params![
            FieldState::Signed.code(),
            now,
            document_id,
            FieldState::Unsigned.code()
        ],
    )?;
    Ok(changed)
}

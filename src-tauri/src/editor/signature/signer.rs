//! The signing-transport seam (P3.9.1).
//!
//! Before this module, the CMS builder and the save path took an `ImportedIdentity`, so the only
//! thing that could sign a document was a PKCS#12 file parsed in this process. The Windows
//! certificate store could be *listed*, but a store-held key could not sign: the key never leaves
//! the OS, so there is no `key_der` to hand the in-process signer.
//!
//! [`Signer`] is the seam the two transports meet at. It exposes the certificate chain (DER,
//! leaf first) and one primitive -- sign a message with RSASSA-PKCS1-v1_5 and SHA-256, returning
//! the raw signature bytes -- and `cms.rs` builds the same CMS structure around either
//! implementation. A store implementation hands the message (or its digest) to the OS and receives
//! only the signature back; the private key never leaves the store.
//!
//! The trait is deliberately narrow: the CMS construction, the PDF revision, the ordering of
//! `/ByteRange` and `/Contents`, and the verification after writing are all transport-independent
//! and live above this seam, so a P12 identity and a Windows-store identity cannot drift into
//! producing different documents.

use crate::model::AppError;

/// One private-key transport for document signing.
pub trait Signer {
    /// A human-readable label for error messages and diagnostics. Never secret.
    fn label(&self) -> &str;

    /// The certificate chain in DER, leaf first.
    ///
    /// Must be non-empty: `chain[0]` is the entity certificate whose issuer and serial identify
    /// the signer in the CMS `SignerInfo`.
    fn chain(&self) -> &[Vec<u8>];

    /// Sign `message` with RSASSA-PKCS1-v1_5 and SHA-256, returning the raw signature bytes.
    ///
    /// The message is hashed as part of the contract. Both transports can honour that without
    /// exporting a key: a PKCS#12 identity signs in process, and a Windows-store identity hashes
    /// the message and asks the OS to sign the digest with the store-held key.
    fn sign_rsa_sha256(&self, message: &[u8]) -> Result<Vec<u8>, AppError>;
}

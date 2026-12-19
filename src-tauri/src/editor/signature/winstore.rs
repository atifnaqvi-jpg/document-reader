//! Reading — and signing with — the Windows certificate store (P3.2 D-SG5, P3.9.1).
//!
//! The only module in the signing path that calls into Windows. It opens the user's `MY` store
//! read-only, copies each certificate's DER out along with whether the store holds a private key
//! for it, and (P3.9.1) signs with a store-held key through [`StoreSigner`]. Every judgement
//! about those certificates -- which can sign, what to display, what to do with one that will not
//! parse -- lives in `identity.rs`, where a Linux test can reach it.
//!
//! **The handle does not escape.** `with_user_store` takes a closure, mirroring
//! `PasswordStore::with_password`: the `HCERTSTORE` is opened and closed inside one call, so no
//! caller can hold a handle past the close or forget to close it. The alternative shape --
//! `open()` returning a guard type -- was rejected because a guard still moves through the app and
//! the closure makes the lifetime a local property that a reviewer can check in one screen. The
//! same rule holds for the signing key handle: it is acquired, used and released inside one
//! `with_certificate_context` call, and the store certificate's private key never crosses out of
//! the OS.
//!
//! **Nothing here is trusted.** A certificate read from the store is a certificate the user has
//! installed. Whether it is *trustworthy* is D-SG4's question, answered `unknown` until a local
//! trust store says otherwise; this module has no opinion and no way to express one.

use crate::model::AppError;

use super::identity;
use super::signer::Signer;

/// The `SubjectPublicKeyInfo` algorithm OID of an RSA key.
///
/// The CMS sealer in this build signs with RSA PKCS#1 v1.5 + SHA-256 and nothing else. A store
/// certificate with an ECDSA key is refused up front rather than failing inside the signer with a
/// padding error the user cannot act on.
const RSA_KEY_ALGORITHM_OID: &str = "1.2.840.113549.1.1.1";

/// A signing identity backed by a certificate in the current user's personal store (P3.9.1).
///
/// Construction reads the store once: it finds the certificate matching the DER the picker
/// listed, verifies the store holds a private key for it, and copies the chain DER out. The key
/// itself never leaves the store; each [`Signer::sign_rsa_sha256`] call acquires it by handle,
/// signs, and releases it within one closure.
pub struct StoreSigner {
    label: String,
    chain: Vec<Vec<u8>>,
}

impl StoreSigner {
    /// Build a signer for the store certificate whose DER is `certificate_der`.
    ///
    /// The DER is the exact bytes the picker returned; matching is byte-for-byte so a
    /// same-subject certificate cannot stand in for the chosen one.
    pub fn for_certificate_der(certificate_der: &[u8]) -> Result<Self, AppError> {
        let summary = identity::describe(certificate_der)?;
        if summary.key_algorithm != RSA_KEY_ALGORITHM_OID {
            return Err(AppError::SignatureBuildFailed(format!(
                "this build can only sign with RSA keys; the certificate's key algorithm is {}",
                summary.key_algorithm
            )));
        }
        let chain = chain_for_certificate(certificate_der)?;
        Ok(Self {
            label: summary.subject,
            chain,
        })
    }
}

impl Signer for StoreSigner {
    fn label(&self) -> &str {
        &self.label
    }

    fn chain(&self) -> &[Vec<u8>] {
        &self.chain
    }

    fn sign_rsa_sha256(&self, message: &[u8]) -> Result<Vec<u8>, AppError> {
        let der = self.chain.first().ok_or_else(|| {
            AppError::SignatureBuildFailed(
                "the signing identity carries no certificate".to_string(),
            )
        })?;
        sign_with_certificate(der, message)
    }
}

#[cfg(windows)]
fn chain_for_certificate(der: &[u8]) -> Result<Vec<Vec<u8>>, AppError> {
    windows_impl::chain_for_certificate(der)
}

#[cfg(not(windows))]
fn chain_for_certificate(_der: &[u8]) -> Result<Vec<Vec<u8>>, AppError> {
    Err(AppError::CertificateStoreUnavailable(
        "the Windows certificate store is not available on this platform".to_string(),
    ))
}

#[cfg(windows)]
fn sign_with_certificate(der: &[u8], message: &[u8]) -> Result<Vec<u8>, AppError> {
    windows_impl::sign_with_certificate(der, message)
}

#[cfg(not(windows))]
fn sign_with_certificate(_der: &[u8], _message: &[u8]) -> Result<Vec<u8>, AppError> {
    Err(AppError::CertificateStoreUnavailable(
        "the Windows certificate store is not available on this platform".to_string(),
    ))
}

#[cfg(windows)]
pub use windows_impl::{list_user_store, with_user_store};

/// The store could not be read on this platform.
///
/// Linux and macOS have no `MY` store in the Windows sense, and this build's shipping target is
/// Windows (D-SG5). Returning an empty list would be the silent skip this codebase forbids: it
/// would render as "you have no signing certificates", which is false, and the user would go
/// looking for a certificate they already have.
#[cfg(not(windows))]
pub fn with_user_store<T>(
    _f: impl FnOnce(&[super::identity::StoreEntry]) -> T,
) -> Result<T, crate::model::AppError> {
    Err(crate::model::AppError::CertificateStoreUnavailable(
        "the Windows certificate store is not available on this platform".to_string(),
    ))
}

/// Convenience wrapper: read the user's store and describe it.
#[cfg(not(windows))]
pub fn list_user_store() -> Result<super::identity::Listing, crate::model::AppError> {
    with_user_store(super::identity::listing_from)
}

#[cfg(windows)]
mod windows_impl {
    use sha2::{Digest, Sha256};
    use windows::core::{BOOL, PCWSTR};
    use windows::Win32::Security::Cryptography::{
        CertCloseStore, CertEnumCertificatesInStore, CertFreeCertificateChain,
        CertFreeCertificateContext, CertGetCertificateChain, CertGetCertificateContextProperty,
        CertOpenStore, CryptAcquireCertificatePrivateKey, CryptCreateHash, CryptDestroyHash,
        CryptHashData, CryptReleaseContext, CryptSignHashW, NCryptFreeObject, NCryptIsKeyHandle,
        NCryptSignHash, BCRYPT_PKCS1_PADDING_INFO, CALG_SHA_256,
        CERT_CHAIN_CACHE_ONLY_URL_RETRIEVAL, CERT_CHAIN_CONTEXT,
        CERT_CHAIN_DISABLE_AUTH_ROOT_AUTO_UPDATE, CERT_CHAIN_PARA, CERT_CONTEXT,
        CERT_KEY_CONTEXT_PROP_ID, CERT_KEY_PROV_INFO_PROP_ID, CERT_KEY_SPEC,
        CERT_NCRYPT_KEY_HANDLE_PROP_ID, CERT_OPEN_STORE_FLAGS, CERT_STORE_PROV_SYSTEM_W,
        CERT_STORE_READONLY_FLAG, CERT_SYSTEM_STORE_CURRENT_USER,
        CRYPT_ACQUIRE_PREFER_NCRYPT_KEY_FLAG, CRYPT_ACQUIRE_SILENT_FLAG, HCERTSTORE,
        HCRYPTPROV_OR_NCRYPT_KEY_HANDLE, NCRYPT_HANDLE, NCRYPT_KEY_HANDLE, NCRYPT_PAD_PKCS1_FLAG,
        X509_ASN_ENCODING,
    };

    use crate::model::AppError;

    use super::super::identity::{listing_from, Listing, StoreEntry};

    /// `L"My"` -- the current user's personal store, where imported signing certificates land.
    ///
    /// Encoded as UTF-16 by hand rather than via a helper so the constant is visible in the source
    /// and cannot drift with a library default.
    const MY_STORE: [u16; 3] = [b'M' as u16, b'y' as u16, 0];

    /// `L"SHA256"` -- the CNG algorithm id for PKCS#1 v1.5 signing with SHA-256.
    const SHA256_ALGORITHM: [u16; 7] = [
        b'S' as u16,
        b'H' as u16,
        b'A' as u16,
        b'2' as u16,
        b'5' as u16,
        b'6' as u16,
        0,
    ];

    /// Whether the store holds a private key for this certificate, by **either** mechanism.
    ///
    /// A certificate's key can be referenced through the legacy CryptoAPI provider
    /// (`CERT_KEY_PROV_INFO_PROP_ID`) or through a CNG key handle
    /// (`CERT_NCRYPT_KEY_HANDLE_PROP_ID`). Current Windows tooling writes the CNG form. Testing
    /// only the legacy property would report every modern signer as key-less and hide it from the
    /// picker -- a bug that no compile check and no render test can see.
    unsafe fn has_private_key(context: *const CERT_CONTEXT) -> bool {
        [
            CERT_KEY_PROV_INFO_PROP_ID,
            CERT_KEY_CONTEXT_PROP_ID,
            CERT_NCRYPT_KEY_HANDLE_PROP_ID,
        ]
        .into_iter()
        .any(|property| {
            let mut size: u32 = 0;
            // A zero-byte query is the documented way to ask "does this property exist": it
            // returns success and the required size without writing anything.
            CertGetCertificateContextProperty(context, property, None, &mut size).is_ok()
        })
    }

    /// Open the current user's personal store read-only.
    fn open_user_store() -> Result<HCERTSTORE, AppError> {
        unsafe {
            CertOpenStore(
                CERT_STORE_PROV_SYSTEM_W,
                X509_ASN_ENCODING,
                None,
                CERT_OPEN_STORE_FLAGS(CERT_STORE_READONLY_FLAG.0 | CERT_SYSTEM_STORE_CURRENT_USER),
                Some(MY_STORE.as_ptr() as *const core::ffi::c_void),
            )
        }
        .map_err(|error| {
            AppError::CertificateStoreUnavailable(format!(
                "the personal certificate store could not be opened: {error}"
            ))
        })
    }

    /// Run `f` over the raw entries of the current user's personal store.
    ///
    /// The store is opened read-only: this module never adds, deletes or modifies a certificate.
    /// Read-only is also a safety property worth stating -- a bug here cannot damage the user's
    /// store.
    pub fn with_user_store<T>(f: impl FnOnce(&[StoreEntry]) -> T) -> Result<T, AppError> {
        let store = open_user_store()?;

        // Every path out of this function must close the store. The collection runs to completion
        // before the close, rather than returning early from inside the loop, so there is exactly
        // one close and no branch can skip it.
        let entries = unsafe { collect_all(store) };
        // The close result is dropped on purpose: `CertCloseStore` frees the handle and reports
        // failure only for a handle that was already invalid, which the read above would have
        // caught. Reporting it would turn a successful listing into an error over state nobody can
        // act on, and `CERT_CLOSE_STORE_CHECK_FLAG` -- the flag that would make it informative --
        // cannot succeed here because the enumerated contexts share the store.
        let _ = unsafe { CertCloseStore(Some(store), 0) };

        Ok(f(entries.as_slice()))
    }

    /// Find one certificate by exact DER and run `f` on its context while the store is open.
    ///
    /// The context is freed and the store closed on every path, including a refusal from `f`.
    fn with_certificate_context<T>(
        der: &[u8],
        f: impl FnOnce(*const CERT_CONTEXT) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        let store = open_user_store()?;
        let mut found = None;

        unsafe {
            let mut context = CertEnumCertificatesInStore(store, None);
            while !context.is_null() {
                let certificate = &*context;
                let encoded = std::slice::from_raw_parts(
                    certificate.pbCertEncoded,
                    certificate.cbCertEncoded as usize,
                );
                if encoded == der {
                    let outcome = f(context);
                    let _ = CertFreeCertificateContext(Some(context));
                    found = Some(outcome);
                    break;
                }
                context = CertEnumCertificatesInStore(store, Some(context));
            }
        }

        let _ = unsafe { CertCloseStore(Some(store), 0) };
        found.unwrap_or_else(|| {
            Err(AppError::Other(format!(
                "the certificate {} is not in the current user's personal certificate store",
                hex::encode_upper(&der[..der.len().min(8)])
            )))
        })
    }

    /// Walk the store, copying out what is needed before the handle closes.
    ///
    /// `CertEnumCertificatesInStore` both advances and frees the previous context when it is given
    /// one, so the loop does not free contexts itself. Copying the DER inside the loop is what
    /// makes the result independent of the store's lifetime.
    unsafe fn collect_all(store: HCERTSTORE) -> Vec<StoreEntry> {
        let mut entries = Vec::new();
        let mut context = CertEnumCertificatesInStore(store, None);
        while !context.is_null() {
            let certificate = &*context;
            let der = std::slice::from_raw_parts(
                certificate.pbCertEncoded,
                certificate.cbCertEncoded as usize,
            )
            .to_vec();
            entries.push(StoreEntry {
                der,
                has_private_key: has_private_key(context),
            });
            context = CertEnumCertificatesInStore(store, Some(context));
        }
        entries
    }

    /// Read the user's store and describe it.
    pub fn list_user_store() -> Result<Listing, AppError> {
        with_user_store(listing_from)
    }

    /// Build and copy out the certificate chain for the store certificate `der`.
    ///
    /// Chain retrieval is restricted to cached/local data: this module may not reach the network
    /// (D-SG3), and `CERT_CHAIN_CACHE_ONLY_URL_RETRIEVAL` is what keeps Win32 from fetching an
    /// issuer from an AIA URL.
    pub fn chain_for_certificate(der: &[u8]) -> Result<Vec<Vec<u8>>, AppError> {
        with_certificate_context(der, |context| unsafe {
            if !has_private_key(context) {
                return Err(AppError::SignatureBuildFailed(
                    "the certificate has no private key in the current user's certificate store"
                        .to_string(),
                ));
            }

            let para = CERT_CHAIN_PARA {
                cbSize: std::mem::size_of::<CERT_CHAIN_PARA>() as u32,
                ..Default::default()
            };
            let mut chain: *mut CERT_CHAIN_CONTEXT = std::ptr::null_mut();
            CertGetCertificateChain(
                None,
                context,
                None,
                None,
                &para,
                CERT_CHAIN_CACHE_ONLY_URL_RETRIEVAL | CERT_CHAIN_DISABLE_AUTH_ROOT_AUTO_UPDATE,
                None,
                &mut chain,
            )
            .map_err(|error| {
                AppError::SignatureBuildFailed(format!(
                    "could not build a certificate chain for the signing certificate: {error}"
                ))
            })?;

            if chain.is_null() {
                return Err(AppError::SignatureBuildFailed(
                    "the certificate store returned no chain for the signing certificate"
                        .to_string(),
                ));
            }

            let mut certs = Vec::new();
            let chain_ref = &*chain;
            if chain_ref.cChain > 0 && !chain_ref.rgpChain.is_null() {
                let simple = &**chain_ref.rgpChain;
                if !simple.rgpElement.is_null() {
                    for index in 0..simple.cElement {
                        let element = *simple.rgpElement.add(index as usize);
                        if element.is_null() {
                            continue;
                        }
                        let cert_context = (*element).pCertContext;
                        if cert_context.is_null() {
                            continue;
                        }
                        let cert = &*cert_context;
                        certs.push(
                            std::slice::from_raw_parts(
                                cert.pbCertEncoded,
                                cert.cbCertEncoded as usize,
                            )
                            .to_vec(),
                        );
                    }
                }
            }
            CertFreeCertificateChain(chain);

            if certs.is_empty() {
                return Err(AppError::SignatureBuildFailed(
                    "the certificate store returned an empty chain for the signing certificate"
                        .to_string(),
                ));
            }
            // `cms.rs` takes `chain[0]` as the entity certificate; keep the picker's exact leaf
            // first even if the chain engine ordered or omitted it.
            if certs.first().map(Vec::as_slice) != Some(der) {
                certs.insert(0, der.to_vec());
            }
            Ok(certs)
        })
    }

    /// Sign `message` with the store-held private key matching `der`.
    ///
    /// The key handle is acquired, used and released inside the closure, so it never escapes.
    /// Both CNG and legacy CryptoAPI handles are supported; `CryptAcquireCertificatePrivateKey`
    /// chooses the mechanism that holds the key.
    pub fn sign_with_certificate(der: &[u8], message: &[u8]) -> Result<Vec<u8>, AppError> {
        with_certificate_context(der, |context| unsafe {
            let mut key = HCRYPTPROV_OR_NCRYPT_KEY_HANDLE(0);
            let mut key_spec = CERT_KEY_SPEC(0);
            let mut free = BOOL(0);
            CryptAcquireCertificatePrivateKey(
                context,
                CRYPT_ACQUIRE_SILENT_FLAG | CRYPT_ACQUIRE_PREFER_NCRYPT_KEY_FLAG,
                None,
                &mut key,
                Some(&mut key_spec),
                Some(&mut free),
            )
            .map_err(|error| {
                AppError::SignatureBuildFailed(format!(
                    "could not acquire the private key for the signing certificate: {error}"
                ))
            })?;

            let is_cng = NCryptIsKeyHandle(NCRYPT_KEY_HANDLE(key.0)).as_bool();
            let result = if is_cng {
                sign_cng(NCRYPT_KEY_HANDLE(key.0), message)
            } else {
                sign_capi(key.0, key_spec, message)
            };

            if free.as_bool() {
                if is_cng {
                    let _ = NCryptFreeObject(NCRYPT_HANDLE(key.0));
                } else {
                    let _ = CryptReleaseContext(key.0, 0);
                }
            }
            result
        })
    }

    /// CNG path: hash the message and ask the key provider to PKCS#1-pad/sign the digest.
    unsafe fn sign_cng(key: NCRYPT_KEY_HANDLE, message: &[u8]) -> Result<Vec<u8>, AppError> {
        let digest = Sha256::digest(message);
        let padding = BCRYPT_PKCS1_PADDING_INFO {
            pszAlgId: PCWSTR::from_raw(SHA256_ALGORITHM.as_ptr()),
        };
        let mut len = 0u32;
        NCryptSignHash(
            key,
            Some(&padding as *const _ as *const core::ffi::c_void),
            &digest,
            None,
            &mut len,
            NCRYPT_PAD_PKCS1_FLAG,
        )
        .map_err(|error| {
            AppError::SignatureBuildFailed(format!(
                "the certificate store key could not sign: {error}"
            ))
        })?;

        let mut signature = vec![0u8; len as usize];
        NCryptSignHash(
            key,
            Some(&padding as *const _ as *const core::ffi::c_void),
            &digest,
            Some(signature.as_mut_slice()),
            &mut len,
            NCRYPT_PAD_PKCS1_FLAG,
        )
        .map_err(|error| {
            AppError::SignatureBuildFailed(format!(
                "the certificate store key could not sign: {error}"
            ))
        })?;
        signature.truncate(len as usize);
        Ok(signature)
    }

    /// Legacy CryptoAPI path: hash into a provider hash object and call `CryptSignHash`.
    unsafe fn sign_capi(
        provider: usize,
        key_spec: CERT_KEY_SPEC,
        message: &[u8],
    ) -> Result<Vec<u8>, AppError> {
        let mut hash = 0usize;
        CryptCreateHash(provider, CALG_SHA_256, 0, 0, &mut hash).map_err(|error| {
            AppError::SignatureBuildFailed(format!(
                "the certificate store key could not create a hash: {error}"
            ))
        })?;

        let result = (|| {
            CryptHashData(hash, message, 0).map_err(|error| {
                AppError::SignatureBuildFailed(format!(
                    "the certificate store key could not hash the message: {error}"
                ))
            })?;
            let mut len = 0u32;
            CryptSignHashW(hash, key_spec.0, PCWSTR::null(), 0, None, &mut len).map_err(
                |error| {
                    AppError::SignatureBuildFailed(format!(
                        "the certificate store key could not sign: {error}"
                    ))
                },
            )?;
            let mut signature = vec![0u8; len as usize];
            CryptSignHashW(
                hash,
                key_spec.0,
                PCWSTR::null(),
                0,
                Some(signature.as_mut_ptr()),
                &mut len,
            )
            .map_err(|error| {
                AppError::SignatureBuildFailed(format!(
                    "the certificate store key could not sign: {error}"
                ))
            })?;
            signature.truncate(len as usize);
            // CryptoAPI returns RSA signatures little-endian; CMS/PKCS#1 carries them big-endian.
            signature.reverse();
            Ok(signature)
        })();

        let _ = CryptDestroyHash(hash);
        result
    }
}

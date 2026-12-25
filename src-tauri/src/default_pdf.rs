//! P3.11.6 — the default-PDF manager (design D7).
//!
//! Windows 10+ does not let an application rewrite the protected `.pdf\...\UserChoice` key; the
//! supported association flow is to register a per-user ProgID and its capabilities, then let the
//! user confirm the final choice in Windows Settings. [`registration_entries`] and
//! [`registration_removal`] are pure data so the Linux gate can inspect exactly which keys are
//! written and removed; the Windows executor applies that plan through `winreg`. The
//! [`DefaultPdfService`] seam also enforces that no call may touch the registry without an
//! explicit user confirmation.

use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::model::AppError;

/// The shell registration manifest names this same ProgID.
pub const PROG_ID: &str = "DocuPro.PDF";
pub const APPLICATION_NAME: &str = "DocuPro";

const PROG_KEY: &str = r"Software\Classes\DocuPro.PDF";
const OPEN_WITH_PROGIDS_KEY: &str = r"Software\Classes\.pdf\OpenWithProgids";
const CAPABILITIES_KEY: &str = r"Software\DocuPro\Capabilities";
const REGISTERED_APPLICATIONS_KEY: &str = r"Software\RegisteredApplications";
#[cfg(windows)]
const USER_CHOICE_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.pdf\UserChoice";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DefaultPdfStatus {
    pub supported: bool,
    pub registered: bool,
    pub is_default: bool,
}

/// One value the register flow writes. `value_name: None` is the key's default value (`""`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistryEntry {
    pub key: String,
    pub value_name: Option<String>,
    pub value: String,
}

impl RegistryEntry {
    fn new(key: &str, value_name: Option<&str>, value: impl Into<String>) -> Self {
        Self {
            key: key.to_string(),
            value_name: value_name.map(str::to_string),
            value: value.into(),
        }
    }
}

/// What the remove flow deletes. Only DocuPro-owned values and keys are listed: another
/// application's handler and Windows' own UserChoice are never touched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistrationRemoval {
    pub values: Vec<(String, String)>,
    pub keys: Vec<String>,
}

/// The per-user registration plan for `exe`, following the Windows association rules.
#[must_use]
pub fn registration_entries(exe: &Path) -> Vec<RegistryEntry> {
    let quoted = format!("\"{}\"", exe.display());
    vec![
        RegistryEntry::new(PROG_KEY, None, "DocuPro PDF Document"),
        RegistryEntry::new(
            &format!(r"{PROG_KEY}\DefaultIcon"),
            None,
            format!("{quoted},0"),
        ),
        RegistryEntry::new(
            &format!(r"{PROG_KEY}\shell\open\command"),
            None,
            format!("{quoted} \"%1\""),
        ),
        RegistryEntry::new(OPEN_WITH_PROGIDS_KEY, Some(PROG_ID), ""),
        RegistryEntry::new(CAPABILITIES_KEY, Some("ApplicationName"), APPLICATION_NAME),
        RegistryEntry::new(
            CAPABILITIES_KEY,
            Some("ApplicationDescription"),
            "DocuPro PDF reader and editor",
        ),
        RegistryEntry::new(CAPABILITIES_KEY, Some(r"FileAssociations\.pdf"), PROG_ID),
        RegistryEntry::new(
            REGISTERED_APPLICATIONS_KEY,
            Some(APPLICATION_NAME),
            CAPABILITIES_KEY,
        ),
    ]
}

#[must_use]
pub fn registration_removal() -> RegistrationRemoval {
    RegistrationRemoval {
        values: vec![
            (
                REGISTERED_APPLICATIONS_KEY.to_string(),
                APPLICATION_NAME.to_string(),
            ),
            (OPEN_WITH_PROGIDS_KEY.to_string(), PROG_ID.to_string()),
        ],
        keys: vec![
            PROG_KEY.to_string(),
            CAPABILITIES_KEY.to_string(),
            r"Software\DocuPro".to_string(),
        ],
    }
}

/// The OS registry seam. Tests provide a fake; the shipping implementation is `winreg` on
/// Windows and an explanatory refusal elsewhere.
pub trait DefaultPdfRegistry: Send + Sync {
    fn status(&self) -> Result<DefaultPdfStatus, AppError>;
    fn register(&self, exe: &Path) -> Result<(), AppError>;
    fn remove(&self) -> Result<(), AppError>;
}

pub struct DefaultPdfService {
    registry: Arc<dyn DefaultPdfRegistry>,
}

impl DefaultPdfService {
    pub fn new(registry: Arc<dyn DefaultPdfRegistry>) -> Self {
        Self { registry }
    }

    pub fn status(&self) -> Result<DefaultPdfStatus, AppError> {
        self.registry.status()
    }

    /// Registers DocuPro as a PDF handler. Refuses without `confirmed`: the OS change must be
    /// requested by the user, never made silently.
    pub fn register(&self, exe: &Path, confirmed: bool) -> Result<(), AppError> {
        if !confirmed {
            return Err(AppError::Other(
                "changing the default PDF handler requires explicit user confirmation".to_string(),
            ));
        }
        self.registry.register(exe)
    }

    /// Removes DocuPro's PDF handler registration. Refuses without `confirmed`.
    pub fn remove(&self, confirmed: bool) -> Result<(), AppError> {
        if !confirmed {
            return Err(AppError::Other(
                "changing the default PDF handler requires explicit user confirmation".to_string(),
            ));
        }
        self.registry.remove()
    }
}

/// A read-only probe for the current state, used by `status`. Kept here so the Windows executor
/// and the tests share one definition of what "default" means.
#[cfg(windows)]
fn read_status(hkcu: &winreg::RegKey) -> DefaultPdfStatus {
    let registered = hkcu
        .open_subkey(&format!(r"{PROG_KEY}\shell\open\command"))
        .ok()
        .and_then(|key| key.get_value::<String, _>("").ok())
        .is_some_and(|command| !command.trim().is_empty());
    let is_default = hkcu
        .open_subkey(USER_CHOICE_KEY)
        .ok()
        .and_then(|key| key.get_value::<String, _>("ProgId").ok())
        .is_some_and(|prog_id| prog_id.eq_ignore_ascii_case(PROG_ID));
    DefaultPdfStatus {
        supported: true,
        registered,
        is_default,
    }
}

#[cfg(windows)]
mod os_registry {
    use super::*;
    use std::io;
    use std::process::Command;

    use winreg::enums::{HKEY_CURRENT_USER, KEY_WRITE};
    use winreg::RegKey;

    pub struct OsDefaultPdfRegistry;

    fn is_not_found(error: &io::Error) -> bool {
        error.kind() == io::ErrorKind::NotFound
    }

    fn open_default_apps_settings() -> Result<(), AppError> {
        Command::new("explorer.exe")
            .arg("ms-settings:defaultapps")
            .spawn()
            .map(|_| ())
            .map_err(|error| {
                AppError::Other(format!(
                    "DocuPro registered its PDF handler, but could not open Windows Settings for \
                     you to confirm it: {error}"
                ))
            })
    }

    impl DefaultPdfRegistry for OsDefaultPdfRegistry {
        fn status(&self) -> Result<DefaultPdfStatus, AppError> {
            let hkcu = RegKey::predef(HKEY_CURRENT_USER);
            Ok(read_status(&hkcu))
        }

        fn register(&self, exe: &Path) -> Result<(), AppError> {
            let hkcu = RegKey::predef(HKEY_CURRENT_USER);
            for entry in registration_entries(exe) {
                let (key, _) = hkcu.create_subkey(&entry.key).map_err(|error| {
                    AppError::Other(format!(
                        "could not create the registry key {}: {error}",
                        entry.key
                    ))
                })?;
                let name = entry.value_name.as_deref().unwrap_or("");
                key.set_value(name, &entry.value).map_err(|error| {
                    AppError::Other(format!(
                        "could not write registry value {name:?} in {}: {error}",
                        entry.key
                    ))
                })?;
            }
            open_default_apps_settings()
        }

        fn remove(&self) -> Result<(), AppError> {
            let hkcu = RegKey::predef(HKEY_CURRENT_USER);
            let plan = registration_removal();
            for (key_path, value_name) in plan.values {
                let key = match hkcu.open_subkey_with_flags(&key_path, KEY_WRITE) {
                    Ok(key) => key,
                    Err(error) if is_not_found(&error) => continue,
                    Err(error) => {
                        return Err(AppError::Other(format!(
                            "could not open the registry key {key_path}: {error}"
                        )))
                    }
                };
                match key.delete_value(&value_name) {
                    Ok(()) => {}
                    Err(error) if is_not_found(&error) => {}
                    Err(error) => {
                        return Err(AppError::Other(format!(
                        "could not remove registry value {value_name:?} from {key_path}: {error}"
                    )))
                    }
                }
            }
            for key_path in plan.keys {
                match hkcu.delete_subkey_all(&key_path) {
                    Ok(()) => {}
                    Err(error) if is_not_found(&error) => {}
                    Err(error) => {
                        return Err(AppError::Other(format!(
                            "could not remove the registry key {key_path}: {error}"
                        )))
                    }
                }
            }
            Ok(())
        }
    }
}

#[cfg(windows)]
pub use os_registry::OsDefaultPdfRegistry;

#[cfg(not(windows))]
mod stub_registry {
    use super::*;

    pub struct OsDefaultPdfRegistry;

    const REFUSAL: &str =
        "default PDF registration uses Windows file associations and is not available on this platform";

    impl DefaultPdfRegistry for OsDefaultPdfRegistry {
        fn status(&self) -> Result<DefaultPdfStatus, AppError> {
            Ok(DefaultPdfStatus {
                supported: false,
                registered: false,
                is_default: false,
            })
        }

        fn register(&self, _exe: &Path) -> Result<(), AppError> {
            Err(AppError::Other(REFUSAL.to_string()))
        }

        fn remove(&self) -> Result<(), AppError> {
            Err(AppError::Other(REFUSAL.to_string()))
        }
    }
}

#[cfg(not(windows))]
pub use stub_registry::OsDefaultPdfRegistry;

//! P3.11.6 — the default-PDF manager.
//!
//! The Windows association rules are written per user under `HKCU\Software\Classes` and
//! `HKCU\Software\RegisteredApplications`, then the user confirms the final choice in Windows
//! Settings. The plan (`registration_entries` / `registration_removal`) is pure data so the
//! Linux gate can check exactly which keys the Windows executor writes, that the ProgID matches
//! the shell manifest, and that nothing touches the protected `UserChoice` key. The service is
//! driven through a fake registry, mirroring the speech-engine seam: an unconfirmed call must
//! never reach the registry, and a failure must be reported rather than swallowed.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use document_reader_lib::default_pdf::{
    registration_entries, registration_removal, DefaultPdfRegistry, DefaultPdfService,
    DefaultPdfStatus, PROG_ID,
};
use document_reader_lib::model::AppError;

#[derive(Default)]
struct FakeRegistry {
    status: Mutex<DefaultPdfStatus>,
    registered_with: Mutex<Vec<PathBuf>>,
    removes: AtomicUsize,
    fail_register: Mutex<Option<String>>,
    fail_remove: Mutex<Option<String>>,
}

impl FakeRegistry {
    fn registered(registered: bool) -> Self {
        Self {
            status: Mutex::new(DefaultPdfStatus {
                supported: true,
                registered,
                is_default: false,
            }),
            ..Self::default()
        }
    }
}

impl DefaultPdfRegistry for FakeRegistry {
    fn status(&self) -> Result<DefaultPdfStatus, AppError> {
        Ok(self.status.lock().expect("status lock").clone())
    }

    fn register(&self, exe: &Path) -> Result<(), AppError> {
        if let Some(message) = self.fail_register.lock().expect("failure lock").take() {
            return Err(AppError::Other(message));
        }
        self.registered_with
            .lock()
            .expect("registered lock")
            .push(exe.to_path_buf());
        self.status.lock().expect("status lock").registered = true;
        Ok(())
    }

    fn remove(&self) -> Result<(), AppError> {
        if let Some(message) = self.fail_remove.lock().expect("failure lock").take() {
            return Err(AppError::Other(message));
        }
        self.removes.fetch_add(1, Ordering::SeqCst);
        self.status.lock().expect("status lock").registered = false;
        Ok(())
    }
}

fn service(fake: Arc<FakeRegistry>) -> DefaultPdfService {
    let registry: Arc<dyn DefaultPdfRegistry> = fake;
    DefaultPdfService::new(registry)
}

#[test]
fn registration_entries_target_the_per_user_classes_and_registered_capabilities() {
    let exe = Path::new(r"C:\Program Files\DocuPro\DocuPro.exe");
    let entries = registration_entries(exe);

    let find = |key: &str, value_name: Option<&str>| {
        entries
            .iter()
            .find(|entry| entry.key == key && entry.value_name.as_deref() == value_name)
            .unwrap_or_else(|| {
                panic!("registration plan has no entry for {key:?} / {value_name:?}")
            })
    };

    assert_eq!(
        find(r"Software\Classes\DocuPro.PDF\shell\open\command", None).value,
        r#""C:\Program Files\DocuPro\DocuPro.exe" "%1""#
    );
    assert_eq!(
        find(r"Software\Classes\DocuPro.PDF\DefaultIcon", None).value,
        r#""C:\Program Files\DocuPro\DocuPro.exe",0"#
    );
    assert_eq!(
        find(r"Software\Classes\.pdf\OpenWithProgids", Some(PROG_ID)).value,
        ""
    );
    assert_eq!(
        find(r"Software\DocuPro\Capabilities", Some("ApplicationName")).value,
        "DocuPro"
    );
    assert_eq!(
        find(
            r"Software\DocuPro\Capabilities",
            Some(r"FileAssociations\.pdf")
        )
        .value,
        PROG_ID
    );
    assert_eq!(
        find(r"Software\RegisteredApplications", Some("DocuPro")).value,
        r"Software\DocuPro\Capabilities"
    );

    // Per-user, so a non-elevated install can register; and the protected association key is
    // never written directly -- Windows owns the UserChoice hash and accepts only the Settings
    // confirmation flow.
    for entry in &entries {
        assert!(
            entry.key.starts_with(r"Software\"),
            "registration must stay under HKCU\\Software, got {:?}",
            entry.key
        );
        assert!(
            !entry.key.contains("UserChoice"),
            "the plan must not write the protected UserChoice key: {:?}",
            entry.key
        );
        assert!(
            entry.key != r"Software\Classes\.pdf",
            "the plan must not set a bare .pdf default; Windows 10+ ignores it for UserChoice"
        );
    }

    // The ProgID is the one the shell registration manifest already names, so the two features
    // cannot drift apart.
    let manifest: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("resources/shell/registration-manifest.json"),
        )
        .expect("the shell manifest is readable"),
    )
    .expect("the shell manifest is JSON");
    assert_eq!(manifest["prog_id"].as_str(), Some(PROG_ID));
}

#[test]
fn registration_removal_touches_only_docupro_values_and_keys() {
    let removal = registration_removal();

    assert!(
        removal
            .values
            .iter()
            .any(|(key, value)| key == r"Software\RegisteredApplications" && value == "DocuPro"),
        "removal must drop DocuPro from RegisteredApplications"
    );
    assert!(
        removal.values.iter().any(
            |(key, value)| key == r"Software\Classes\.pdf\OpenWithProgids" && value == PROG_ID
        ),
        "removal must drop only DocuPro's OpenWithProgids value"
    );
    for key in [
        r"Software\Classes\DocuPro.PDF",
        r"Software\DocuPro\Capabilities",
    ] {
        assert!(
            removal.keys.iter().any(|candidate| candidate == key),
            "removal must delete the DocuPro-owned key {key}"
        );
    }
    for (key, value) in &removal.values {
        assert!(key.starts_with(r"Software\"));
        assert!(
            !key.contains("UserChoice"),
            "removal must never delete another app's or Windows' UserChoice"
        );
        assert!(
            value == "DocuPro" || value == PROG_ID,
            "removal must only delete values DocuPro owns, got {key:?} / {value:?}"
        );
    }
    for key in &removal.keys {
        assert!(
            key.contains("DocuPro"),
            "removal must only delete DocuPro-owned keys, got {key:?}"
        );
    }
}

#[test]
fn unconfirmed_register_or_remove_never_touches_the_registry() {
    let fake = Arc::new(FakeRegistry::registered(false));
    let service = service(Arc::clone(&fake));

    let error = service
        .register(Path::new("/opt/docupro"), false)
        .expect_err("an unconfirmed registration must be refused");
    assert!(
        error.to_string().to_lowercase().contains("confirm"),
        "{error}"
    );
    assert!(fake.registered_with.lock().expect("lock").is_empty());

    let error = service
        .remove(false)
        .expect_err("an unconfirmed removal must be refused");
    assert!(
        error.to_string().to_lowercase().contains("confirm"),
        "{error}"
    );
    assert_eq!(fake.removes.load(Ordering::SeqCst), 0);
}

#[test]
fn registering_hands_the_executable_to_the_registry_and_reports_the_registered_state() {
    let fake = Arc::new(FakeRegistry::registered(false));
    let service = service(Arc::clone(&fake));

    service
        .register(Path::new("/opt/docupro/DocuPro"), true)
        .expect("the fake registry accepts the registration");
    assert_eq!(
        fake.registered_with.lock().expect("lock").as_slice(),
        [PathBuf::from("/opt/docupro/DocuPro")]
    );
    assert!(service.status().expect("status").registered);
}

#[test]
fn removing_clears_the_registration_and_reports_it_gone() {
    let fake = Arc::new(FakeRegistry::registered(true));
    let service = service(Arc::clone(&fake));

    service.remove(true).expect("the fake registry removes");
    assert_eq!(fake.removes.load(Ordering::SeqCst), 1);
    assert!(!service.status().expect("status").registered);
}

#[test]
fn a_registry_failure_is_reported_not_swallowed() {
    let fake = Arc::new(FakeRegistry::registered(false));
    *fake.fail_register.lock().expect("lock") = Some("access is denied".to_string());
    *fake.fail_remove.lock().expect("lock") = Some("key is protected".to_string());
    let service = service(Arc::clone(&fake));

    let error = service
        .register(Path::new("/opt/docupro/DocuPro"), true)
        .expect_err("the registry failure must reach the caller");
    assert!(error.to_string().contains("access is denied"), "{error}");

    let error = service
        .remove(true)
        .expect_err("the removal failure must reach the caller");
    assert!(error.to_string().contains("key is protected"), "{error}");
}

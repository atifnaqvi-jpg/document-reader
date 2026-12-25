//! P3.11.5 — the OS shell preview/thumbnail handler registration.
//!
//! The shell extension is Windows-only, so this suite cannot load the DLL into Explorer. What it
//! can and must guard is the **registration contract**: the manifest that names the CLSIDs and
//! handler interfaces, the installer hook that writes exactly those registry values, the bundle
//! and build steps that produce and ship the package, and the handler source that reads the same
//! manifest. A manifest that disagrees with the hook or the build is a handler that registers
//! under an ID nothing implements -- or never reaches the installer at all.

use std::path::PathBuf;

use serde_json::Value;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("src-tauri has a parent")
        .to_path_buf()
}

fn read(relative: &str) -> String {
    let path = repo_root().join(relative);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

fn manifest_value() -> Value {
    let path = repo_root().join("src-tauri/resources/shell/registration-manifest.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    serde_json::from_str(&text)
        .unwrap_or_else(|e| panic!("{} is not valid JSON: {e}", path.display()))
}

/// Expected handler interfaces, by manifest kind.
const EXPECTED: [(&str, &str, &str, &str, &str); 2] = [
    (
        "thumbnail",
        "IThumbnailProvider",
        "e357fccd-a995-4576-b01f-234630154e96",
        "IInitializeWithStream",
        "b824b49d-22ac-4161-ac8a-9916e8fa3f7f",
    ),
    (
        "preview",
        "IPreviewHandler",
        "8895b1c6-b41f-4c1c-a562-0d564250836f",
        "IInitializeWithFile",
        "b7d14566-0509-4cce-a71f-0a554233bd9b",
    ),
];

fn is_guid(text: &str) -> bool {
    let hex = text.trim_matches(['{', '}']);
    if hex.len() != 36 {
        return false;
    }
    for (i, c) in hex.chars().enumerate() {
        match i {
            8 | 13 | 18 | 23 => {
                if c != '-' {
                    return false;
                }
            }
            _ => {
                if !c.is_ascii_hexdigit() {
                    return false;
                }
            }
        }
    }
    true
}

/// Validate the parsed manifest. Kept as a function so the parser test below can feed it a
/// defective sample and prove it refuses rather than silently accepting a shape it does not read.
fn validate_manifest(value: &Value) -> Result<(), String> {
    if value["schema"] != 1 {
        return Err("schema must be 1".into());
    }
    if value["product"] != "DocuPro" {
        return Err("product must be DocuPro".into());
    }
    if value["handler_dll"] != "docupro_shell.dll" {
        return Err("handler_dll must be docupro_shell.dll".into());
    }
    if value["extension"] != ".pdf" {
        return Err("extension must be .pdf".into());
    }
    if value["read_only"] != true {
        return Err("read_only must be true".into());
    }
    if value["network"] != false {
        return Err("network must be false".into());
    }
    if value["registry_root"] != "HKCU\\Software\\Classes" {
        return Err("registry_root must be HKCU\\Software\\Classes".into());
    }
    let handlers = value["handlers"]
        .as_array()
        .ok_or_else(|| "handlers must be an array".to_string())?;
    if handlers.len() != EXPECTED.len() {
        return Err(format!(
            "handlers must contain exactly {} entries, found {}",
            EXPECTED.len(),
            handlers.len()
        ));
    }
    let mut seen_clsids = std::collections::BTreeSet::new();
    for (kind, interface, iid, initializer, init_iid) in EXPECTED {
        let handler = handlers
            .iter()
            .find(|h| h["kind"] == kind)
            .ok_or_else(|| format!("no handler of kind {kind}"))?;
        let name = handler["name"]
            .as_str()
            .ok_or_else(|| format!("{kind}: name must be a string"))?;
        if name.trim().is_empty() {
            return Err(format!("{kind}: name must not be empty"));
        }
        let clsid = handler["clsid"]
            .as_str()
            .ok_or_else(|| format!("{kind}: clsid must be a string"))?;
        if !is_guid(clsid) || !clsid.starts_with('{') || !clsid.ends_with('}') {
            return Err(format!("{kind}: clsid {clsid:?} is not a braced GUID"));
        }
        if !seen_clsids.insert(clsid.to_ascii_lowercase()) {
            return Err(format!("{kind}: clsid {clsid} is used twice"));
        }
        if handler["interface"] != interface {
            return Err(format!("{kind}: interface must be {interface}"));
        }
        if handler["interface_iid"] != iid {
            return Err(format!("{kind}: interface_iid must be {iid}"));
        }
        if handler["shell_ext_key"] != format!("{{{iid}}}") {
            return Err(format!(
                "{kind}: shell_ext_key must be the braced interface IID {{{iid}}}"
            ));
        }
        if handler["initializer"] != initializer {
            return Err(format!("{kind}: initializer must be {initializer}"));
        }
        if handler["initializer_iid"] != init_iid {
            return Err(format!("{kind}: initializer_iid must be {init_iid}"));
        }
    }
    Ok(())
}

#[test]
fn the_registration_manifest_names_both_pdf_handlers() {
    let value = manifest_value();
    validate_manifest(&value).unwrap_or_else(|e| panic!("registration manifest is invalid: {e}"));
}

#[test]
fn the_manifest_parser_rejects_a_defective_manifest() {
    let mut defect = manifest_value();
    defect["handlers"].as_array_mut().expect("array").pop();
    let error = validate_manifest(&defect).expect_err("a missing handler must be refused");
    assert!(error.contains("handlers must contain exactly"), "{error}");

    let mut defect = manifest_value();
    defect["handlers"][0]["interface_iid"] =
        Value::String("00000000-0000-0000-0000-000000000000".into());
    let error = validate_manifest(&defect).expect_err("a wrong interface IID must be refused");
    assert!(error.contains("interface_iid"), "{error}");

    let mut defect = manifest_value();
    defect["network"] = Value::Bool(true);
    let error = validate_manifest(&defect).expect_err("network=true must be refused");
    assert!(error.contains("network"), "{error}");
}

/// The body of an NSIS macro (`!macro NAME` ... `!macroend`). `None` when the macro is absent, so a
/// deleted hook fails loudly instead of matching an empty string.
fn macro_body<'a>(hook: &'a str, name: &str) -> Option<&'a str> {
    let start = hook.find(&format!("!macro {name}"))?;
    let rest = &hook[start..];
    let line_end = rest.find('\n')? + 1;
    let body = &rest[line_end..];
    let end = body.find("!macroend")?;
    Some(&body[..end])
}

fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn the_installer_hook_registers_exactly_what_the_manifest_declares() {
    let hook = read("src-tauri/shell/installer-hooks.nsh");
    let installed = normalize(macro_body(&hook, "NSIS_HOOK_POSTINSTALL").expect(
        "installer-hooks.nsh must define NSIS_HOOK_POSTINSTALL; without it a per-user install \
         ships the DLL and registers nothing",
    ));
    let removed = normalize(macro_body(&hook, "NSIS_HOOK_POSTUNINSTALL").expect(
        "installer-hooks.nsh must define NSIS_HOOK_POSTUNINSTALL; without it uninstall leaves \
         orphaned CLSIDs behind",
    ));

    let manifest = manifest_value();
    let dll = manifest["handler_dll"].as_str().expect("handler_dll");
    for handler in manifest["handlers"].as_array().expect("handlers") {
        let kind = handler["kind"].as_str().expect("kind");
        let name = handler["name"].as_str().expect("name");
        let clsid = handler["clsid"].as_str().expect("clsid");
        let key = handler["shell_ext_key"].as_str().expect("shell_ext_key");

        let expected = [
            format!(
                "WriteRegStr HKCU \"Software\\Classes\\.pdf\\ShellEx\\{key}\" \"\" \"{clsid}\""
            ),
            format!("WriteRegStr HKCU \"Software\\Classes\\CLSID\\{clsid}\" \"\" \"{name}\""),
            format!(
                "WriteRegStr HKCU \"Software\\Classes\\CLSID\\{clsid}\\InprocServer32\" \"\" \"$INSTDIR\\shell\\{dll}\""
            ),
            format!(
                "WriteRegStr HKCU \"Software\\Classes\\CLSID\\{clsid}\\InprocServer32\" \"ThreadingModel\" \"Apartment\""
            ),
        ];
        for entry in expected {
            assert!(
                installed.contains(&entry),
                "{kind}: the install hook is missing `{entry}`. The manifest and the installer \
                 hook must name the same registration"
            );
        }

        assert!(
            removed.contains(&format!(
                "DeleteRegValue HKCU \"Software\\Classes\\.pdf\\ShellEx\\{key}\" \"\""
            )),
            "{kind}: the uninstall hook must remove its .pdf ShellEx value"
        );
        assert!(
            removed.contains(&format!(
                "DeleteRegKey HKCU \"Software\\Classes\\CLSID\\{clsid}\""
            )),
            "{kind}: the uninstall hook must delete its CLSID key"
        );
    }
}

#[test]
fn the_macro_parser_reads_a_macro_and_refuses_a_missing_one() {
    let sample = "!macro NSIS_HOOK_POSTINSTALL\n  WriteRegStr HKCU \"a\" \"\" \"b\"\n!macroend\n";
    assert_eq!(
        macro_body(sample, "NSIS_HOOK_POSTINSTALL"),
        Some("  WriteRegStr HKCU \"a\" \"\" \"b\"\n")
    );
    assert!(macro_body(sample, "NSIS_HOOK_POSTUNINSTALL").is_none());
}

/// The Windows overlay is the only config that ships the handler, and the hook path is relative to
/// the crate. The base config must stay free of it so a Linux checkout does not require the
/// Windows build output.
#[test]
fn the_windows_bundle_ships_the_handler_and_wires_the_installer_hook() {
    let overlay: Value = serde_json::from_str(&read("src-tauri/tauri.windows.conf.json"))
        .expect("tauri.windows.conf.json is valid JSON");
    let dll = manifest_value()["handler_dll"]
        .as_str()
        .expect("handler_dll")
        .to_string();
    let source = format!("resources/shell/{dll}");
    assert_eq!(
        overlay["bundle"]["resources"][&source],
        Value::String(format!("shell/{dll}")),
        "the Windows bundle must map {source} into shell/, where the installer hook registers it"
    );
    assert_eq!(
        overlay["bundle"]["windows"]["nsis"]["installerHooks"], "./shell/installer-hooks.nsh",
        "Tauri must be pointed at the registration hook"
    );

    let base: Value = serde_json::from_str(&read("src-tauri/tauri.conf.json")).expect("valid JSON");
    let base_resources = base["bundle"]["resources"]
        .as_object()
        .expect("bundle.resources is declared");
    assert!(
        !base_resources.keys().any(|key| key.contains("shell/")),
        "the shell handler DLL is built on Windows and must not be declared in the base config"
    );
}

/// The build must actually produce the handler package before the Windows build script resolves
/// the resource, and both Windows workflows must do it before their first cargo/tauri step.
#[test]
fn both_windows_builds_produce_the_handler_package_before_it_is_needed() {
    let script = read("scripts/build-shell-handlers.ps1");
    assert!(
        script.contains("registration-manifest.json"),
        "the package script must read the registration manifest it is producing for"
    );
    assert!(
        script.contains("src-tauri/shell/Cargo.toml"),
        "the package script must build the shell handler crate"
    );
    assert!(
        script.contains("docupro_shell.dll"),
        "the package script must stage the built DLL under the name the hook registers"
    );

    let release = read(".github/workflows/release-windows.yml");
    let invoke = "scripts/build-shell-handlers.ps1";
    let build_at = release.find(invoke).unwrap_or_else(|| {
        panic!("release-windows.yml never invokes {invoke}; the installer would ship no handler")
    });
    let tests_at = release
        .find("name: Run tests")
        .expect("release-windows.yml still runs the test suite");
    let installer_at = release
        .find("name: Build installer")
        .expect("release-windows.yml still builds the installer");
    assert!(
        build_at < tests_at && build_at < installer_at,
        "the shell handler package must be produced before tests and before the installer build"
    );

    let ci = read(".github/workflows/ci.yml");
    let ci_build_at = ci.find(invoke).unwrap_or_else(|| {
        panic!(
            "ci.yml never invokes {invoke}; the Windows compile check would fail on the \
                declared resource"
        )
    });
    let check_at = ci
        .find("cargo check --target x86_64-pc-windows-msvc")
        .expect("ci.yml still checks the Windows target");
    assert!(
        ci_build_at < check_at,
        "ci.yml must build the shell handler package before the Windows compile check"
    );
}

/// The handler crate is the producer of the package: a cdylib exporting the COM entry points,
/// implementing both handlers, reading the same manifest the hook is held to, and never writing
/// to the document or reaching the network.
#[test]
fn the_handler_crate_exports_the_com_server_and_reads_the_manifest() {
    let cargo = read("src-tauri/shell/Cargo.toml");
    assert!(
        cargo.contains("crate-type = [\"cdylib\"]"),
        "the handler must build as a COM in-proc DLL (cdylib)"
    );
    assert!(cargo.contains("name = \"docupro-shell\""));

    let source = read("src-tauri/shell/src/lib.rs");
    for needle in [
        "include_str!(\"../../resources/shell/registration-manifest.json\")",
        "fn DllGetClassObject(",
        "fn DllCanUnloadNow(",
        "IThumbnailProvider",
        "IPreviewHandler",
        "IInitializeWithStream",
        "IInitializeWithFile",
    ] {
        assert!(
            source.contains(needle),
            "src-tauri/shell/src/lib.rs must contain `{needle}`"
        );
    }
    for forbidden in [
        "TcpStream",
        "UdpSocket",
        "reqwest",
        "WinHttp",
        "File::create",
    ] {
        assert!(
            !source.contains(forbidden),
            "the shell handler is read-only and offline; found `{forbidden}` in its source"
        );
    }
}

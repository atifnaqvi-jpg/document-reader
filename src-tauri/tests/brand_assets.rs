//! P3.17.1 — the brand icon set (design `docs/P3.17-branding-DESIGN.md` D2–D5, D10–D11).
//!
//! The icons are generated binaries, so a review cannot see a missing size or a stale 256-px
//! placeholder. These guards parse the carriers themselves: the PNG IHDR gives dimensions and
//! colour type, the ICO directory gives every embedded size and its payload shape, and the SVG
//! masters give the dimensions the carriers are generated from.
//!
//! The `.pdf` file-type icon is registered by the NSIS hook. The guard that matters there is the
//! **conditional**: the hook may write the default icon only when the current default is empty or
//! already DocuPro's own, and may delete it on uninstall only while it still points at our file.
//! A write with no read-and-compare is a hook that hijacks a user's chosen PDF application, so the
//! check is on the shape of the guard, not on the presence of a write string.

use std::path::PathBuf;

use serde_json::Value;

const ICO_SIZES: [u16; 7] = [16, 24, 32, 48, 64, 128, 256];
const PDF_ICON_VALUE: &str = "$INSTDIR\\icons\\pdf-file.ico,0";
const PDF_ICON_KEY: &str = "Software\\Classes\\.pdf\\DefaultIcon";

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("src-tauri must have a parent directory")
        .to_path_buf()
}

fn read(relative: &str) -> String {
    let path = repo_root().join(relative);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

fn read_bytes(relative: &str) -> Vec<u8> {
    let path = repo_root().join(relative);
    std::fs::read(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

fn tag_attr(tag: &str, name: &str) -> Option<String> {
    let needle = format!("{name}=\"");
    let start = tag.find(&needle)? + needle.len();
    let end = tag[start..].find('"')?;
    Some(tag[start..start + end].to_string())
}

/// The root `<svg>` element's width, height and viewBox from a master.
fn svg_master_dimensions(relative: &str) -> (u32, u32, String) {
    let text = read(relative);
    let start = text
        .find("<svg")
        .unwrap_or_else(|| panic!("{relative} has no <svg> root"));
    let end = text[start..]
        .find('>')
        .unwrap_or_else(|| panic!("{relative}'s <svg> root is not closed"))
        + start;
    let tag = &text[start..=end];
    let width = tag_attr(tag, "width")
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| panic!("{relative} has no numeric width"));
    let height = tag_attr(tag, "height")
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| panic!("{relative} has no numeric height"));
    let view_box = tag_attr(tag, "viewBox").unwrap_or_default();
    (width, height, view_box)
}

fn u16_le(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32_le(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// One directory entry of a Windows ICO. Width/height 0 in the directory means 256.
#[derive(Debug, Clone, PartialEq, Eq)]
struct IcoEntry {
    size: u16,
    bit_count: u16,
    bytes_in_res: u32,
    offset: u32,
}

/// Parse an ICO directory. Kept plain so the self-test below can feed it a defect sample.
fn parse_ico(bytes: &[u8]) -> Result<Vec<IcoEntry>, String> {
    if bytes.len() < 6 {
        return Err("too short for an ICO header".into());
    }
    if u16_le(bytes, 0) != 0 {
        return Err("reserved field is not 0".into());
    }
    if u16_le(bytes, 2) != 1 {
        return Err("image type is not 1 (icon)".into());
    }
    let count = u16_le(bytes, 4) as usize;
    if count == 0 {
        return Err("the icon has no entries".into());
    }
    let directory_end = 6 + count * 16;
    if bytes.len() < directory_end {
        return Err("the ICO directory is truncated".into());
    }
    let mut entries = Vec::with_capacity(count);
    for index in 0..count {
        let base = 6 + index * 16;
        let width = bytes[base] as u16;
        let height = bytes[base + 1] as u16;
        let size = if width == 0 { 256 } else { width };
        let size_height = if height == 0 { 256 } else { height };
        if size != size_height {
            return Err(format!("entry {index} is not square: {width}x{height}"));
        }
        let bit_count = u16_le(bytes, base + 6);
        let bytes_in_res = u32_le(bytes, base + 8);
        let offset = u32_le(bytes, base + 12);
        let end = offset as u64 + bytes_in_res as u64;
        if end > bytes.len() as u64 {
            return Err(format!(
                "entry {index} ({size}px) points past the end of the file"
            ));
        }
        if bytes_in_res == 0 {
            return Err(format!("entry {index} ({size}px) is empty"));
        }
        entries.push(IcoEntry {
            size,
            bit_count,
            bytes_in_res,
            offset,
        });
    }
    Ok(entries)
}

/// A PNG's IHDR: width, height, bit depth and colour type. `Err` for any other bytes.
fn png_ihdr(bytes: &[u8]) -> Result<(u32, u32, u8, u8), String> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if bytes.len() < 33 || bytes[..8] != SIGNATURE {
        return Err("not a PNG (bad signature)".into());
    }
    if &bytes[12..16] != b"IHDR" {
        return Err("the first chunk is not IHDR".into());
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    Ok((width, height, bytes[24], bytes[25]))
}

fn validate_ico_table(bytes: &[u8], expected: &[u16]) -> Result<(), String> {
    let entries = parse_ico(bytes)?;
    let sizes: Vec<u16> = entries.iter().map(|entry| entry.size).collect();
    let mut sorted = sizes.clone();
    sorted.sort_unstable();
    let mut expected_sorted = expected.to_vec();
    expected_sorted.sort_unstable();
    if sorted != expected_sorted {
        return Err(format!("ICO sizes are {sizes:?}, expected {expected:?}"));
    }
    for entry in &entries {
        if entry.bit_count != 32 {
            return Err(format!(
                "{}px entry is {}-bit; the brand icon is 32-bit RGBA",
                entry.size, entry.bit_count
            ));
        }
        let payload = &bytes[entry.offset as usize..(entry.offset + entry.bytes_in_res) as usize];
        if entry.size == 256 {
            let (width, height, depth, color) =
                png_ihdr(payload).map_err(|e| format!("256px entry is not a PNG: {e}"))?;
            if (width, height, depth, color) != (256, 256, 8, 6) {
                return Err(format!(
                    "256px PNG entry is {width}x{height} depth {depth} type {color}"
                ));
            }
        } else {
            if payload.len() < 40 {
                return Err(format!("{}px DIB entry is too short", entry.size));
            }
            let header = u32_le(payload, 0);
            let width = u32_le(payload, 4);
            let height = u32_le(payload, 8);
            let bit_count = u16_le(payload, 14);
            if header != 40 || width != entry.size as u32 || height != entry.size as u32 * 2 {
                return Err(format!(
                    "{}px DIB header is size {header}, {}x{}",
                    entry.size, width, height
                ));
            }
            if bit_count != 32 {
                return Err(format!("{}px DIB is {bit_count}-bit", entry.size));
            }
        }
    }
    Ok(())
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn macro_body<'a>(hook: &'a str, name: &str) -> Option<&'a str> {
    let start = hook.find(&format!("!macro {name}"))?;
    let rest = &hook[start..];
    let line_end = rest.find('\n')? + 1;
    let body = &rest[line_end..];
    let end = body.find("!macroend")?;
    Some(&body[..end])
}

/// The install hook must read the current `.pdf` default icon and write DocuPro's only in the two
/// branches that are safe: empty, or already DocuPro's own. Returns an error for an unguarded write
/// or a write whose read/compare is absent.
fn guarded_pdf_icon_install(body: &str) -> Result<(), String> {
    let text = collapse(body);
    let read = format!("ReadRegStr $0 HKCU \"{PDF_ICON_KEY}\" \"\"");
    let write = format!("WriteRegStr HKCU \"{PDF_ICON_KEY}\" \"\" \"{PDF_ICON_VALUE}\"");
    let empty_guard = "StrCmp $0 \"\" ";
    let own_guard = format!("StrCmp $0 \"{PDF_ICON_VALUE}\" ");

    let read_at = text
        .find(&read)
        .ok_or_else(|| "the install hook never reads the current .pdf default icon".to_string())?;
    let writes = text.matches(&write).count();
    if writes != 2 {
        return Err(format!(
            "the install hook writes the .pdf default icon {writes} times; it needs one guarded \
             write for the empty branch and one for the already-ours branch"
        ));
    }
    let first_write = text.find(&write).expect("counted above");
    let last_write = text.rfind(&write).expect("counted above");
    if read_at > first_write {
        return Err("the install hook writes the .pdf default icon before reading it".into());
    }
    if !text[..first_write].contains(empty_guard) {
        return Err("the install hook does not guard the empty current icon".into());
    }
    if !text[..last_write].contains(&own_guard) {
        return Err("the install hook does not guard an icon already DocuPro's own".into());
    }
    Ok(())
}

/// The uninstall hook removes the value only while it still points at DocuPro's icon file.
fn guarded_pdf_icon_uninstall(body: &str) -> Result<(), String> {
    let text = collapse(body);
    let read = format!("ReadRegStr $0 HKCU \"{PDF_ICON_KEY}\" \"\"");
    let own_guard = format!("StrCmp $0 \"{PDF_ICON_VALUE}\" ");
    let delete = format!("DeleteRegValue HKCU \"{PDF_ICON_KEY}\" \"\"");

    let read_at = text.find(&read).ok_or_else(|| {
        "the uninstall hook never reads the current .pdf default icon".to_string()
    })?;
    let delete_at = text
        .find(&delete)
        .ok_or_else(|| "the uninstall hook never removes the .pdf default icon".to_string())?;
    if read_at > delete_at {
        return Err("the uninstall hook deletes the .pdf default icon before reading it".into());
    }
    let guard_at = text
        .find(&own_guard)
        .ok_or_else(|| "the uninstall hook does not guard the value it deletes".to_string())?;
    if guard_at > delete_at {
        return Err("the uninstall hook deletes the .pdf default icon before comparing it".into());
    }
    Ok(())
}

#[test]
fn the_icon_set_carries_every_size_and_the_brand_tile_is_the_source() {
    let (width, height, view_box) = svg_master_dimensions("brand/docupro-mark.svg");
    assert_eq!((width, height), (512, 512));
    assert_eq!(view_box, "0 0 512 512");
    let master = read("brand/docupro-mark.svg");
    for needle in ["#0F5BD8", "#0040B8", "#FCA80A"] {
        assert!(
            master.contains(needle),
            "the brand tile master must carry {needle} as a vector shape"
        );
    }

    let png = read_bytes("src-tauri/icons/icon.png");
    let (png_width, png_height, depth, color) = png_ihdr(&png).expect("icon.png is a PNG");
    assert_eq!(
        (png_width, png_height, depth, color),
        (512, 512, 8, 6),
        "icon.png must be 512x512 8-bit RGBA"
    );

    let ico = read_bytes("src-tauri/icons/icon.ico");
    validate_ico_table(&ico, &ICO_SIZES).unwrap_or_else(|e| panic!("icon.ico: {e}"));

    let script = read("brand/build.mjs");
    for needle in [
        "docupro-mark.svg",
        "docupro-pdf-file.svg",
        "icon.ico",
        "icon.png",
        "pdf-file.ico",
        "pdf-file.png",
    ] {
        assert!(
            script.contains(needle),
            "brand/build.mjs must render {needle} from the masters"
        );
    }
}

#[test]
fn the_pdf_file_type_icon_is_a_page_and_is_registered_per_user() {
    let (width, height, view_box) = svg_master_dimensions("brand/docupro-pdf-file.svg");
    assert_eq!((width, height), (256, 256));
    assert_eq!(view_box, "0 0 256 256");
    let master = read("brand/docupro-pdf-file.svg");
    assert!(
        master.contains("#005DFD"),
        "the PDF file-type icon must use the brand blue"
    );
    assert!(
        !master.contains("#FCA80A") && !master.contains("linearGradient"),
        "the PDF file-type icon is a plain page, not the brand tile"
    );

    let (png_width, png_height, depth, color) =
        png_ihdr(&read_bytes("src-tauri/icons/pdf-file.png")).expect("pdf-file.png is a PNG");
    assert_eq!(
        (png_width, png_height, depth, color),
        (256, 256, 8, 6),
        "pdf-file.png must be 256x256 8-bit RGBA"
    );
    validate_ico_table(&read_bytes("src-tauri/icons/pdf-file.ico"), &ICO_SIZES)
        .unwrap_or_else(|e| panic!("pdf-file.ico: {e}"));

    let hook = read("src-tauri/shell/installer-hooks.nsh");
    let install = macro_body(&hook, "NSIS_HOOK_POSTINSTALL")
        .expect("installer-hooks.nsh must define NSIS_HOOK_POSTINSTALL");
    guarded_pdf_icon_install(install).unwrap_or_else(|e| panic!("install hook: {e}"));
    let uninstall = macro_body(&hook, "NSIS_HOOK_POSTUNINSTALL")
        .expect("installer-hooks.nsh must define NSIS_HOOK_POSTUNINSTALL");
    guarded_pdf_icon_uninstall(uninstall).unwrap_or_else(|e| panic!("uninstall hook: {e}"));

    let overlay: Value = serde_json::from_str(&read("src-tauri/tauri.windows.conf.json"))
        .expect("tauri.windows.conf.json is valid JSON");
    assert_eq!(
        overlay["bundle"]["resources"]["icons/pdf-file.ico"], "icons/pdf-file.ico",
        "the Windows bundle must ship the .pdf icon at the path the hook registers"
    );
}

/// Feed the parsers the defect shapes they exist to refuse: a missing ICO size, a truncated ICO,
/// an unguarded install write, and an unguarded uninstall delete. A parser that returned `Ok` for
/// these would make the two guards above pass on a broken carrier.
#[test]
fn the_brand_asset_parsers_catch_the_defects_they_guard_against() {
    let ico = read_bytes("src-tauri/icons/icon.ico");
    let entries = parse_ico(&ico).expect("the real icon parses");
    let mut missing = ico.clone();
    missing[6] = 99;
    missing[7] = 0;
    // Corrupting the first directory entry's width to 99 breaks the expected table, and also its
    // DIB header width, so validate must refuse it.
    assert!(validate_ico_table(&missing, &ICO_SIZES).is_err());
    assert!(parse_ico(&ico[..10]).is_err());
    assert!(validate_ico_table(&ico, &[16, 32]).is_err());
    assert!(entries.iter().any(|e| e.size == 256));

    let unguarded = format!("WriteRegStr HKCU \"{PDF_ICON_KEY}\" \"\" \"{PDF_ICON_VALUE}\"");
    assert!(guarded_pdf_icon_install(&unguarded).is_err());
    let no_compare = format!(
        "ReadRegStr $0 HKCU \"{PDF_ICON_KEY}\" \"\"\nWriteRegStr HKCU \"{PDF_ICON_KEY}\" \"\" \"{PDF_ICON_VALUE}\""
    );
    assert!(guarded_pdf_icon_install(&no_compare).is_err());
    let unguarded_delete = format!("DeleteRegValue HKCU \"{PDF_ICON_KEY}\" \"\"");
    assert!(guarded_pdf_icon_uninstall(&unguarded_delete).is_err());
    let delete_without_compare = format!(
        "ReadRegStr $0 HKCU \"{PDF_ICON_KEY}\" \"\"\nDeleteRegValue HKCU \"{PDF_ICON_KEY}\" \"\""
    );
    assert!(guarded_pdf_icon_uninstall(&delete_without_compare).is_err());
}

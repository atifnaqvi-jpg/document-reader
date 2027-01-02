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

/// The BMP header fields the installer wizard art is pinned by: dimensions, bit depth and the
/// pixel offset. Kept plain so the self-test can feed it the defect shapes it must refuse.
#[derive(Debug, Clone, PartialEq, Eq)]
struct BmpInfo {
    width: u32,
    height: u32,
    bit_count: u16,
    offset: u32,
}

fn bmp_info(bytes: &[u8]) -> Result<BmpInfo, String> {
    if bytes.len() < 54 {
        return Err("too short for a BMP header".into());
    }
    if &bytes[0..2] != b"BM" {
        return Err("not a BMP (bad signature)".into());
    }
    let offset = u32_le(bytes, 10);
    if offset < 54 || offset as usize > bytes.len() {
        return Err(format!("pixel offset {offset} is outside the file"));
    }
    let header_size = u32_le(bytes, 14);
    if header_size < 40 {
        return Err(format!("BITMAPINFOHEADER is {header_size} bytes"));
    }
    let width = i32::from_le_bytes([bytes[18], bytes[19], bytes[20], bytes[21]]);
    let height = i32::from_le_bytes([bytes[22], bytes[23], bytes[24], bytes[25]]);
    if width <= 0 || height == 0 {
        return Err(format!("invalid dimensions {width}x{height}"));
    }
    let planes = u16_le(bytes, 26);
    let bit_count = u16_le(bytes, 28);
    let compression = u32_le(bytes, 30);
    if planes != 1 {
        return Err(format!("planes is {planes}, not 1"));
    }
    if bit_count != 24 && bit_count != 32 {
        return Err(format!(
            "bit depth is {bit_count}; the wizard art is 24-bit BMP"
        ));
    }
    if compression != 0 {
        return Err(format!("compression is {compression}, not BI_RGB"));
    }
    let height_abs = height.unsigned_abs();
    let stride = ((width as u32 * (bit_count as u32 / 8) + 3) & !3) as usize;
    let end = offset as usize + stride * height_abs as usize;
    if end > bytes.len() {
        return Err("pixel data is truncated".into());
    }
    Ok(BmpInfo {
        width: width as u32,
        height: height_abs,
        bit_count,
        offset,
    })
}

/// Whether a BMP contains at least one pixel within a small tolerance of an RGB colour (BMP
/// stores BGR / BGRA). The tolerance matters because the installer art is a resampled downscale
/// of the brand masters, so no pixel is the exact source colour — the check is for the colour
/// being present, not for an unblended sample.
fn bmp_has_color(bytes: &[u8], info: &BmpInfo, rgb: [u8; 3]) -> bool {
    let bytes_per_pixel = (info.bit_count / 8) as usize;
    let stride = (info.width as usize * bytes_per_pixel + 3) & !3;
    let close = |a: u8, b: u8| (a as i16 - b as i16).abs() <= 48;
    for row in 0..info.height as usize {
        let start = info.offset as usize + row * stride;
        for col in 0..info.width as usize {
            let at = start + col * bytes_per_pixel;
            if close(bytes[at], rgb[2])
                && close(bytes[at + 1], rgb[1])
                && close(bytes[at + 2], rgb[0])
            {
                return true;
            }
        }
    }
    false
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
    let master = read_bytes("brand/docupro-mark.png");
    let (mw, mh, mdepth, mcolour) = png_ihdr(&master).expect("brand/docupro-mark.png is a PNG");
    assert!(
        mdepth == 8 && mcolour == 6,
        "the brand tile master must be an 8-bit RGBA PNG"
    );
    assert!(
        mw >= 380 && mh >= 380,
        "the brand tile master must be the operator's art at full size, got {mw}x{mh}"
    );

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
        "docupro-mark.png",
        "docupro-pdf-file.png",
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

#[test]
fn the_installer_hook_sets_the_brand_icon_and_the_lockup() {
    let lockup = read_bytes("brand/docupro-lockup.png");
    let (lw, lh, ldepth, lcolour) = png_ihdr(&lockup).expect("brand/docupro-lockup.png is a PNG");
    assert!(
        ldepth == 8 && lcolour == 6,
        "the horizontal lockup master must be an 8-bit RGBA PNG"
    );
    assert!(
        lw >= 900 && lh >= 250,
        "the horizontal lockup master must be the operator's art at full size, got {lw}x{lh}"
    );

    let overlay: Value = serde_json::from_str(&read("src-tauri/tauri.windows.conf.json"))
        .expect("tauri.windows.conf.json is valid JSON");
    let nsis = &overlay["bundle"]["windows"]["nsis"];
    assert_eq!(
        nsis["installerIcon"], "icons/icon.ico",
        "the installer icon must be the brand tile"
    );
    assert_eq!(
        nsis["uninstallerIcon"], "icons/icon.ico",
        "the uninstaller icon must be the brand tile"
    );
    assert_eq!(
        nsis["headerImage"], "icons/installer-header.bmp",
        "the installer header image must be the tile header bitmap"
    );
    assert_eq!(
        nsis["uninstallerHeaderImage"], "icons/installer-header.bmp",
        "the uninstaller header image must be the tile header bitmap"
    );
    assert_eq!(
        nsis["sidebarImage"], "icons/installer-sidebar.bmp",
        "the welcome/finish brand image must be the lockup sidebar bitmap"
    );
    assert_eq!(
        nsis["installerHooks"], "./shell/installer-hooks.nsh",
        "the existing handler hook must stay wired"
    );
    // P3.17: the uninstaller confirm page's icon control (IDC_ULICON 1031) is a static ICON the
    // dialog manager loads at the small system icon size and SS_ICON stretches, so at high DPI
    // it was a blurred 32 px tile. The custom template replaces it with the shipped icon.ico
    // loaded at the control's own pixel size.
    assert_eq!(
        nsis["template"], "./nsis/installer-template.nsi",
        "the NSIS build must use the template that fixes the uninstaller confirm-page icon"
    );
    let template = read("src-tauri/nsis/installer-template.nsi");
    for needle in [
        "GetDlgItem $0 $1 1031",
        "user32::GetClientRect(p r0, p r8)",
        "$INSTDIR\\icons\\icon.ico",
        "SendMessage $0 0x0170 $2 0",
        "Function un.ConfirmShow",
    ] {
        assert!(
            template.contains(needle),
            "the NSIS template must replace the confirm-page icon and contain {needle}"
        );
    }
    assert_eq!(
        overlay["bundle"]["resources"]["icons/icon.ico"], "icons/icon.ico",
        "the Windows bundle must ship icons/icon.ico for the uninstaller confirm-page icon"
    );

    let base: Value = serde_json::from_str(&read("src-tauri/tauri.conf.json")).expect("valid JSON");
    let base_nsis = &base["bundle"]["windows"]["nsis"];
    assert_eq!(base_nsis["installMode"], "currentUser");
    assert_eq!(base_nsis["languages"], serde_json::json!(["English"]));
    assert_eq!(base_nsis["displayLanguageSelector"], false);

    for relative in [
        "icons/icon.ico",
        "icons/installer-header.bmp",
        "icons/installer-sidebar.bmp",
    ] {
        let path = repo_root().join("src-tauri").join(relative);
        assert!(
            path.is_file(),
            "the installer art file {} must exist",
            path.display()
        );
    }

    let header = read_bytes("src-tauri/icons/installer-header.bmp");
    let header_info = bmp_info(&header).unwrap_or_else(|e| panic!("installer header: {e}"));
    assert_eq!(
        (header_info.width, header_info.height, header_info.bit_count),
        (600, 228, 24),
        "the installer header bitmap must be 600x228 (4x the 96-DPI 150x57 size; MUI2 stretches the
         bitmap to the monitor DPI, so a 1x source is what blurred at 200% scaling)"
    );
    assert!(
        bmp_has_color(&header, &header_info, [252, 168, 10]),
        "the header image must render the brand tile (orange swash)"
    );
    assert!(
        bmp_has_color(&header, &header_info, [255, 255, 255]),
        "the header image must render the white document page"
    );

    let sidebar = read_bytes("src-tauri/icons/installer-sidebar.bmp");
    let sidebar_info = bmp_info(&sidebar).unwrap_or_else(|e| panic!("installer sidebar: {e}"));
    assert_eq!(
        (
            sidebar_info.width,
            sidebar_info.height,
            sidebar_info.bit_count
        ),
        (656, 1256, 24),
        "the welcome/finish bitmap must be 656x1256 (4x the 96-DPI 164x314 size; MUI2 stretches the
         bitmap to the monitor DPI, so a 1x source is what blurred at 200% scaling)"
    );
    assert!(
        bmp_has_color(&sidebar, &sidebar_info, [8, 29, 78]),
        "the welcome/finish image must render the lockup's navy Docu wordmark"
    );
    assert!(
        bmp_has_color(&sidebar, &sidebar_info, [0, 93, 253]),
        "the welcome/finish image must render the lockup's brand-blue Pro wordmark"
    );
    assert!(
        bmp_has_color(&sidebar, &sidebar_info, [255, 255, 255]),
        "the welcome/finish image must carry the lockup card"
    );

    let hook = read("src-tauri/shell/installer-hooks.nsh");
    assert!(
        macro_body(&hook, "NSIS_HOOK_POSTINSTALL").is_some(),
        "the handler install hook must stay in the existing hook file"
    );
    assert!(
        macro_body(&hook, "NSIS_HOOK_POSTUNINSTALL").is_some(),
        "the handler uninstall hook must stay in the existing hook file"
    );

    let script = read("brand/build.mjs");
    for needle in [
        "docupro-lockup.png",
        "installer-header.bmp",
        "installer-sidebar.bmp",
    ] {
        assert!(
            script.contains(needle),
            "brand/build.mjs must render {needle}"
        );
    }
}

/// The declarations body of a theme block in `tokens.css` (`:root` or the dark override).
fn token_block<'a>(css: &'a str, selector: &str) -> Result<&'a str, String> {
    let mut cursor = 0;
    while let Some(at) = css[cursor..].find(selector) {
        let start = cursor + at;
        let rest = &css[start + selector.len()..];
        let trimmed = rest.trim_start();
        if let Some(after_open) = trimmed.strip_prefix('{') {
            let close = after_open
                .find('}')
                .ok_or_else(|| format!("`{selector}` block is not closed"))?;
            return Ok(&after_open[..close]);
        }
        if !trimmed.starts_with('[') {
            return Err(format!("`{selector}` is not followed by a block"));
        }
        cursor = start + selector.len();
    }
    Err(format!("tokens.css has no `{selector}` block"))
}

fn token_value(block: &str, name: &str) -> Option<String> {
    block.split(';').find_map(|decl| {
        let (prop, value) = decl.split_once(':')?;
        (prop.trim() == name).then(|| value.trim().to_string())
    })
}

fn hex_rgb(hex: &str) -> Result<[u8; 3], String> {
    let raw = hex
        .strip_prefix('#')
        .ok_or_else(|| format!("`{hex}` is not a hex colour"))?;
    if raw.len() != 6 {
        return Err(format!("`{hex}` is not a 6-digit hex colour"));
    }
    let channel = |at: usize| -> Result<u8, String> {
        u8::from_str_radix(&raw[at..at + 2], 16)
            .map_err(|_| format!("`{hex}` has a non-hex channel"))
    };
    Ok([channel(0)?, channel(2)?, channel(4)?])
}

fn relative_luminance(rgb: [u8; 3]) -> f64 {
    let linear = |value: u8| -> f64 {
        let c = value as f64 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(rgb[0]) + 0.7152 * linear(rgb[1]) + 0.0722 * linear(rgb[2])
}

fn contrast_ratio(a: [u8; 3], b: [u8; 3]) -> f64 {
    let (la, lb) = (relative_luminance(a), relative_luminance(b));
    let (high, low) = if la >= lb { (la, lb) } else { (lb, la) };
    (high + 0.05) / (low + 0.05)
}

/// Parse both theme blocks and refuse any accent that fails the contrast floor or is missing a
/// token. Kept plain so the self-test can feed it a low-contrast pair deliberately.
fn check_theme_accent_tokens(css: &str) -> Result<(), String> {
    let light = token_block(css, ":root")?;
    let dark = token_block(css, ":root[data-theme=\"dark\"]")?;
    let light_accent = token_value(light, "--accent").ok_or("light theme has no --accent")?;
    let dark_accent = token_value(dark, "--accent").ok_or("dark theme has no --accent")?;
    if !light_accent.eq_ignore_ascii_case("#005DFD") {
        return Err(format!(
            "light --accent is {light_accent}, expected the brand blue #005DFD"
        ));
    }
    if dark_accent.eq_ignore_ascii_case(&light_accent) {
        return Err(format!(
            "dark --accent is the same {dark_accent} as light; the dark theme needs a lightened \
             variant to stay legible on the dark surfaces"
        ));
    }
    for (theme, block) in [("light", light), ("dark", dark)] {
        for token in ["--accent-soft", "--bg", "--bg-panel"] {
            if token_value(block, token).is_none() {
                return Err(format!("{theme} theme has no {token}"));
            }
        }
        let accent = hex_rgb(&token_value(block, "--accent").unwrap())?;
        for surface in ["--bg", "--bg-panel"] {
            let surface_rgb = hex_rgb(&token_value(block, surface).unwrap())?;
            let ratio = contrast_ratio(accent, surface_rgb);
            if ratio < 4.5 {
                return Err(format!(
                    "{theme} --accent has contrast {ratio:.2}:1 against {surface}; \
                     the floor is 4.5:1"
                ));
            }
        }
    }
    Ok(())
}

#[test]
fn the_accent_token_is_the_brand_blue_in_both_themes() {
    let tokens = read("src/theme/tokens.css");
    check_theme_accent_tokens(&tokens).unwrap_or_else(|e| panic!("tokens.css: {e}"));

    let mark = read("src/components/BrandMark.tsx");
    let mark_no_comments: String = mark
        .lines()
        .filter(|line| {
            let line = line.trim_start();
            !line.starts_with("//") && !line.starts_with('*') && !line.starts_with("/*")
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        !mark_no_comments.contains("currentColor"),
        "the brand mark must use explicit brand colours so it is the same in light and dark"
    );
    for needle in ["#0F5BD8", "#0040B8", "#FCA80A", "aria-label={label}"] {
        assert!(
            mark.contains(needle),
            "the in-app brand mark must carry {needle}"
        );
    }

    let lockup = read("src/components/BrandLockup.tsx");
    for needle in [
        "#081D4E",
        "#005DFD",
        "Docu",
        "Pro",
        "Edit · Annotate · Manage Documents",
    ] {
        assert!(
            lockup.contains(needle),
            "the Settings About lockup must carry {needle}"
        );
    }
}

#[test]
fn the_accent_token_parser_catches_a_low_contrast_pair() {
    let defect = ":root {\n  --bg: #ffffff;\n  --bg-panel: #ffffff;\n  --accent: #005DFD;\n  \
                  --accent-soft: #E5EEFF;\n}\n\
                  :root[data-theme=\"dark\"] {\n  --bg: #16181d;\n  --bg-panel: #1e2128;\n  \
                  --accent: #181818;\n  --accent-soft: #17304F;\n}\n";
    assert!(check_theme_accent_tokens(defect).is_err());
    let no_dark: &str =
        ":root {\n  --bg: #ffffff;\n  --bg-panel: #ffffff;\n  --accent: #005DFD;\n  \
                         --accent-soft: #E5EEFF;\n}\n";
    assert!(check_theme_accent_tokens(no_dark).is_err());
    assert!(token_block(no_dark, ":root[data-theme=\"dark\"]").is_err());
    assert_eq!(
        token_value("--accent: #005DFD;", "--accent").as_deref(),
        Some("#005DFD")
    );
    assert!(hex_rgb("005DFD").is_err());
    assert!(hex_rgb("#005DF").is_err());
    assert!(contrast_ratio([0, 0, 0], [255, 255, 255]) > 20.0);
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

    let bmp = read_bytes("src-tauri/icons/installer-header.bmp");
    let info = bmp_info(&bmp).expect("the real header bitmap parses");
    assert_eq!((info.width, info.height), (600, 228));
    let mut not_bmp = bmp.clone();
    not_bmp[0] = b'X';
    assert!(bmp_info(&not_bmp).is_err());
    assert!(bmp_info(&bmp[..20]).is_err());
    let mut wrong_depth = bmp.clone();
    wrong_depth[28] = 8;
    wrong_depth[29] = 0;
    assert!(bmp_info(&wrong_depth).is_err());
    let mut truncated = bmp.clone();
    truncated.truncate(bmp.len() - 8);
    assert!(bmp_info(&truncated).is_err());
}

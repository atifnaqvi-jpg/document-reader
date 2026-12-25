//! P3.11.5 — the DocuPro Windows shell handler (thumbnail + preview), read-only and offline.
//!
//! Registered by the NSIS installer hook from `resources/shell/registration-manifest.json`; the
//! same manifest is compiled in here so the CLSIDs the class factory answers to cannot drift from
//! the ones the installer writes. The handler opens the PDF read-only (stream or file path), renders
//! page 0 through the bundled PDFium, and returns a 32-bit bitmap for Explorer to draw. No write
//! path and no network path exist in this crate.

#![cfg(windows)]

use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::size_of;
use std::path::{Path, PathBuf};

use pdfium_render::prelude::*;
use serde_json::Value;
use windows::core::{implement, Error, Interface, Ref, Result, GUID, HRESULT, PCWSTR};
use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_INVALIDARG, E_POINTER, HMODULE,
    HWND, LPARAM, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl, IStream, STREAM_SEEK_SET};
use windows::Win32::System::LibraryLoader::{
    GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
    GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
use windows::Win32::UI::Shell::PropertiesSystem::{IInitializeWithFile, IInitializeWithFile_Impl};
use windows::Win32::UI::Shell::PropertiesSystem::{
    IInitializeWithStream, IInitializeWithStream_Impl,
};
use windows::Win32::UI::Shell::{
    IPreviewHandler, IPreviewHandler_Impl, IThumbnailProvider, IThumbnailProvider_Impl, WTSAT_ARGB,
    WTS_ALPHATYPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, MoveWindow, SendMessageW, IMAGE_BITMAP, STM_SETIMAGE,
    WINDOW_EX_STYLE, WINDOW_STYLE, WS_CHILD, WS_VISIBLE,
};

const MANIFEST: &str = include_str!("../../resources/shell/registration-manifest.json");

/// A PDF larger than this is refused rather than read into memory by Explorer's host process.
const MAX_PDF_BYTES: usize = 64 * 1024 * 1024;
const MAX_PIXELS: u32 = 4096;
const SS_BITMAP: u32 = 0x000E;
const SS_CENTERIMAGE: u32 = 0x0200;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Thumbnail,
    Preview,
}

fn manifest() -> Value {
    serde_json::from_str(MANIFEST).expect("registration-manifest.json is valid JSON")
}

fn parse_guid(text: &str) -> GUID {
    let hex: String = text.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    assert_eq!(hex.len(), 32, "not a GUID: {text}");
    let value = u128::from_str_radix(&hex, 16).expect("GUID hex parses");
    GUID::from_u128(value)
}

fn clsid(kind: Kind) -> GUID {
    let wanted = match kind {
        Kind::Thumbnail => "thumbnail",
        Kind::Preview => "preview",
    };
    let manifest = manifest();
    let text = manifest["handlers"]
        .as_array()
        .expect("handlers array")
        .iter()
        .find(|handler| handler["kind"] == wanted)
        .and_then(|handler| handler["clsid"].as_str())
        .unwrap_or_else(|| panic!("{wanted} handler missing from the manifest"));
    parse_guid(text)
}

fn fail(message: &str) -> Error {
    let _ = message;
    Error::from_hresult(E_FAIL)
}

// ---------------------------------------------------------------------------------------------
// PDFium binding + rendering
// ---------------------------------------------------------------------------------------------

fn module_directory() -> Option<PathBuf> {
    fn anchor() {}
    unsafe {
        let mut module = HMODULE::default();
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(anchor as *const () as *const u16),
            &mut module,
        )
        .ok()?;
        let mut buffer = vec![0u16; 32 * 1024];
        let length = GetModuleFileNameW(Some(module), &mut buffer);
        if length == 0 {
            return None;
        }
        buffer.truncate(length as usize);
        let path = PathBuf::from(String::from_utf16_lossy(&buffer));
        path.parent().map(Path::to_path_buf)
    }
}

fn pdfium_path() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("PDFIUM_LIBRARY_PATH") {
        let path = PathBuf::from(explicit);
        if path.is_file() {
            return Some(path);
        }
    }
    let directory = module_directory()?;
    let mut current = Some(directory.as_path());
    for _ in 0..4 {
        let Some(dir) = current else { break };
        for candidate in [
            dir.join("pdfium.dll"),
            dir.join("resources").join("pdfium.dll"),
        ] {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        current = dir.parent();
    }
    None
}

thread_local! {
    static PDFIUM: RefCell<Option<Pdfium>> = const { RefCell::new(None) };
}

struct Rendered {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

fn render_first_page(bytes: Vec<u8>, config: PdfRenderConfig) -> Result<Rendered> {
    PDFIUM.with(|cell| {
        let mut guard = cell.borrow_mut();
        if guard.is_none() {
            let path = pdfium_path().ok_or_else(|| fail("pdfium.dll not found"))?;
            let bindings =
                Pdfium::bind_to_library(&path).map_err(|_| fail("cannot bind pdfium.dll"))?;
            *guard = Some(Pdfium::new(bindings));
        }
        let pdfium = guard.as_ref().expect("bound above");
        let document = pdfium
            .load_pdf_from_byte_vec(bytes, None)
            .map_err(|_| fail("cannot open the PDF"))?;
        let page = document.pages().get(0).map_err(|_| fail("empty PDF"))?;
        let bitmap = page
            .render_with_config(&config)
            .map_err(|_| fail("render failed"))?;
        Ok(Rendered {
            width: bitmap.width() as u32,
            height: bitmap.height() as u32,
            rgba: bitmap.as_rgba_bytes(),
        })
    })
}

fn hbitmap_from(rendered: &Rendered) -> Result<HBITMAP> {
    let width = rendered.width.max(1);
    let height = rendered.height.max(1);
    if rendered.rgba.len() < (width as usize) * (height as usize) * 4 {
        return Err(fail("short bitmap buffer"));
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            // Negative height = top-down DIB, matching PDFium's row order.
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut c_void = std::ptr::null_mut();
    let hdc: HDC = unsafe { CreateCompatibleDC(None) };
    let bitmap = unsafe {
        let result = CreateDIBSection(Some(hdc), &info, DIB_RGB_COLORS, &mut bits, None, 0);
        let _ = DeleteDC(hdc);
        result?
    };
    if bits.is_null() {
        unsafe {
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
        }
        return Err(fail("DIB allocation failed"));
    }
    let destination =
        unsafe { std::slice::from_raw_parts_mut(bits as *mut u8, rendered.rgba.len()) };
    for (dst, px) in destination
        .chunks_exact_mut(4)
        .zip(rendered.rgba.chunks_exact(4))
    {
        dst[0] = px[2];
        dst[1] = px[1];
        dst[2] = px[0];
        dst[3] = px[3];
    }
    Ok(bitmap)
}

fn read_stream(stream: &IStream) -> Result<Vec<u8>> {
    unsafe {
        stream.Seek(0, STREAM_SEEK_SET, None)?;
    }
    let mut chunk = vec![0u8; 64 * 1024];
    let mut out = Vec::new();
    loop {
        let mut read = 0u32;
        let hr = unsafe {
            stream.Read(
                chunk.as_mut_ptr() as *mut c_void,
                chunk.len() as u32,
                Some(&mut read),
            )
        };
        hr.ok()?;
        if read == 0 {
            break;
        }
        out.extend_from_slice(&chunk[..read as usize]);
        if out.len() > MAX_PDF_BYTES {
            return Err(fail("PDF too large for the shell handler"));
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Thumbnail handler (IInitializeWithStream + IThumbnailProvider)
// ---------------------------------------------------------------------------------------------

#[implement(IThumbnailProvider, IInitializeWithStream)]
#[derive(Default)]
struct ThumbnailHandler {
    stream: RefCell<Option<IStream>>,
}

impl IInitializeWithStream_Impl for ThumbnailHandler_Impl {
    fn Initialize(&self, pstream: Ref<'_, IStream>, _grfmode: u32) -> Result<()> {
        let stream = pstream
            .cloned()
            .ok_or_else(|| Error::from_hresult(E_POINTER))?;
        *self.stream.borrow_mut() = Some(stream);
        Ok(())
    }
}

impl IThumbnailProvider_Impl for ThumbnailHandler_Impl {
    fn GetThumbnail(
        &self,
        cx: u32,
        phbmp: *mut HBITMAP,
        pdwalpha: *mut WTS_ALPHATYPE,
    ) -> Result<()> {
        if phbmp.is_null() || pdwalpha.is_null() {
            return Err(Error::from_hresult(E_POINTER));
        }
        let stream = self
            .stream
            .borrow()
            .clone()
            .ok_or_else(|| Error::from_hresult(E_INVALIDARG))?;
        let bytes = read_stream(&stream)?;
        let size = cx.clamp(16, MAX_PIXELS) as Pixels;
        let config = PdfRenderConfig::new().thumbnail(size);
        let rendered = render_first_page(bytes, config)?;
        let bitmap = hbitmap_from(&rendered)?;
        unsafe {
            *phbmp = bitmap;
            *pdwalpha = WTSAT_ARGB;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// Preview handler (IInitializeWithFile / IInitializeWithStream + IPreviewHandler)
// ---------------------------------------------------------------------------------------------

enum PreviewSource {
    Empty,
    Path(PathBuf),
    Stream(IStream),
}

impl Default for PreviewSource {
    fn default() -> Self {
        Self::Empty
    }
}

#[derive(Default)]
struct PreviewWindow {
    parent: Option<HWND>,
    rect: Option<RECT>,
    child: Option<HWND>,
    bitmap: Option<HBITMAP>,
}

#[implement(IInitializeWithFile, IInitializeWithStream, IPreviewHandler)]
#[derive(Default)]
struct PreviewHandler {
    source: RefCell<PreviewSource>,
    state: RefCell<PreviewWindow>,
}

impl PreviewHandler_Impl {
    fn source_bytes(&self) -> Result<Vec<u8>> {
        let source = &*self.source.borrow();
        match source {
            PreviewSource::Path(path) => {
                let metadata = std::fs::metadata(path).map_err(|_| Error::from_hresult(E_FAIL))?;
                if metadata.len() as usize > MAX_PDF_BYTES {
                    return Err(fail("PDF too large for the shell handler"));
                }
                std::fs::read(path).map_err(|_| Error::from_hresult(E_FAIL))
            }
            PreviewSource::Stream(stream) => read_stream(stream),
            PreviewSource::Empty => Err(Error::from_hresult(E_INVALIDARG)),
        }
    }

    fn clear_child(&self) {
        let mut state = self.state.borrow_mut();
        if let Some(child) = state.child.take() {
            unsafe {
                let _ = DestroyWindow(child);
            }
        }
        if let Some(bitmap) = state.bitmap.take() {
            unsafe {
                let _ = DeleteObject(HGDIOBJ(bitmap.0));
            }
        }
    }
}

impl IInitializeWithFile_Impl for PreviewHandler_Impl {
    fn Initialize(&self, pszfilepath: &PCWSTR, _grfmode: u32) -> Result<()> {
        let path =
            unsafe { pszfilepath.to_string() }.map_err(|_| Error::from_hresult(E_INVALIDARG))?;
        if path.is_empty() {
            return Err(Error::from_hresult(E_INVALIDARG));
        }
        *self.source.borrow_mut() = PreviewSource::Path(PathBuf::from(path));
        Ok(())
    }
}

impl IInitializeWithStream_Impl for PreviewHandler_Impl {
    fn Initialize(&self, pstream: Ref<'_, IStream>, _grfmode: u32) -> Result<()> {
        let stream = pstream
            .cloned()
            .ok_or_else(|| Error::from_hresult(E_POINTER))?;
        *self.source.borrow_mut() = PreviewSource::Stream(stream);
        Ok(())
    }
}

impl IPreviewHandler_Impl for PreviewHandler_Impl {
    fn SetWindow(&self, hwnd: HWND, prc: *const RECT) -> Result<()> {
        if prc.is_null() {
            return Err(Error::from_hresult(E_POINTER));
        }
        let rect = unsafe { *prc };
        let mut state = self.state.borrow_mut();
        state.parent = Some(hwnd);
        state.rect = Some(rect);
        if let Some(child) = state.child {
            let width = (rect.right - rect.left).max(1);
            let height = (rect.bottom - rect.top).max(1);
            unsafe {
                let _ = MoveWindow(child, rect.left, rect.top, width, height, true);
            }
        }
        Ok(())
    }

    fn SetRect(&self, prc: *const RECT) -> Result<()> {
        if prc.is_null() {
            return Err(Error::from_hresult(E_POINTER));
        }
        let rect = unsafe { *prc };
        let mut state = self.state.borrow_mut();
        state.rect = Some(rect);
        if let Some(child) = state.child {
            let width = (rect.right - rect.left).max(1);
            let height = (rect.bottom - rect.top).max(1);
            unsafe {
                let _ = MoveWindow(child, rect.left, rect.top, width, height, true);
            }
        }
        Ok(())
    }

    fn DoPreview(&self) -> Result<()> {
        self.clear_child();
        let bytes = self.source_bytes()?;
        let (parent, rect) = {
            let state = self.state.borrow();
            let parent = state
                .parent
                .ok_or_else(|| Error::from_hresult(E_INVALIDARG))?;
            let rect = state
                .rect
                .ok_or_else(|| Error::from_hresult(E_INVALIDARG))?;
            (parent, rect)
        };
        let width = (rect.right - rect.left).clamp(1, MAX_PIXELS as i32);
        let height = (rect.bottom - rect.top).clamp(1, MAX_PIXELS as i32);
        let config = PdfRenderConfig::new().scale_page_to_display_size(width, height);
        let rendered = render_first_page(bytes, config)?;
        let bitmap = hbitmap_from(&rendered)?;

        const STATIC_CLASS: [u16; 7] = [0x53, 0x54, 0x41, 0x54, 0x49, 0x43, 0];
        let style = WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | SS_BITMAP | SS_CENTERIMAGE);
        let child = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(STATIC_CLASS.as_ptr()),
                PCWSTR::null(),
                style,
                rect.left,
                rect.top,
                width,
                height,
                Some(parent),
                None,
                None,
                None,
            )
            .map_err(|_| Error::from_hresult(E_FAIL))?
        };
        unsafe {
            SendMessageW(
                child,
                STM_SETIMAGE,
                Some(WPARAM(IMAGE_BITMAP.0 as usize)),
                Some(LPARAM(bitmap.0 as isize)),
            );
        }
        let mut state = self.state.borrow_mut();
        state.child = Some(child);
        state.bitmap = Some(bitmap);
        Ok(())
    }

    fn Unload(&self) -> Result<()> {
        self.clear_child();
        Ok(())
    }

    fn SetFocus(&self) -> Result<()> {
        if let Some(child) = self.state.borrow().child {
            let _ = unsafe { SetFocus(Some(child)) };
        }
        Ok(())
    }

    fn QueryFocus(&self) -> Result<HWND> {
        Ok(unsafe { GetFocus() })
    }

    fn TranslateAccelerator(
        &self,
        _pmsg: *const windows::Win32::UI::WindowsAndMessaging::MSG,
    ) -> Result<()> {
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// COM class factory and DLL entry points
// ---------------------------------------------------------------------------------------------

#[implement(IClassFactory)]
struct Factory {
    kind: Kind,
}

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        punkouter: Ref<'_, windows::core::IUnknown>,
        riid: *const GUID,
        ppvobject: *mut *mut c_void,
    ) -> Result<()> {
        if !punkouter.is_null() {
            return Err(Error::from_hresult(CLASS_E_NOAGGREGATION));
        }
        if riid.is_null() || ppvobject.is_null() {
            return Err(Error::from_hresult(E_POINTER));
        }
        let unknown: windows::core::IUnknown = match self.kind {
            Kind::Thumbnail => ThumbnailHandler::default().into(),
            Kind::Preview => PreviewHandler::default().into(),
        };
        unsafe { unknown.query(riid, ppvobject) }.ok()
    }

    fn LockServer(&self, _flock: windows::core::BOOL) -> Result<()> {
        Ok(())
    }
}

#[no_mangle]
pub unsafe extern "system" fn DllCanUnloadNow() -> HRESULT {
    HRESULT(0)
}

#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(
    rclsid: *const GUID,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if rclsid.is_null() || riid.is_null() || ppv.is_null() {
        return E_POINTER;
    }
    let requested = *rclsid;
    let kind = if requested == clsid(Kind::Thumbnail) {
        Kind::Thumbnail
    } else if requested == clsid(Kind::Preview) {
        Kind::Preview
    } else {
        return CLASS_E_CLASSNOTAVAILABLE;
    };
    let factory: IClassFactory = Factory { kind }.into();
    let unknown = match factory.cast::<windows::core::IUnknown>() {
        Ok(unknown) => unknown,
        Err(error) => return error.code(),
    };
    unknown.query(riid, ppv)
}

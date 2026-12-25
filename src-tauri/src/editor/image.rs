//! Image signature payload decoding (P3.12.1).
//!
//! The P3.3a sign-off deferred image signatures to their own unit because their correctness
//! surface is real: colour space, `/SMask`, decode filters and a decompression-bomb guard. This
//! module is that surface. It accepts **PNG and JPEG only**, reads the header before decoding so a
//! huge claim is refused without allocating it, normalises every colour model to 8-bit RGB
//! (`to_rgba8`), and keeps alpha as a separate soft-mask plane rather than dropping it.
//!
//! The PDF writer (`lopdf_write::image_annotation_dictionary`) consumes the decoded planes; nothing
//! in this module touches `lopdf`.

use std::io::Cursor;

use base64::Engine as _;
use image::{ImageFormat, ImageReader};

use crate::model::AppError;

/// Largest base64 payload accepted, before decoding. Sixteen megabytes is generous for a signature
/// image and bounded so a malformed blob cannot exhaust memory through allocation alone.
pub const MAX_ENCODED_BYTES: usize = 16 * 1024 * 1024;

/// Largest decoded pixel count accepted. A 16-megapixel cap covers a phone photograph while
/// refusing a declared 5000x5000 bomb before it is decoded.
pub const MAX_PIXELS: u64 = 16_000_000;

/// Largest single axis accepted. Checked as well as the area so a long thin strip cannot pass the
/// pixel budget while producing absurd row sizes.
pub const MAX_DIMENSION: u32 = 12_000;

/// Decoded 8-bit RGB image with an optional alpha plane.
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
    pub alpha: Option<Vec<u8>>,
}

/// The image payload carried inside an annotation blob.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct ImagePayload {
    pub mime: String,
    pub data: String,
}

/// Decodes a base64 PNG or JPEG into tightly packed RGB (plus alpha when present).
pub fn decode(mime: &str, encoded: &str) -> Result<DecodedImage, AppError> {
    let format = match mime {
        "image/png" => ImageFormat::Png,
        "image/jpeg" => ImageFormat::Jpeg,
        other => {
            return Err(AppError::Other(format!(
                "an image signature must be a PNG or JPEG, got {other:?}"
            )))
        }
    };

    let encoded = encoded.trim();
    if encoded.is_empty() {
        return Err(AppError::Other(
            "the image signature carries no image data".to_string(),
        ));
    }
    if encoded.len() > MAX_ENCODED_BYTES {
        return Err(AppError::Other(format!(
            "the image is too large: {} encoded bytes exceeds the {MAX_ENCODED_BYTES} byte budget",
            encoded.len()
        )));
    }

    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|error| {
            AppError::Other(format!("the image payload is not valid base64: {error}"))
        })?;
    if bytes.len() > MAX_ENCODED_BYTES {
        return Err(AppError::Other(format!(
            "the image is too large: {} bytes exceeds the {MAX_ENCODED_BYTES} byte budget",
            bytes.len()
        )));
    }

    // Read the dimensions from the header before decoding. `into_dimensions` parses the header
    // only, so a declared bomb is refused without allocating its pixels.
    let dimensions = ImageReader::with_format(Cursor::new(&bytes), format)
        .into_dimensions()
        .map_err(|error| {
            AppError::Other(format!(
                "the image could not be decoded as a PNG/JPEG: {error}"
            ))
        })?;
    let (width, height) = dimensions;
    if width == 0 || height == 0 {
        return Err(AppError::Other(
            "the image has no pixels (zero width or height)".to_string(),
        ));
    }
    if width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(AppError::Other(format!(
            "the image is too large: {width}x{height} exceeds the {MAX_DIMENSION}px dimension \
             limit"
        )));
    }
    let pixels = u64::from(width) * u64::from(height);
    if pixels > MAX_PIXELS {
        return Err(AppError::Other(format!(
            "the image has too many pixels: {pixels} exceeds the {MAX_PIXELS} pixel budget"
        )));
    }

    let decoded = ImageReader::with_format(Cursor::new(&bytes), format)
        .decode()
        .map_err(|error| AppError::Other(format!("the image could not be decoded: {error}")))?;
    // `to_rgba8` normalises greyscale, palette, 16-bit and CMYK inputs into one 8-bit sRGB layout,
    // so the PDF colour space below is always DeviceRGB rather than whatever the source used.
    let rgba = decoded.to_rgba8();
    let raw = rgba.as_raw();
    let mut rgb = Vec::with_capacity(pixels as usize * 3);
    let mut alpha = Vec::with_capacity(pixels as usize);
    let mut has_alpha = false;
    for chunk in raw.chunks_exact(4) {
        rgb.extend_from_slice(&chunk[..3]);
        alpha.push(chunk[3]);
        if chunk[3] != 255 {
            has_alpha = true;
        }
    }

    Ok(DecodedImage {
        width,
        height,
        rgb,
        alpha: if has_alpha { Some(alpha) } else { None },
    })
}

//! Barcode field encoding (P3.12.3).
//!
//! A barcode field is a real AcroForm widget whose `/AP /N` is a Form XObject drawing the
//! barcode modules. This module turns the field's data into a module grid and then into that
//! appearance stream. Encoding only — this phase has no decoding path (design D4/D10).

use barcodes::common::traits::BarcodeEncoder;
use barcodes::common::types::BarcodeOutput;
use barcodes::twod::pdf417::Pdf417;
use barcodes::twod::qrcode::{EncodeTextOptions, QrCode, QrCodeEcc, Version};
use lopdf::content::{Content, Operation};
use lopdf::{Object, Stream};

use crate::model::AppError;

/// Largest payload accepted for a barcode field, in UTF-8 bytes.
///
/// Bounded on purpose: a QR symbol can hold about 2.3 KB at medium error correction and PDF417
/// encodes roughly 1 KB of bytes, so 1024 keeps both symbologies inside their own limits and
/// refuses an accidental paste before any work is done.
pub const MAX_DATA_BYTES: usize = 1024;

/// The barcode symbologies this build can write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Symbology {
    Qr,
    Pdf417,
}

impl Symbology {
    /// Maps a Prepare Form `field_type` to its symbology.
    pub fn from_field_type(field_type: &str) -> Option<Self> {
        match field_type {
            "barcode-qr" => Some(Symbology::Qr),
            "barcode-pdf417" => Some(Symbology::Pdf417),
            _ => None,
        }
    }

    /// The marker written under `/DocuProBarcode` and reported by [`FormField::barcode`].
    ///
    /// [`FormField::barcode`]: crate::editor::forms::FormField::barcode
    pub fn marker(self) -> &'static str {
        match self {
            Symbology::Qr => "qr",
            Symbology::Pdf417 => "pdf417",
        }
    }

    /// The quiet zone in modules: 4 for QR (ISO/IEC 18004), 2 for PDF417 (ISO/IEC 15438).
    pub fn quiet_zone(self) -> usize {
        match self {
            Symbology::Qr => 4,
            Symbology::Pdf417 => 2,
        }
    }
}

/// A barcode module grid, row-major, `true` = dark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarcodeMatrix {
    pub width: usize,
    pub height: usize,
    pub modules: Vec<bool>,
}

/// Encodes `data` into a barcode module grid.
pub fn encode(symbology: Symbology, data: &str) -> Result<BarcodeMatrix, AppError> {
    if data.trim().is_empty() {
        return Err(AppError::Other(
            "a barcode field needs data to encode".to_string(),
        ));
    }
    if data.len() > MAX_DATA_BYTES {
        return Err(AppError::Other(format!(
            "the barcode data is too long: {} bytes exceeds the {MAX_DATA_BYTES} byte limit",
            data.len()
        )));
    }
    match symbology {
        Symbology::Qr => encode_qr(data),
        Symbology::Pdf417 => encode_pdf417(data),
    }
}

fn encode_qr(data: &str) -> Result<BarcodeMatrix, AppError> {
    let mut out = vec![0u8; Version::MAX.buffer_len()];
    let mut temp = vec![0u8; Version::MAX.buffer_len()];
    let qr = QrCode::encode_text(
        data,
        &mut temp,
        &mut out,
        EncodeTextOptions {
            ecl: QrCodeEcc::Medium,
            minversion: Version::MIN,
            maxversion: Version::MAX,
            mask: None,
            boostecl: true,
        },
    )
    .map_err(|_| {
        AppError::Other(
            "the data does not fit in a QR barcode at medium error correction".to_string(),
        )
    })?;
    let size = qr.size() as usize;
    let mut modules = Vec::with_capacity(size * size);
    for y in 0..size {
        for x in 0..size {
            modules.push(qr.get_module(x as i32, y as i32));
        }
    }
    Ok(BarcodeMatrix {
        width: size,
        height: size,
        modules,
    })
}

fn encode_pdf417(data: &str) -> Result<BarcodeMatrix, AppError> {
    let output = Pdf417::encode(data)
        .map_err(|_| AppError::Other("the data does not fit in a PDF417 barcode".to_string()))?;
    let BarcodeOutput::Matrix(matrix) = output else {
        return Err(AppError::Other(
            "the PDF417 encoder returned a non-matrix symbol".to_string(),
        ));
    };
    let mut modules = Vec::with_capacity(matrix.width * matrix.height);
    for row in &matrix.modules {
        modules.extend_from_slice(row);
    }
    Ok(BarcodeMatrix {
        width: matrix.width,
        height: matrix.height,
        modules,
    })
}

/// Builds the `/AP /N` Form XObject that draws `matrix` inside a `width` × `height` box.
///
/// The modules are drawn as black rectangles scaled uniformly to fit, centred, with the
/// symbology's quiet zone left white inside the box so a scanner can find the symbol.
pub fn appearance(symbology: Symbology, matrix: &BarcodeMatrix, width: f32, height: f32) -> Stream {
    let quiet = symbology.quiet_zone() as f32;
    let grid_width = matrix.width as f32 + 2.0 * quiet;
    let grid_height = matrix.height as f32 + 2.0 * quiet;
    let scale = (width / grid_width).min(height / grid_height);
    let origin_x = (width - grid_width * scale) / 2.0 + quiet * scale;
    let origin_y = (height - grid_height * scale) / 2.0 + quiet * scale;

    let mut operations = vec![
        Operation::new("q", vec![]),
        Operation::new("rg", vec![1.into(), 1.into(), 1.into()]),
        Operation::new(
            "re",
            vec![
                Object::Real(0.0),
                Object::Real(0.0),
                Object::Real(width),
                Object::Real(height),
            ],
        ),
        Operation::new("f", vec![]),
        Operation::new("rg", vec![0.into(), 0.into(), 0.into()]),
    ];
    for row in 0..matrix.height {
        let y = origin_y + (matrix.height - 1 - row) as f32 * scale;
        let mut column = 0;
        while column < matrix.width {
            if !matrix.modules[row * matrix.width + column] {
                column += 1;
                continue;
            }
            let start = column;
            while column < matrix.width && matrix.modules[row * matrix.width + column] {
                column += 1;
            }
            operations.push(Operation::new(
                "re",
                vec![
                    Object::Real(origin_x + start as f32 * scale),
                    Object::Real(y),
                    Object::Real((column - start) as f32 * scale),
                    Object::Real(scale),
                ],
            ));
            operations.push(Operation::new("f", vec![]));
        }
    }
    operations.push(Operation::new("Q", vec![]));

    let content = Content { operations };
    let mut stream = Stream::new(
        lopdf::Dictionary::new(),
        content.encode().unwrap_or_default(),
    );
    stream.dict.set("Type", Object::Name(b"XObject".to_vec()));
    stream.dict.set("Subtype", Object::Name(b"Form".to_vec()));
    stream.dict.set(
        "BBox",
        Object::Array(vec![
            Object::Real(0.0),
            Object::Real(0.0),
            Object::Real(width),
            Object::Real(height),
        ]),
    );
    stream
}

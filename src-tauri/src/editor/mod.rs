//! The P2 editing seam (P2-D1). Commands delegate here; no editing logic lives
//! in the Tauri command layer.

pub mod accessibility;
pub mod afm;
pub mod annotate;
pub mod barcode;
pub mod cid;
pub mod comment_summary;
pub mod compare;
pub mod compress;
pub mod detect;
pub mod embed;
pub mod events;
pub mod export;
pub mod forms;
pub mod gc;
pub mod geometry;
pub mod image;
pub mod lopdf_write;
pub mod migrate;
pub mod object_gc;
pub mod ocralayer;
pub mod ocrgeom;
pub mod pages;
pub mod pdfa;
pub mod protect;
pub mod redact;
pub mod reflow;
pub mod runmetrics;
pub mod sanitize;
pub mod save;
pub mod session;
pub mod signature;
pub mod substitute;
#[cfg(any(test, feature = "testfixtures"))]
pub mod testpdf;
pub mod textedit;
pub mod textlocate;
pub mod xfdf;

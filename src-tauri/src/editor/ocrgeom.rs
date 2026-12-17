//! Pixel↔PDF coordinate mapping for the recognised-text layer (P3.8.2, P3.8.3).
//!
//! PDF user space has its origin bottom-left with +y up, in points. A rendered page raster
//! has its origin top-left with +y down, in integer pixels at a `scale`. The page's
//! `/Rotate` turns the raster; the four rows implemented here are the table measured in
//! `docs/P3.8.2-coordinate-mapping-DESIGN.md` §2.

use crate::editor::geometry::{point_to_pdf, PdfRect, Point2};

/// A rectangle in page-raster pixels, origin top-left, +y down.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PixelRect {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

/// The rotation the page actually displays: normalised to 0/90/180/270, with anything that
/// is not a quarter turn treated as upright (measured: PDFium ignores it).
pub fn upright_rotation(rotation: i64) -> i64 {
    let normalised = rotation.rem_euclid(360);
    if normalised % 90 == 0 {
        normalised
    } else {
        0
    }
}

/// Maps a page-raster pixel at `scale` to a PDF user-space point.
///
/// The rotation is applied to the pixel first, giving the unrotated raster pixel relative to the
/// box's top-left; the y flip then goes through `geometry::point_to_pdf`, the module's one flip.
pub fn pixel_to_pdf(page_box: PdfRect, rotation: i64, scale: f32, pixel: (f32, f32)) -> Point2 {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let box_ = page_box.normalised();
    let width = box_.width() * scale;
    let height = box_.height() * scale;
    let (ux, uy) = match upright_rotation(rotation) {
        90 => (pixel.1, height - pixel.0),
        180 => (width - pixel.0, height - pixel.1),
        270 => (width - pixel.1, pixel.0),
        _ => pixel,
    };
    let local = point_to_pdf(ux, uy, scale, height / scale);
    Point2::new(box_.x0 + local.0, box_.y0 + local.1)
}

/// Maps a PDF user-space point to a page-raster pixel.
///
/// The raster's own integer dimensions (`Rw × Rh`) are the frame, not `W·scale`: the
/// raster is an integer and the page box is a float.
pub fn pdf_to_pixel(
    page_box: PdfRect,
    rotation: i64,
    raster: (u32, u32),
    point: Point2,
) -> (f32, f32) {
    let box_ = page_box.normalised();
    let width = box_.width();
    let height = box_.height();
    let rw = raster.0 as f32;
    let rh = raster.1 as f32;
    if width <= 0.0 || height <= 0.0 || rw <= 0.0 || rh <= 0.0 {
        return (0.0, 0.0);
    }
    match upright_rotation(rotation) {
        90 => (
            (point.y - box_.y0) * rw / height,
            (point.x - box_.x0) * rh / width,
        ),
        180 => (
            (box_.x1 - point.x) * rw / width,
            (point.y - box_.y0) * rh / height,
        ),
        270 => (
            (box_.y1 - point.y) * rw / height,
            (box_.x1 - point.x) * rh / width,
        ),
        _ => (
            (point.x - box_.x0) * rw / width,
            (box_.y1 - point.y) * rh / height,
        ),
    }
}

/// Maps a page-raster rect (half-open edges in pixel coordinates) to a normalised PDF rect.
pub fn pixel_rect_to_pdf(page_box: PdfRect, rotation: i64, scale: f32, rect: PixelRect) -> PdfRect {
    let a = pixel_to_pdf(page_box, rotation, scale, (rect.x0, rect.y0));
    let b = pixel_to_pdf(page_box, rotation, scale, (rect.x1, rect.y1));
    PdfRect {
        x0: a.x.min(b.x),
        y0: a.y.min(b.y),
        x1: a.x.max(b.x),
        y1: a.y.max(b.y),
    }
}

/// Maps a PDF rect to a normalised page-raster rect.
pub fn pdf_rect_to_pixel(
    page_box: PdfRect,
    rotation: i64,
    raster: (u32, u32),
    rect: PdfRect,
) -> PixelRect {
    let rect = rect.normalised();
    let a = pdf_to_pixel(page_box, rotation, raster, Point2::new(rect.x0, rect.y0));
    let b = pdf_to_pixel(page_box, rotation, raster, Point2::new(rect.x1, rect.y1));
    PixelRect {
        x0: a.0.min(b.0),
        y0: a.1.min(b.1),
        x1: a.0.max(b.0),
        y1: a.1.max(b.1),
    }
}

/// A viewport pixel in a scrolled page view to the page-raster pixel under it.
pub fn scrolled_pixel_to_page_pixel(scroll: (f32, f32), viewport: (f32, f32)) -> (f32, f32) {
    (viewport.0 + scroll.0, viewport.1 + scroll.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page() -> PdfRect {
        PdfRect {
            x0: 0.0,
            y0: 0.0,
            x1: 200.0,
            y1: 300.0,
        }
    }

    fn raster_for(rotation: i64, scale: f32) -> (u32, u32) {
        let (w, h) = (200.0 * scale, 300.0 * scale);
        match upright_rotation(rotation) {
            90 | 270 => (h.round() as u32, w.round() as u32),
            _ => (w.round() as u32, h.round() as u32),
        }
    }

    fn close(actual: f32, expected: f32, tolerance: f32, what: &str) {
        assert!(
            (actual - expected).abs() <= tolerance,
            "{what}: expected {expected}, got {actual} (tolerance {tolerance})"
        );
    }

    /// The four rows of P3.8.2 §2, measured through the renderer on a 200×300 page with a
    /// PDF rect at 120..130 × 140..170. Ink is half-open: measured ink x 120..129 is
    /// [120, 130).
    #[test]
    fn the_four_rotation_rows_match_the_measured_ink() {
        let rect = PdfRect {
            x0: 120.0,
            y0: 140.0,
            x1: 130.0,
            y1: 170.0,
        };
        let rows = [
            (0, (120.0, 130.0, 130.0, 160.0)),
            (90, (140.0, 120.0, 170.0, 130.0)),
            (180, (70.0, 140.0, 80.0, 170.0)),
            (270, (130.0, 70.0, 160.0, 80.0)),
        ];
        for (rotation, expected) in rows {
            let raster = raster_for(rotation, 1.0);
            let mapped = pdf_rect_to_pixel(page(), rotation, raster, rect);
            close(
                mapped.x0,
                expected.0,
                1e-3,
                &format!("rot {rotation} ink x0"),
            );
            close(
                mapped.y0,
                expected.1,
                1e-3,
                &format!("rot {rotation} ink y0"),
            );
            close(
                mapped.x1,
                expected.2,
                1e-3,
                &format!("rot {rotation} ink x1"),
            );
            close(
                mapped.y1,
                expected.3,
                1e-3,
                &format!("rot {rotation} ink y1"),
            );

            let back = pixel_rect_to_pdf(
                page(),
                rotation,
                1.0,
                PixelRect {
                    x0: expected.0,
                    y0: expected.1,
                    x1: expected.2,
                    y1: expected.3,
                },
            );
            close(back.x0, rect.x0, 1e-3, &format!("rot {rotation} back x0"));
            close(back.y0, rect.y0, 1e-3, &format!("rot {rotation} back y0"));
            close(back.x1, rect.x1, 1e-3, &format!("rot {rotation} back x1"));
            close(back.y1, rect.y1, 1e-3, &format!("rot {rotation} back y1"));
        }
    }

    #[test]
    fn zoom_does_not_move_a_pdf_point() {
        for rotation in [0, 90, 180, 270] {
            let reference = pixel_to_pdf(page(), rotation, 1.0, (40.0, 60.0));
            for scale in [0.5_f32, 1.0, 2.0, 3.0, 0.75] {
                let scaled = pixel_to_pdf(page(), rotation, scale, (40.0 * scale, 60.0 * scale));
                close(
                    scaled.x,
                    reference.x,
                    1e-3,
                    &format!("rot {rotation} x at {scale}"),
                );
                close(
                    scaled.y,
                    reference.y,
                    1e-3,
                    &format!("rot {rotation} y at {scale}"),
                );
            }
        }
    }

    #[test]
    fn the_inverse_is_built_from_the_integer_raster_dims() {
        // 101 pt at scale 0.75 is 75.75; the raster PDFium returns is 76 pixels. Deriving
        // the box from W·scale would put the right edge at 75.75, a different pixel.
        let box_ = PdfRect {
            x0: 0.0,
            y0: 0.0,
            x1: 101.0,
            y1: 101.0,
        };
        let raster = (76, 76);
        let (rx, ry) = pdf_to_pixel(box_, 0, raster, Point2::new(101.0, 101.0));
        assert_eq!(rx, 76.0, "the right edge is the raster's own last edge");
        assert_eq!(ry, 0.0, "the PDF top is the raster's y=0");
    }

    #[test]
    fn a_non_quarter_turn_is_treated_as_upright() {
        assert_eq!(upright_rotation(0), 0);
        assert_eq!(upright_rotation(360), 0);
        assert_eq!(upright_rotation(450), 90);
        assert_eq!(upright_rotation(-90), 270);
        assert_eq!(upright_rotation(540), 180);
        for value in [45, 89, 91, 135, -45, 315] {
            assert_eq!(upright_rotation(value), 0, "{value} is not a quarter turn");
            assert_eq!(
                pixel_to_pdf(page(), value, 1.0, (10.0, 20.0)),
                pixel_to_pdf(page(), 0, 1.0, (10.0, 20.0))
            );
        }
    }

    #[test]
    fn the_accuracy_bound_holds_on_a_round_trip() {
        for rotation in [0, 90, 180, 270] {
            for scale in [0.5_f32, 1.0, 2.0, 3.0] {
                let raster = raster_for(rotation, scale);
                for pixel in [
                    (0.0, 0.0),
                    (12.5, 37.25),
                    (raster.0 as f32, raster.1 as f32),
                ] {
                    let pdf = pixel_to_pdf(page(), rotation, scale, pixel);
                    let back = pdf_to_pixel(page(), rotation, raster, pdf);
                    assert!(
                        (back.0 - pixel.0).abs() <= 0.5 + 1e-3
                            && (back.1 - pixel.1).abs() <= 0.5 + 1e-3,
                        "rot {rotation} scale {scale}: pixel {pixel:?} came back {back:?} \
                         (bound is ±0.5 px)"
                    );
                }
            }
        }
    }

    #[test]
    fn a_scrolled_view_reaches_the_same_pdf_point() {
        let page_pixel = scrolled_pixel_to_page_pixel((10.0, 20.0), (30.0, 50.0));
        assert_eq!(page_pixel, (40.0, 70.0));
        let through_scroll = pixel_to_pdf(page(), 0, 2.0, page_pixel);
        let direct = pixel_to_pdf(page(), 0, 2.0, (40.0, 70.0));
        assert_eq!(through_scroll, direct);
    }
}

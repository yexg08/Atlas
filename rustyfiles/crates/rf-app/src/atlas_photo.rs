//! the simple edits of the photo viewer (the original file is never written over)

use std::path::Path;

use image::{ImageFormat, RgbaImage, imageops};

const MOST_BYTES: u64 = 40 * 1024 * 1024;
const MOST_SIDE: u32 = 12_000;

pub fn open(path: &Path) -> Result<RgbaImage, String> {
    let meta = std::fs::metadata(path).map_err(|_| "No se pudo leer la imagen.")?;
    if !meta.is_file() || meta.len() > MOST_BYTES {
        return Err("La imagen pesa más de 40 MB.".into());
    }
    let mut reader = image::ImageReader::open(path).and_then(|reader| reader.with_guessed_format()).map_err(|_| "No se pudo leer la imagen.")?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MOST_SIDE);
    limits.max_image_height = Some(MOST_SIDE);
    limits.max_alloc = Some(512 * 1024 * 1024);
    reader.limits(limits);
    reader.decode().map(image::DynamicImage::into_rgba8).map_err(|_| "Ese formato no se puede abrir o la imagen es demasiado grande.".into())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edit {
    TurnRight,
    TurnLeft,
    FlipAcross,
    FlipDown,
    /// left and top and width and height in pixels of the image
    Crop(u32, u32, u32, u32),
    /// percent of the current size
    Resize(u32),
}

pub fn apply(picture: &RgbaImage, edit: Edit) -> RgbaImage {
    match edit {
        Edit::TurnRight => imageops::rotate90(picture),
        Edit::TurnLeft => imageops::rotate270(picture),
        Edit::FlipAcross => imageops::flip_horizontal(picture),
        Edit::FlipDown => imageops::flip_vertical(picture),
        Edit::Crop(left, top, width, height) => {
            let (all_width, all_height) = picture.dimensions();
            let left = left.min(all_width.saturating_sub(1));
            let top = top.min(all_height.saturating_sub(1));
            imageops::crop_imm(picture, left, top, width.clamp(1, all_width - left), height.clamp(1, all_height - top)).to_image()
        }
        Edit::Resize(percent) => {
            let side = |value: u32| ((u64::from(value) * u64::from(percent.clamp(5, 400)) / 100) as u32).clamp(1, MOST_SIDE);
            imageops::resize(picture, side(picture.width()), side(picture.height()), imageops::FilterType::Lanczos3)
        }
    }
}

/// saves in the format of the extension (PNG when it is not one of the three)
pub fn save(picture: &RgbaImage, path: &Path) -> Result<(), String> {
    let extension = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
    let failed = |error: image::ImageError| format!("No se pudo guardar. {error}");
    match extension.as_deref() {
        // jpeg has no transparency
        Some("jpg" | "jpeg") => image::DynamicImage::ImageRgba8(picture.clone()).into_rgb8().save_with_format(path, ImageFormat::Jpeg).map_err(failed),
        Some("webp") => picture.save_with_format(path, ImageFormat::WebP).map_err(failed),
        _ => picture.save_with_format(path, ImageFormat::Png).map_err(failed),
    }
}

/// the selection dragged over a shown image as pixels of the real one
///
/// `shown` is the size on screen and the two points are inside it
pub fn selected(real: (u32, u32), shown: (f32, f32), from: (f32, f32), to: (f32, f32)) -> Option<(u32, u32, u32, u32)> {
    if shown.0 < 1.0 || shown.1 < 1.0 {
        return None;
    }
    let pixel = |value: f32, shown: f32, real: u32| ((value / shown).clamp(0.0, 1.0) * real as f32).round() as u32;
    let (left, right) = (pixel(from.0.min(to.0), shown.0, real.0), pixel(from.0.max(to.0), shown.0, real.0));
    let (top, bottom) = (pixel(from.1.min(to.1), shown.1, real.1), pixel(from.1.max(to.1), shown.1, real.1));
    (right > left + 1 && bottom > top + 1).then_some((left, top, right - left, bottom - top))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture() -> RgbaImage {
        RgbaImage::from_fn(4, 2, |x, y| image::Rgba([x as u8, y as u8, 0, 255]))
    }

    #[test]
    fn atlas_photo_edits_change_size_and_order() {
        assert_eq!(apply(&picture(), Edit::TurnRight).dimensions(), (2, 4));
        assert_eq!(apply(&picture(), Edit::FlipAcross).get_pixel(0, 0).0, [3, 0, 0, 255]);
        assert_eq!(apply(&picture(), Edit::Crop(1, 0, 2, 2)).dimensions(), (2, 2));
        assert_eq!(apply(&picture(), Edit::Crop(9, 9, 9, 9)).dimensions(), (1, 1));
        assert_eq!(apply(&picture(), Edit::Resize(200)).dimensions(), (8, 4));
    }

    #[test]
    fn atlas_photo_maps_a_selection_to_pixels() {
        assert_eq!(selected((1000, 500), (500.0, 250.0), (300.0, 100.0), (100.0, 50.0)), Some((200, 100, 400, 100)));
        assert_eq!(selected((1000, 500), (500.0, 250.0), (10.0, 10.0), (10.0, 90.0)), None);
    }
}

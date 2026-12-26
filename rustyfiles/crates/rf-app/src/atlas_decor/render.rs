//! reading pictures and painting them (no windows here so it can be tested)
//!
//! pixels are BGRA with the color already multiplied by the alpha as Windows wants them
//! files can come from a friend so every size is bounded

use std::io::Cursor;
use std::path::Path;

use image::{AnimationDecoder, ImageDecoder, ImageFormat, RgbaImage};

const MOST_BYTES: u64 = 16 * 1024 * 1024;
const MOST_SIDE: u32 = 2048;
/// frames are kept no larger than this since no decoration is drawn bigger
const KEPT_SIDE: u32 = 512;
const MOST_FRAMES: usize = 240;
const MOST_MEMORY: usize = 64 * 1024 * 1024;

pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    pub delay_ms: u32,
}

pub struct Sprite {
    /// never empty
    pub frames: Vec<Frame>,
    pub natural: (u32, u32),
}

impl Sprite {
    pub fn is_animated(&self) -> bool {
        self.frames.len() > 1
    }

    /// the frame to show after `elapsed_ms` at `speed` percent
    pub fn frame_at(&self, elapsed_ms: u64, speed: u32) -> usize {
        let total: u64 = self.frames.iter().map(|frame| u64::from(frame.delay_ms)).sum();
        if self.frames.len() < 2 || total == 0 {
            return 0;
        }
        let mut left = elapsed_ms.saturating_mul(u64::from(speed)) / 100 % total;
        for (index, frame) in self.frames.iter().enumerate() {
            if left < u64::from(frame.delay_ms) {
                return index;
            }
            left -= u64::from(frame.delay_ms);
        }
        0
    }
}

pub fn read_limited(path: &Path) -> Result<Vec<u8>, String> {
    let meta = std::fs::metadata(path).map_err(|_| "No se pudo leer el archivo.")?;
    if !meta.is_file() || meta.len() > MOST_BYTES {
        return Err("La imagen pesa más de 16 MB.".into());
    }
    std::fs::read(path).map_err(|_| "No se pudo leer el archivo.".into())
}

fn format(bytes: &[u8]) -> Option<ImageFormat> {
    image::guess_format(bytes)
        .ok()
        .filter(|format| matches!(format, ImageFormat::Png | ImageFormat::Gif | ImageFormat::WebP | ImageFormat::Jpeg))
}

pub fn extension(bytes: &[u8]) -> Option<&'static str> {
    format(bytes).map(|format| match format {
        ImageFormat::Gif => "gif",
        ImageFormat::WebP => "webp",
        ImageFormat::Jpeg => "jpg",
        _ => "png",
    })
}

fn limits() -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MOST_SIDE);
    limits.max_image_height = Some(MOST_SIDE);
    limits.max_alloc = Some(128 * 1024 * 1024);
    limits
}

fn prepared(mut picture: RgbaImage, delay_ms: u32) -> Frame {
    let (width, height) = picture.dimensions();
    if width.max(height) > KEPT_SIDE {
        let scale = KEPT_SIDE as f32 / width.max(height) as f32;
        let side = |value: u32| ((value as f32 * scale).round() as u32).max(1);
        picture = image::imageops::resize(&picture, side(width), side(height), image::imageops::FilterType::Triangle);
    }
    let (width, height) = picture.dimensions();
    let mut pixels = picture.into_raw();
    for pixel in pixels.chunks_exact_mut(4) {
        let alpha = u32::from(pixel[3]);
        let multiplied = |channel: u8| ((u32::from(channel) * alpha + 127) / 255) as u8;
        let (r, g, b) = (multiplied(pixel[0]), multiplied(pixel[1]), multiplied(pixel[2]));
        pixel[0] = b;
        pixel[1] = g;
        pixel[2] = r;
    }
    Frame { width, height, pixels, delay_ms }
}

fn animation<'a>(decoder: impl AnimationDecoder<'a>) -> Result<Vec<Frame>, String> {
    let mut frames = Vec::new();
    let mut memory = 0;
    for frame in decoder.into_frames().take(MOST_FRAMES) {
        let frame = frame.map_err(|_| "La animación está dañada o es demasiado grande.")?;
        let (number, divisor) = frame.delay().numer_denom_ms();
        let delay = number / divisor.max(1);
        // browsers show a frame without a time for a tenth of a second
        let ready = prepared(frame.into_buffer(), if delay < 20 { 100 } else { delay });
        memory += ready.pixels.len();
        if memory > MOST_MEMORY {
            break;
        }
        frames.push(ready);
    }
    Ok(frames)
}

fn still(mut decoder: impl ImageDecoder) -> Result<Vec<Frame>, String> {
    decoder.set_limits(limits()).map_err(|_| "La imagen es demasiado grande.")?;
    let picture = image::DynamicImage::from_decoder(decoder).map_err(|_| "La imagen está dañada.")?;
    Ok(vec![prepared(picture.into_rgba8(), 0)])
}

pub fn decode(bytes: &[u8]) -> Result<Sprite, String> {
    const BROKEN: &str = "La imagen está dañada o es demasiado grande.";
    let kind = format(bytes).ok_or("Ese archivo no es PNG, GIF, WEBP ni JPEG.")?;
    let natural = image::ImageReader::with_format(Cursor::new(bytes), kind).into_dimensions().map_err(|_| BROKEN)?;
    if natural.0 > MOST_SIDE || natural.1 > MOST_SIDE {
        return Err("La imagen mide más de 2048 píxeles de lado.".into());
    }
    let frames = match kind {
        ImageFormat::Gif => {
            let mut decoder = image::codecs::gif::GifDecoder::new(Cursor::new(bytes)).map_err(|_| BROKEN)?;
            decoder.set_limits(limits()).map_err(|_| BROKEN)?;
            animation(decoder)?
        }
        ImageFormat::Png => {
            let decoder = image::codecs::png::PngDecoder::with_limits(Cursor::new(bytes), limits()).map_err(|_| BROKEN)?;
            if decoder.is_apng().map_err(|_| BROKEN)? {
                animation(decoder.apng().map_err(|_| BROKEN)?)?
            } else {
                still(decoder)?
            }
        }
        ImageFormat::WebP => {
            let mut decoder = image::codecs::webp::WebPDecoder::new(Cursor::new(bytes)).map_err(|_| BROKEN)?;
            if decoder.has_animation() {
                decoder.set_limits(limits()).map_err(|_| BROKEN)?;
                animation(decoder)?
            } else {
                still(decoder)?
            }
        }
        _ => still(image::codecs::jpeg::JpegDecoder::new(Cursor::new(bytes)).map_err(|_| BROKEN)?)?,
    };
    if frames.is_empty() {
        return Err(BROKEN.into());
    }
    Ok(Sprite { frames, natural })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub fn union(self, other: Rect) -> Rect {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        let right = (self.x + self.width).max(other.x + other.width);
        let bottom = (self.y + self.height).max(other.y + other.height);
        Rect { x, y, width: right - x, height: bottom - y }
    }
}

/// where a picture goes on the screen (centre and size in device pixels)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub rotation: f32,
    pub flip: bool,
    pub opacity: f32,
}

impl Pose {
    /// `item` over `island` on a screen of this scale
    pub fn of(item: &super::Item, island: Rect, scale: f32) -> Pose {
        let (width, height) = (item.width as f32 * scale, item.height as f32 * scale);
        Pose {
            x: island.x as f32 + item.x * island.width as f32,
            y: island.y as f32 - item.y as f32 * scale - height / 2.0,
            width,
            height,
            rotation: (item.rotation as f32).to_radians(),
            flip: item.flip,
            opacity: f32::from(item.opacity) / 100.0,
        }
    }

    /// the pixels the picture can touch once rotated
    pub fn bounds(&self) -> Rect {
        let (sin, cos) = self.rotation.sin_cos();
        let width = self.width * cos.abs() + self.height * sin.abs();
        let height = self.width * sin.abs() + self.height * cos.abs();
        let (left, top) = ((self.x - width / 2.0).floor() as i32, (self.y - height / 2.0).floor() as i32);
        let (right, bottom) = ((self.x + width / 2.0).ceil() as i32, (self.y + height / 2.0).ceil() as i32);
        Rect { x: left, y: top, width: (right - left).max(1), height: (bottom - top).max(1) }
    }
}

/// a transparent surface that starts at `area` on the screen
pub struct Canvas {
    pub area: Rect,
    pub pixels: Vec<u8>,
}

impl Canvas {
    /// `None` for an area too large to be a decoration
    pub fn new(area: Rect) -> Option<Canvas> {
        if !(1..=8192).contains(&area.width) || !(1..=2048).contains(&area.height) {
            return None;
        }
        Some(Canvas { area, pixels: vec![0; (area.width * area.height * 4) as usize] })
    }

    /// copies a small frame at a whole position (much cheaper than `draw`)
    pub fn stamp(&mut self, frame: &Frame, x: i32, y: i32, opacity: f32) {
        let strength = (opacity.clamp(0.0, 1.0) * 256.0) as u32;
        let (left, top) = (x - self.area.x, y - self.area.y);
        for row in 0..frame.height as i32 {
            let target_row = top + row;
            if !(0..self.area.height).contains(&target_row) {
                continue;
            }
            for column in 0..frame.width as i32 {
                let target_column = left + column;
                if !(0..self.area.width).contains(&target_column) {
                    continue;
                }
                let from = ((row as u32 * frame.width + column as u32) * 4) as usize;
                let to = ((target_row * self.area.width + target_column) * 4) as usize;
                let (Some(source), Some(target)) = (frame.pixels.get(from..from + 4), self.pixels.get_mut(to..to + 4)) else { continue };
                let alpha = u32::from(source[3]) * strength / 256;
                if alpha == 0 {
                    continue;
                }
                for (value, source) in target.iter_mut().zip(source) {
                    *value = (u32::from(*source) * strength / 256 + u32::from(*value) * (255 - alpha) / 255).min(255) as u8;
                }
            }
        }
    }

    /// paints a frame with smooth scaling and rotation over what is there
    pub fn draw(&mut self, frame: &Frame, pose: &Pose) {
        let bounds = pose.bounds();
        let (sin, cos) = pose.rotation.sin_cos();
        let (from_x, to_x) = ((bounds.x - self.area.x).max(0), (bounds.x + bounds.width - self.area.x).min(self.area.width));
        let (from_y, to_y) = ((bounds.y - self.area.y).max(0), (bounds.y + bounds.height - self.area.y).min(self.area.height));
        let (width, height) = (frame.width as i64, frame.height as i64);
        let at = |x: i64, y: i64| {
            let start = ((y.clamp(0, height - 1) * width + x.clamp(0, width - 1)) * 4) as usize;
            frame.pixels.get(start..start + 4)
        };
        for row in from_y..to_y {
            for column in from_x..to_x {
                let dx = (self.area.x + column) as f32 + 0.5 - pose.x;
                let dy = (self.area.y + row) as f32 + 0.5 - pose.y;
                // back to the picture before it was rotated
                let (u, v) = (dx * cos + dy * sin, dy * cos - dx * sin);
                if u.abs() > pose.width / 2.0 || v.abs() > pose.height / 2.0 {
                    continue;
                }
                let mut across = u / pose.width + 0.5;
                if pose.flip {
                    across = 1.0 - across;
                }
                let x = across * width as f32 - 0.5;
                let y = (v / pose.height + 0.5) * height as f32 - 0.5;
                let (left, top) = (x.floor(), y.floor());
                let (part_x, part_y) = (x - left, y - top);
                let (left, top) = (left as i64, top as i64);
                let (Some(a), Some(b), Some(c), Some(d)) =
                    (at(left, top), at(left + 1, top), at(left, top + 1), at(left + 1, top + 1))
                else {
                    continue;
                };
                let start = ((row * self.area.width + column) * 4) as usize;
                let Some(target) = self.pixels.get_mut(start..start + 4) else { continue };
                let mut source = [0.0_f32; 4];
                for (channel, value) in source.iter_mut().enumerate() {
                    let upper = f32::from(a[channel]) * (1.0 - part_x) + f32::from(b[channel]) * part_x;
                    let lower = f32::from(c[channel]) * (1.0 - part_x) + f32::from(d[channel]) * part_x;
                    *value = (upper * (1.0 - part_y) + lower * part_y) * pose.opacity;
                }
                let under = 1.0 - source[3] / 255.0;
                for (channel, value) in target.iter_mut().enumerate() {
                    *value = (source[channel] + f32::from(*value) * under).round().min(255.0) as u8;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::Item;

    fn png(picture: &RgbaImage) -> Vec<u8> {
        let mut bytes = Vec::new();
        picture.write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png).unwrap();
        bytes
    }

    #[test]
    fn atlas_decor_reads_pictures_as_multiplied_bgra() {
        let picture = RgbaImage::from_pixel(4, 2, image::Rgba([200, 100, 50, 128]));
        let sprite = decode(&png(&picture)).unwrap();
        assert_eq!((sprite.natural, sprite.frames.len()), ((4, 2), 1));
        assert_eq!(&sprite.frames[0].pixels[..4], &[25, 50, 100, 128]);
        assert!(decode(b"not a picture").is_err());
        assert_eq!(extension(&png(&picture)), Some("png"));
    }

    #[test]
    fn atlas_decor_places_a_picture_over_its_island() {
        let island = Rect { x: 600, y: 1000, width: 600, height: 56 };
        let item = Item { x: 0.5, y: 0, width: 40, height: 20, ..Item::default() };
        let pose = Pose::of(&item, island, 1.5);
        assert_eq!((pose.x, pose.y, pose.width, pose.height), (900.0, 985.0, 60.0, 30.0));
        assert_eq!(pose.bounds(), Rect { x: 870, y: 970, width: 60, height: 30 });
    }

    #[test]
    fn atlas_decor_paints_inside_the_picture_only() {
        let sprite = decode(&png(&RgbaImage::from_pixel(8, 8, image::Rgba([255, 0, 0, 255])))).unwrap();
        let mut canvas = Canvas::new(Rect { x: 0, y: 0, width: 20, height: 20 }).unwrap();
        let pose = Pose { x: 10.0, y: 10.0, width: 10.0, height: 10.0, rotation: 0.0, flip: false, opacity: 0.5 };
        canvas.draw(&sprite.frames[0], &pose);
        let pixel = |x: usize, y: usize| &canvas.pixels[(y * 20 + x) * 4..(y * 20 + x) * 4 + 4];
        assert_eq!(pixel(10, 10), [0, 0, 128, 128]);
        assert_eq!(pixel(2, 2), [0, 0, 0, 0]);
        assert!(Canvas::new(Rect { x: 0, y: 0, width: 100_000, height: 10 }).is_none());
    }

    #[test]
    fn atlas_decor_picks_the_frame_by_time_and_speed() {
        let frame = || Frame { width: 1, height: 1, pixels: vec![0; 4], delay_ms: 100 };
        let sprite = Sprite { frames: vec![frame(), frame(), frame()], natural: (1, 1) };
        assert_eq!(sprite.frame_at(0, 100), 0);
        assert_eq!(sprite.frame_at(150, 100), 1);
        assert_eq!(sprite.frame_at(150, 200), 0);
        assert_eq!(sprite.frame_at(250, 100), 2);
    }
}

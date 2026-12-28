//! small pictures of the clips (made once and kept on disk)

use std::path::{Path, PathBuf};
use std::sync::Arc;

use clips_core::SECOND;
use clips_core::library::Clip;
use clips_media::read::{Picture, VideoReader, movie};
use gpui::RenderImage;

pub const SMALL: (u32, u32) = (384, 216);

/// what a card of the library shows
#[derive(Clone)]
pub struct Cover {
    pub picture: Option<Arc<RenderImage>>,
    /// length in seconds (`None` for a file that cannot be read)
    pub length: Option<f64>,
}

pub fn rendered(picture: Picture) -> Option<Arc<RenderImage>> {
    let pixels = image::RgbaImage::from_raw(picture.width, picture.height, picture.pixels)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
}

/// where the small picture of a clip is kept (another size or date is another picture)
fn kept(clip: &Clip) -> Option<PathBuf> {
    let name = format!("{}|{}|{}", clip.path.display(), clip.size, clip.saved).to_lowercase();
    let mark = name.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
    std::env::var_os("LOCALAPPDATA").map(|root| PathBuf::from(root).join("Atlas").join("Clips").join(format!("{mark:016x}.jpg")))
}

fn swapped(mut pixels: image::RgbaImage) -> image::RgbaImage {
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    pixels
}

pub fn cover(clip: &Clip) -> Cover {
    let length = movie(&clip.path).ok().map(|movie| movie.length as f64 / SECOND as f64);
    let Some(length) = length else { return Cover { picture: None, length: None } };
    let kept = kept(clip);
    if let Some(pixels) = kept.as_ref().and_then(|path| image::open(path).ok()) {
        let picture = Arc::new(RenderImage::new(vec![image::Frame::new(swapped(pixels.into_rgba8()))]));
        return Cover { picture: Some(picture), length: Some(length) };
    }
    // what the person wanted to keep is near the end
    let at = (length * 0.6 * SECOND as f64) as i64;
    let picture = clips_media::prepare().and_then(|()| VideoReader::open(&clip.path, SMALL)).and_then(|mut reader| reader.at(at)).ok().flatten();
    if let (Some(path), Some(picture)) = (&kept, &picture)
        && let Some(pixels) = image::RgbaImage::from_raw(picture.width, picture.height, picture.pixels.clone())
    {
        let _ = path.parent().map(std::fs::create_dir_all);
        let _ = image::DynamicImage::ImageRgba8(swapped(pixels)).into_rgb8().save_with_format(path, image::ImageFormat::Jpeg);
    }
    Cover { picture: picture.and_then(rendered), length: Some(length) }
}

/// removes small pictures nobody used in two months
pub fn tidy() {
    let Some(folder) = std::env::var_os("LOCALAPPDATA").map(|root| PathBuf::from(root).join("Atlas").join("Clips")) else { return };
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let old = entry.metadata().and_then(|meta| meta.accessed().or_else(|_| meta.modified())).ok().and_then(|at| at.elapsed().ok()).is_some_and(|age| age.as_secs() > 60 * 86_400);
        if old && entry.path().extension().is_some_and(|kind| kind == "jpg") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// pictures along a clip for the strip under the player
pub fn strip(path: &Path, length: i64, count: usize, mut each: impl FnMut(usize, Arc<RenderImage>) -> bool) {
    let Ok(mut reader) = clips_media::prepare().and_then(|()| VideoReader::open(path, (160, 90))) else { return };
    for index in 0..count {
        let at = length * (2 * index as i64 + 1) / (2 * count as i64);
        let Some(picture) = reader.at(at).ok().flatten().and_then(rendered) else { continue };
        if !each(index, picture) {
            return;
        }
    }
}

pub fn length_text(seconds: f64) -> String {
    let seconds = seconds.max(0.0).round() as u64;
    if seconds >= 3600 { format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60) } else { format!("{}:{:02}", seconds / 60, seconds % 60) }
}

/// a moment inside a clip with tenths
pub fn moment_text(at: i64) -> String {
    let tenths = (at.max(0) + SECOND / 20) / (SECOND / 10);
    format!("{}:{:02},{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_clips_times_are_easy_to_read() {
        assert_eq!([length_text(7.4), length_text(65.0), length_text(3725.0)], ["0:07", "1:05", "1:02:05"]);
        assert_eq!([moment_text(0), moment_text(SECOND * 125 / 10), moment_text(SECOND * 61)], ["0:00,0", "0:12,5", "1:01,0"]);
    }
}

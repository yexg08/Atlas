//! hacer otro archivo desde un clip (recortado con otro sonido o mas pequeno)

use std::fs::File;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use clips_core::mp4::{Entry, Format, Movie, Track};
use clips_core::reel::{Sample, Take};
use clips_core::timeline::Timeline;
use clips_core::{BLOCK, SECOND, frame_at, trim};

use crate::Result;
use crate::aac::AacEncoder;
use crate::gpu::Gpu;
use crate::read::{SoundReader, TextureReader, inside, movie};
use crate::scale::Scaler;
use crate::video::{Spec, VideoEncoder};

/// que se quiere
#[derive(Clone, Debug, PartialEq)]
pub struct Order {
    pub from: i64,
    pub until: i64,
    /// volumen de cada pista del archivo (`None` deja el sonido como esta)
    pub volumes: Option<Vec<(usize, f32)>>,
    /// empieza justo en `from` aunque haya que volver a codificar
    pub exact: bool,
    /// tamano maximo del archivo en bytes
    pub most: Option<u64>,
}

/// avance de cero a mil y como parar
#[derive(Clone, Default)]
pub struct Progress {
    pub done: Arc<AtomicU32>,
    pub stop: Arc<AtomicBool>,
}

impl Progress {
    fn tell(&self, part: f64) -> Result<()> {
        self.done.store((part.clamp(0.0, 1.0) * 1000.0) as u32, Ordering::Relaxed);
        if self.stop.load(Ordering::Relaxed) { Err("Cancelado.".into()) } else { Ok(()) }
    }
}

/// bits de video que caben en un tamano
fn bits_for(most: u64, length: i64) -> u32 {
    let seconds = (length as f64 / SECOND as f64).max(0.1);
    // el sonido y la cabecera tambien ocupan
    let bits = most as f64 * 8.0 * 0.92 / seconds - 200_000.0;
    bits.clamp(150_000.0, 60_000_000.0) as u32
}

/// el tamano y los fotogramas que se ven bien con esos bits
fn picture_for(size: (u32, u32), fps: u32, bits: u32) -> ((u32, u32), u32) {
    let (tall, most_fps) = match bits {
        9_000_000.. => (1080, 120),
        4_500_000.. => (900, 60),
        2_500_000.. => (720, 60),
        1_300_000.. => (720, 30),
        700_000.. => (540, 30),
        _ => (360, 30),
    };
    (inside(size, (tall * 32 / 9, tall)), fps.min(most_fps))
}

fn fps_of(track: &Track) -> u32 {
    let length = track.entries.last().map_or(0, |last| last.at + last.lasts) - track.entries.first().map_or(0, |first| first.at);
    ((track.entries.len() as f64 * SECOND as f64 / length.max(1) as f64).round() as u32).clamp(1, 240)
}

fn finished(path: &Path, write: impl FnOnce(&mut BufWriter<File>) -> std::io::Result<()>) -> Result<u64> {
    let temporary = path.with_extension("tmp");
    let result = (|| {
        let mut out = BufWriter::with_capacity(1 << 20, File::create(&temporary)?);
        write(&mut out)?;
        out.flush()?;
        out.into_inner().map_err(std::io::IntoInnerError::into_error)?.sync_all()?;
        std::fs::rename(&temporary, path)?;
        Ok(std::fs::metadata(path)?.len())
    })();
    result.map_err(|error: std::io::Error| {
        let _ = std::fs::remove_file(&temporary);
        format!("No se pudo escribir el archivo. {error}")
    })
}

/// mezcla las pistas con su volumen y las codifica como una sola
fn mixed(path: &Path, movie: &Movie, volumes: &[(usize, f32)], from: i64, until: i64, progress: &Progress) -> Result<(Format, Vec<Sample>)> {
    let first = frame_at(from);
    let last = frame_at(until);
    let mut encoder = AacEncoder::new()?;
    let mut readers = Vec::new();
    for (track, volume) in volumes.iter().filter(|(_, volume)| *volume > 0.0) {
        let mut reader = SoundReader::open(path, movie, *track)?;
        reader.seek(from)?;
        readers.push((reader, *volume, false));
    }
    let mut line = Timeline::new(4, first);
    let mut reached = vec![first; readers.len()];
    let (mut samples, mut block) = (Vec::new(), vec![0.0_f32; BLOCK * 2]);
    while line.position() < last {
        let needed = line.position() + BLOCK as i64;
        for ((reader, volume, over), reached) in readers.iter_mut().zip(&mut reached) {
            while !*over && *reached < needed {
                match reader.next()? {
                    Some((at, mut stereo)) => {
                        stereo.iter_mut().for_each(|value| *value *= *volume);
                        line.add(at, &stereo);
                        *reached = at + (stereo.len() / 2) as i64;
                    }
                    None => *over = true,
                }
            }
        }
        let at = line.position();
        line.take(&mut block);
        encoder.encode(at, &block, &mut samples)?;
        progress.tell((at - first) as f64 / (last - first).max(1) as f64)?;
    }
    // lo que quedaba dentro del codificador
    block.fill(0.0);
    for extra in 0..3 {
        encoder.encode(line.position() + extra * BLOCK as i64, &block, &mut samples)?;
    }
    Ok((encoder.format(), samples))
}

fn sound_of(source: &mut File, track: &Track, from: i64, until: i64) -> Result<Vec<Sample>> {
    track
        .entries
        .iter()
        .filter(|entry| entry.at + entry.lasts > from && entry.at < until)
        .map(|entry| {
            let mut data = vec![0; entry.size as usize];
            source.seek(SeekFrom::Start(entry.offset)).and_then(|_| source.read_exact(&mut data)).map_err(|error| error.to_string())?;
            Ok(Sample { data: data.into(), at: entry.at, lasts: entry.lasts, key: true })
        })
        .collect()
}

/// vuelve a codificar la imagen
fn recoded(path: &Path, movie: &Movie, spec: Spec, from: i64, until: i64, progress: &Progress) -> Result<(Format, Vec<Sample>)> {
    let Some(Format::Video { width, height, .. }) = movie.video().map(|track| track.format.clone()) else { return Err("El clip no tiene imagen.".into()) };
    let gpus = crate::gpu::adapters();
    let gpu = Gpu::open(gpus.first().ok_or("no hay grafica")?)?;
    let mut reader = TextureReader::open(path, &gpu, (u32::from(width), u32::from(height)))?;
    let mut scaler = Scaler::new(&gpu, (spec.width, spec.height), spec.fps)?;
    let mut encoder = VideoEncoder::open(&gpu, spec)?;
    reader.seek(from)?;
    let mut samples = Vec::new();
    let step = |number: i64| from + number * SECOND / i64::from(spec.fps);
    let (mut number, mut current) = (0_i64, None);
    let mut over = false;
    while !over {
        let next = reader.next()?;
        over = next.is_none();
        let shown_until = next.as_ref().map_or(until, |(at, ..)| (*at).min(until));
        // la imagen anterior se repite hasta que llega la siguiente
        while let Some(texture) = current.as_ref().filter(|_| step(number) + 50 < shown_until) {
            let mut waited = 0;
            while !encoder.ready() {
                encoder.collect(&mut samples)?;
                if !encoder.ready() {
                    std::thread::sleep(std::time::Duration::from_micros(500));
                    waited += 1;
                    if waited > 10_000 {
                        return Err("El codificador dejó de responder.".into());
                    }
                }
            }
            encoder.submit(texture, step(number))?;
            encoder.collect(&mut samples)?;
            number += 1;
            progress.tell((step(number) - from) as f64 / (until - from).max(1) as f64)?;
        }
        if let Some((at, texture, slice, shown, _alive)) = next {
            if at >= until {
                break;
            }
            // solo se convierte lo que se va a ver
            current = Some(scaler.convert_texture(&texture, slice, shown)?);
        }
    }
    encoder.drain(&mut samples)?;
    let format = encoder.format().ok_or("El codificador no entregó nada.")?;
    Ok((format, samples))
}

/// hace el archivo pedido y dice cuanto ocupa
pub fn export(source: &Path, target: &Path, order: &Order, progress: &Progress) -> Result<u64> {
    crate::prepare()?;
    let movie = movie(source)?;
    let video = movie.video().ok_or("El clip no tiene imagen.")?.clone();
    let until = order.until.min(movie.length);
    let start = if order.exact || order.most.is_some() { order.from.max(0) } else { trim::snapped(&movie, order.from) };
    if until - start < SECOND / 10 {
        return Err("El recorte es demasiado corto.".into());
    }
    let mut file = File::open(source).map_err(|error| error.to_string())?;
    if !order.exact && order.most.is_none() && order.volumes.is_none() {
        // copiar es inmediato
        let cut = trim::cut(&movie, order.from, until).ok_or("El recorte está vacío.")?;
        progress.tell(0.5)?;
        return finished(target, |out| trim::write(&mut file, out, &cut));
    }

    // el sonido
    let sounds: Vec<(Format, String, Vec<Sample>)> = match &order.volumes {
        Some(volumes) => {
            let (format, samples) = mixed(source, &movie, volumes, start, until, progress)?;
            vec![(format, "Mezcla".into(), samples)]
        }
        None => {
            // para compartir solo hace falta la mezcla
            let keep = if order.most.is_some() { 1 } else { usize::MAX };
            movie.sounds().take(keep).map(|(_, track)| Ok((track.format.clone(), track.name.clone(), sound_of(&mut file, track, start, until)?))).collect::<Result<_>>()?
        }
    };

    if !order.exact && order.most.is_none() {
        // la imagen se copia tal cual
        let cut = trim::cut(&movie, order.from, until).ok_or("El recorte está vacío.")?;
        let mut tracks: Vec<Track> = cut.tracks.iter().filter(|track| track.format.is_video()).cloned().collect();
        tracks.extend(sounds.iter().map(|(format, name, samples)| Track {
            format: format.clone(),
            name: name.clone(),
            entries: samples.iter().map(|s| Entry { offset: 0, size: s.data.len() as u32, at: s.at, lasts: s.lasts, key: true }).filter(|e| e.at < cut.end).collect(),
        }));
        let mut buffer = Vec::new();
        return finished(target, |out| {
            clips_core::mp4::write(out, &tracks, cut.start, cut.end, |out, track, sample| {
                let entry = tracks[track].entries[sample];
                if track > 0 {
                    return out.write_all(&sounds[track - 1].2[sample].data);
                }
                file.seek(SeekFrom::Start(entry.offset))?;
                buffer.resize(entry.size as usize, 0);
                file.read_exact(&mut buffer)?;
                out.write_all(&buffer)
            })
        });
    }

    let Format::Video { width, height, hevc, .. } = &video.format else { return Err("El clip no tiene imagen.".into()) };
    let (size, fps) = ((u32::from(*width), u32::from(*height)), fps_of(&video));
    let old_bits = (video.entries.iter().map(|entry| u64::from(entry.size)).sum::<u64>() as f64 * 8.0 * SECOND as f64 / movie.length.max(1) as f64) as u32;
    let mut most = order.most;
    for attempt in 0..4 {
        let spec = match most {
            Some(most) => {
                let bits = bits_for(most, until - start).min(old_bits.max(500_000));
                let ((width, height), fps) = picture_for(size, fps, bits);
                // H.264 porque es lo que se abre en todas partes
                Spec { width, height, fps, bits, hevc: false }
            }
            None => Spec { width: size.0 / 2 * 2, height: size.1 / 2 * 2, fps, bits: (old_bits / 10 * 13).clamp(4_000_000, 60_000_000), hevc: *hevc },
        };
        let (format, samples) = recoded(source, &movie, spec, start, until, progress)?;
        let mut formats = vec![(format, "Video".to_string())];
        let mut tracks = vec![samples];
        for (format, name, samples) in &sounds {
            formats.push((format.clone(), name.clone()));
            tracks.push(samples.iter().filter(|sample| sample.at < until).cloned().collect());
        }
        let take = Take { tracks, start, end: until };
        // si se paso del limite se intenta con menos (la primera vez es una estimacion)
        if let (Some(limit), Some(now)) = (order.most, most)
            && take.bytes() as u64 + 64 * 1024 > limit
            && attempt < 3
        {
            most = Some((now as f64 * (limit as f64 / (take.bytes() as f64 + 65_536.0)) * 0.95) as u64);
            continue;
        }
        if order.most.is_some_and(|limit| take.bytes() as u64 + 64 * 1024 > limit) {
            return Err("El clip es demasiado largo para ese tamaño.".into());
        }
        return finished(target, |out| take.write(out, &formats));
    }
    Err("No se pudo llegar a ese tamaño.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_decides_the_picture() {
        // diez megas para treinta segundos dejan algo mas de dos millones de bits
        let bits = bits_for(10 * 1024 * 1024, 30 * SECOND);
        assert!((2_200_000..2_700_000).contains(&bits), "{bits}");
        assert_eq!(picture_for((1920, 1080), 60, bits), ((1280, 720), 30));
        assert_eq!(picture_for((1920, 1080), 60, 20_000_000), ((1920, 1080), 60));
        assert_eq!(picture_for((642, 398), 60, 20_000_000), ((642, 398), 60));
        assert_eq!(picture_for((1920, 1080), 60, 100_000).0.1, 360);
        assert!(bits_for(1, 3600 * SECOND) >= 150_000);
    }
}

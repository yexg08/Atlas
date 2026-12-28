//! escribir y leer MP4 con varias pistas de sonido (el de Windows solo admite una)

use std::io::{self, Read, Seek, SeekFrom, Write};

use crate::SECOND;

/// unidades por segundo de la pista de video
const VIDEO_SCALE: u32 = 90_000;
const MOVIE_SCALE: u32 = 1000;
/// cuanto dura cada trozo seguido de una pista (para que el reproductor no salte por el archivo)
const CHUNK: i64 = SECOND / 2;

#[derive(Clone, Debug, PartialEq)]
pub enum Format {
    /// `avcC` o `hvcC` tal como va en el archivo
    Video { hevc: bool, width: u16, height: u16, config: Vec<u8> },
    Aac { rate: u32, channels: u16, config: Vec<u8> },
}

impl Format {
    pub fn is_video(&self) -> bool {
        matches!(self, Self::Video { .. })
    }

    fn scale(&self) -> u32 {
        match self {
            Self::Video { .. } => VIDEO_SCALE,
            Self::Aac { rate, .. } => (*rate).max(1),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// donde estan los datos en el archivo
    pub offset: u64,
    pub size: u32,
    pub at: i64,
    pub lasts: i64,
    pub key: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub format: Format,
    pub name: String,
    pub entries: Vec<Entry>,
}

fn boxed(out: &mut Vec<u8>, kind: &[u8; 4], fill: impl FnOnce(&mut Vec<u8>)) {
    let start = out.len();
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(kind);
    fill(out);
    let size = (out.len() - start) as u32;
    out[start..start + 4].copy_from_slice(&size.to_be_bytes());
}

fn full(out: &mut Vec<u8>, kind: &[u8; 4], version: u8, flags: u32, fill: impl FnOnce(&mut Vec<u8>)) {
    boxed(out, kind, |out| {
        u32_(out, (u32::from(version) << 24) | flags);
        fill(out);
    });
}

fn u16_(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_be_bytes());
}

fn u32_(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_be_bytes());
}

fn u64_(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&value.to_be_bytes());
}

fn scaled(ticks: i64, scale: u32) -> i64 {
    ((i128::from(ticks) * i128::from(scale) + i128::from(SECOND / 2)).div_euclid(i128::from(SECOND))) as i64
}

fn ticks(value: i64, scale: u32) -> i64 {
    ((i128::from(value) * i128::from(SECOND) + i128::from(scale / 2)).div_euclid(i128::from(scale.max(1)))) as i64
}

const MATRIX: [u32; 9] = [0x1_0000, 0, 0, 0, 0x1_0000, 0, 0, 0, 0x4000_0000];

pub fn file_type() -> Vec<u8> {
    let mut out = Vec::new();
    boxed(&mut out, b"ftyp", |out| {
        out.extend_from_slice(b"isom");
        u32_(out, 0x200);
        out.extend_from_slice(b"isomiso2mp41");
    });
    out
}

fn sample_entry(out: &mut Vec<u8>, format: &Format) {
    match format {
        Format::Video { hevc, width, height, config } => boxed(out, if *hevc { b"hvc1" } else { b"avc1" }, |out| {
            out.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 1]);
            out.extend_from_slice(&[0; 16]);
            u16_(out, *width);
            u16_(out, *height);
            u32_(out, 0x48_0000);
            u32_(out, 0x48_0000);
            u32_(out, 0);
            u16_(out, 1);
            out.extend_from_slice(&[0; 32]);
            u16_(out, 24);
            u16_(out, 0xFFFF);
            boxed(out, if *hevc { b"hvcC" } else { b"avcC" }, |out| out.extend_from_slice(config));
            // color de pantalla normal (BT 709 de rango limitado)
            boxed(out, b"colr", |out| {
                out.extend_from_slice(b"nclx");
                for value in [1, 1, 1] {
                    u16_(out, value);
                }
                out.push(0);
            });
        }),
        Format::Aac { rate, channels, config } => boxed(out, b"mp4a", |out| {
            out.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 1]);
            out.extend_from_slice(&[0; 8]);
            u16_(out, *channels);
            u16_(out, 16);
            u32_(out, 0);
            u32_(out, rate << 16);
            full(out, b"esds", 0, 0, |out| {
                let sized = |out: &mut Vec<u8>, tag: u8, size: usize| out.extend_from_slice(&[tag, 0x80, 0x80, 0x80, size as u8]);
                sized(out, 3, 3 + 5 + 13 + 5 + config.len() + 5 + 1);
                out.extend_from_slice(&[0, 0, 0]);
                sized(out, 4, 13 + 5 + config.len());
                out.extend_from_slice(&[0x40, 0x15, 0, 0, 0]);
                u32_(out, 192_000);
                u32_(out, 192_000);
                sized(out, 5, config.len());
                out.extend_from_slice(config);
                sized(out, 6, 1);
                out.push(2);
            });
        }),
    }
}

/// el indice del archivo (los datos ya deben tener su sitio)
fn index(tracks: &[Track], start: i64, end: i64, wide: bool) -> Vec<u8> {
    let length = scaled(end - start, MOVIE_SCALE).max(0) as u32;
    let mut sounds = 0;
    let mut out = Vec::new();
    boxed(&mut out, b"moov", |out| {
        full(out, b"mvhd", 0, 0, |out| {
            for value in [0, 0, MOVIE_SCALE, length, 0x1_0000] {
                u32_(out, value);
            }
            u16_(out, 0x100);
            out.extend_from_slice(&[0; 10]);
            MATRIX.iter().for_each(|value| u32_(out, *value));
            out.extend_from_slice(&[0; 24]);
            u32_(out, tracks.len() as u32 + 1);
        });
        for (number, track) in tracks.iter().enumerate() {
            let video = track.format.is_video();
            sounds += u32::from(!video);
            // solo suena la primera pista (las otras se eligen en el reproductor)
            let flags = if video || sounds == 1 { 3 } else { 2 };
            write_track(out, track, number as u32 + 1, flags, start, end, length, wide);
        }
    });
    out
}

#[allow(clippy::too_many_arguments)]
fn write_track(out: &mut Vec<u8>, track: &Track, number: u32, flags: u32, start: i64, end: i64, length: u32, wide: bool) {
    let scale = track.format.scale();
    let first = track.entries.first().map_or(start, |entry| entry.at);
    // cada momento se redondea desde el principio para que el error no crezca
    let moment = |entry: &Entry| scaled(entry.at - first, scale);
    let last = track.entries.last().map_or(0, |entry| scaled(entry.at + entry.lasts - first, scale));
    let lasting: Vec<u32> = track
        .entries
        .iter()
        .enumerate()
        .map(|(index, entry)| (track.entries.get(index + 1).map_or(last, moment) - moment(entry)).max(1) as u32)
        .collect();
    let total: u64 = lasting.iter().map(|value| u64::from(*value)).sum();
    let video = track.format.is_video();
    let (width, height) = if let Format::Video { width, height, .. } = &track.format { (u32::from(*width) << 16, u32::from(*height) << 16) } else { (0, 0) };
    boxed(out, b"trak", |out| {
        full(out, b"tkhd", 0, flags, |out| {
            for value in [0, 0, number, 0, length, 0, 0] {
                u32_(out, value);
            }
            u16_(out, 0);
            u16_(out, u16::from(!video));
            u16_(out, if video { 0 } else { 0x100 });
            u16_(out, 0);
            MATRIX.iter().for_each(|value| u32_(out, *value));
            u32_(out, width);
            u32_(out, height);
        });
        // alinea la pista con el principio del clip
        boxed(out, b"edts", |out| {
            let late = scaled(first - start, MOVIE_SCALE);
            full(out, b"elst", 0, 0, |out| {
                u32_(out, if late > 0 { 2 } else { 1 });
                if late > 0 {
                    u32_(out, late as u32);
                    u32_(out, u32::MAX);
                    u32_(out, 0x1_0000);
                }
                let skip = scaled((start - first).max(0), scale);
                let shown = scaled(end.min(track.entries.last().map_or(end, |e| e.at + e.lasts)) - start.max(first), MOVIE_SCALE).max(0);
                u32_(out, shown as u32);
                u32_(out, skip as u32);
                u32_(out, 0x1_0000);
            });
        });
        boxed(out, b"mdia", |out| {
            full(out, b"mdhd", 1, 0, |out| {
                u64_(out, 0);
                u64_(out, 0);
                u32_(out, scale);
                u64_(out, total);
                // idioma sin definir
                u16_(out, 0x55C4);
                u16_(out, 0);
            });
            full(out, b"hdlr", 0, 0, |out| {
                u32_(out, 0);
                out.extend_from_slice(if video { b"vide" } else { b"soun" });
                out.extend_from_slice(&[0; 12]);
                out.extend_from_slice(track.name.replace('\0', "").as_bytes());
                out.push(0);
            });
            boxed(out, b"minf", |out| {
                if video {
                    full(out, b"vmhd", 0, 1, |out| out.extend_from_slice(&[0; 8]));
                } else {
                    full(out, b"smhd", 0, 0, |out| out.extend_from_slice(&[0; 4]));
                }
                boxed(out, b"dinf", |out| {
                    full(out, b"dref", 0, 0, |out| {
                        u32_(out, 1);
                        full(out, b"url ", 0, 1, |_| {});
                    });
                });
                boxed(out, b"stbl", |out| {
                    full(out, b"stsd", 0, 0, |out| {
                        u32_(out, 1);
                        sample_entry(out, &track.format);
                    });
                    let mut runs: Vec<(u32, u32)> = Vec::new();
                    for value in &lasting {
                        match runs.last_mut() {
                            Some((count, same)) if same == value => *count += 1,
                            _ => runs.push((1, *value)),
                        }
                    }
                    full(out, b"stts", 0, 0, |out| {
                        u32_(out, runs.len() as u32);
                        for (count, value) in runs {
                            u32_(out, count);
                            u32_(out, value);
                        }
                    });
                    if video {
                        let keys: Vec<u32> = track.entries.iter().enumerate().filter(|(_, entry)| entry.key).map(|(index, _)| index as u32 + 1).collect();
                        full(out, b"stss", 0, 0, |out| {
                            u32_(out, keys.len() as u32);
                            keys.iter().for_each(|key| u32_(out, *key));
                        });
                    }
                    // un trozo es lo que va seguido en el archivo
                    let mut chunks: Vec<(u64, u32)> = Vec::new();
                    let mut following = None;
                    for entry in &track.entries {
                        if following == Some(entry.offset) {
                            if let Some(chunk) = chunks.last_mut() {
                                chunk.1 += 1;
                            }
                        } else {
                            chunks.push((entry.offset, 1));
                        }
                        following = Some(entry.offset + u64::from(entry.size));
                    }
                    let mut groups: Vec<(u32, u32)> = Vec::new();
                    for (number, (_, count)) in chunks.iter().enumerate() {
                        if groups.last().is_none_or(|(_, same)| same != count) {
                            groups.push((number as u32 + 1, *count));
                        }
                    }
                    full(out, b"stsc", 0, 0, |out| {
                        u32_(out, groups.len() as u32);
                        for (number, count) in groups {
                            u32_(out, number);
                            u32_(out, count);
                            u32_(out, 1);
                        }
                    });
                    full(out, b"stsz", 0, 0, |out| {
                        u32_(out, 0);
                        u32_(out, track.entries.len() as u32);
                        track.entries.iter().for_each(|entry| u32_(out, entry.size));
                    });
                    full(out, if wide { b"co64" } else { b"stco" }, 0, 0, |out| {
                        u32_(out, chunks.len() as u32);
                        for (offset, _) in &chunks {
                            if wide { u64_(out, *offset) } else { u32_(out, *offset as u32) }
                        }
                    });
                });
            });
        });
    });
}

/// el orden en que se guardan los datos (medio segundo de cada pista por turno)
fn layout(tracks: &[Track]) -> Vec<(usize, usize)> {
    let mut next = vec![0_usize; tracks.len()];
    let mut order = Vec::with_capacity(tracks.iter().map(|track| track.entries.len()).sum());
    while let Some(from) = tracks.iter().zip(&next).filter_map(|(track, &index)| track.entries.get(index)).map(|entry| entry.at).min() {
        for (number, track) in tracks.iter().enumerate() {
            while let Some(entry) = track.entries.get(next[number]).filter(|entry| entry.at < from + CHUNK) {
                debug_assert!(entry.at >= from);
                order.push((number, next[number]));
                next[number] += 1;
            }
        }
    }
    order
}

/// escribe un archivo completo con el indice al principio (asi una web lo puede mostrar sin bajarlo entero)
///
/// `copy` escribe los datos de una muestra
pub fn write<W: Write>(out: &mut W, tracks: &[Track], start: i64, end: i64, mut copy: impl FnMut(&mut W, usize, usize) -> io::Result<()>) -> io::Result<()> {
    let order = layout(tracks);
    let data: u64 = tracks.iter().flat_map(|track| &track.entries).map(|entry| u64::from(entry.size)).sum();
    let mut placed = tracks.to_vec();
    let place = |placed: &mut Vec<Track>, from: u64| {
        let mut at = from;
        for &(track, sample) in &order {
            let entry = &mut placed[track].entries[sample];
            entry.offset = at;
            at += u64::from(entry.size);
        }
    };
    let head = file_type();
    // el indice mide lo mismo con cualquier posicion asi que primero se mide y luego se escribe
    let wide = data > 0xF000_0000;
    place(&mut placed, 0);
    let size = index(&placed, start, end, wide).len() as u64;
    place(&mut placed, head.len() as u64 + size + 16);
    let moov = index(&placed, start, end, wide);
    if moov.len() as u64 != size {
        return Err(io::Error::other("el indice cambio de tamano"));
    }
    out.write_all(&head)?;
    out.write_all(&moov)?;
    out.write_all(&wide_data_header(data))?;
    for (track, sample) in order {
        copy(out, track, sample)?;
    }
    Ok(())
}

/// la cabecera de los datos con tamano largo
pub fn wide_data_header(data: u64) -> [u8; 16] {
    let mut head = [0; 16];
    head[3] = 1;
    head[4..8].copy_from_slice(b"mdat");
    head[8..].copy_from_slice(&(data + 16).to_be_bytes());
    head
}

/// el indice de un archivo cuyos datos ya estan escritos (va al final)
pub fn tail(tracks: &[Track], start: i64, end: i64) -> Vec<u8> {
    let wide = tracks.iter().flat_map(|track| &track.entries).any(|entry| entry.offset + u64::from(entry.size) > u64::from(u32::MAX));
    index(tracks, start, end, wide)
}

/// lo que hay dentro de un archivo
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Movie {
    pub tracks: Vec<Track>,
    pub length: i64,
}

impl Movie {
    pub fn video(&self) -> Option<&Track> {
        self.tracks.iter().find(|track| track.format.is_video())
    }

    pub fn sounds(&self) -> impl Iterator<Item = (usize, &Track)> {
        self.tracks.iter().enumerate().filter(|(_, track)| !track.format.is_video())
    }
}

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_string())
}

/// lee numeros de un trozo sin salirse nunca
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn some(&mut self, count: usize) -> io::Result<&'a [u8]> {
        if count > self.0.len() {
            return Err(bad("el archivo esta incompleto"));
        }
        let (now, rest) = self.0.split_at(count);
        self.0 = rest;
        Ok(now)
    }
    fn u8(&mut self) -> io::Result<u8> {
        Ok(self.some(1)?[0])
    }
    fn u16(&mut self) -> io::Result<u16> {
        Ok(u16::from_be_bytes(self.some(2)?.try_into().unwrap_or_default()))
    }
    fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_be_bytes(self.some(4)?.try_into().unwrap_or_default()))
    }
    fn u64(&mut self) -> io::Result<u64> {
        Ok(u64::from_be_bytes(self.some(8)?.try_into().unwrap_or_default()))
    }
    /// una lista cuyo largo dice el archivo (nunca mas de lo que cabe)
    fn count(&mut self, each: usize) -> io::Result<usize> {
        let count = self.u32()? as usize;
        if count.checked_mul(each).is_none_or(|size| size > self.0.len()) {
            return Err(bad("una tabla no cabe en el archivo"));
        }
        Ok(count)
    }
}

/// las cajas que hay en un trozo
fn boxes(mut data: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut found = Vec::new();
    while data.len() >= 8 {
        let short = u32::from_be_bytes([data[0], data[1], data[2], data[3]]) as usize;
        let kind = [data[4], data[5], data[6], data[7]];
        let (head, size) = match short {
            0 => (8, data.len()),
            1 if data.len() >= 16 => (16, usize::try_from(u64::from_be_bytes(data[8..16].try_into().unwrap_or_default())).unwrap_or(usize::MAX)),
            size => (8, size),
        };
        if size < head || size > data.len() {
            break;
        }
        found.push((kind, &data[head..size]));
        data = &data[size..];
    }
    found
}

fn child<'a>(data: &'a [u8], path: &[&[u8; 4]]) -> Option<&'a [u8]> {
    path.iter().try_fold(data, |data, kind| boxes(data).into_iter().find(|(found, _)| found == *kind).map(|(_, inside)| inside))
}

/// lee el indice de un archivo
pub fn read(file: &mut (impl Read + Seek)) -> io::Result<Movie> {
    let end = file.seek(SeekFrom::End(0))?;
    let mut at = 0;
    while at + 8 <= end {
        file.seek(SeekFrom::Start(at))?;
        let mut head = [0_u8; 16];
        file.read_exact(&mut head[..8])?;
        let mut size = u64::from(u32::from_be_bytes([head[0], head[1], head[2], head[3]]));
        let mut start = at + 8;
        if size == 1 {
            file.read_exact(&mut head[8..])?;
            size = u64::from_be_bytes(head[8..].try_into().unwrap_or_default());
            start += 8;
        } else if size == 0 {
            size = end - at;
        }
        if size < start - at || at.checked_add(size).is_none_or(|next| next > end) {
            return Err(bad("el archivo esta incompleto"));
        }
        if &head[4..8] == b"moov" {
            let inside = size - (start - at);
            if inside > 256 * 1024 * 1024 {
                return Err(bad("el indice es demasiado grande"));
            }
            let mut moov = vec![0; inside as usize];
            file.read_exact(&mut moov)?;
            return movie(&moov, end);
        }
        at += size;
    }
    Err(bad("no es un MP4 completo"))
}

fn movie(moov: &[u8], file: u64) -> io::Result<Movie> {
    let mut head = Bytes(child(moov, &[b"mvhd"]).ok_or_else(|| bad("sin cabecera"))?);
    let version = head.u32()? >> 24;
    let (scale, length) = if version == 1 {
        head.some(16)?;
        (head.u32()?, head.u64()? as i64)
    } else {
        head.some(8)?;
        (head.u32()?, i64::from(head.u32()?))
    };
    let mut movie = Movie { tracks: Vec::new(), length: ticks(length, scale) };
    for (kind, trak) in boxes(moov) {
        // una pista rara no impide abrir las demas
        if &kind == b"trak"
            && let Ok(Some(track)) = track(trak, scale, file)
        {
            movie.tracks.push(track);
        }
    }
    if movie.tracks.is_empty() {
        return Err(bad("sin pistas conocidas"));
    }
    if movie.length <= 0 {
        movie.length = movie.tracks.iter().filter_map(|track| track.entries.last()).map(|entry| entry.at + entry.lasts).max().unwrap_or(0);
    }
    Ok(movie)
}

fn descriptor<'a>(bytes: &mut Bytes<'a>) -> io::Result<(u8, &'a [u8])> {
    let tag = bytes.u8()?;
    let mut size = 0_usize;
    for _ in 0..4 {
        let part = bytes.u8()?;
        size = (size << 7) | usize::from(part & 0x7F);
        if part & 0x80 == 0 {
            break;
        }
    }
    Ok((tag, bytes.some(size.min(bytes.0.len()))?))
}

fn format(stbl: &[u8]) -> io::Result<Option<Format>> {
    let mut list = Bytes(child(stbl, &[b"stsd"]).ok_or_else(|| bad("sin formato"))?);
    list.some(8)?;
    let Some((kind, entry)) = boxes(list.0).into_iter().next() else { return Ok(None) };
    let mut bytes = Bytes(entry);
    match &kind {
        b"avc1" | b"avc3" | b"hvc1" | b"hev1" => {
            bytes.some(24)?;
            let (width, height) = (bytes.u16()?, bytes.u16()?);
            bytes.some(50)?;
            let hevc = matches!(&kind, b"hvc1" | b"hev1");
            let config = child(bytes.0, &[if hevc { b"hvcC" } else { b"avcC" }]).ok_or_else(|| bad("sin datos del codificador"))?;
            Ok(Some(Format::Video { hevc, width, height, config: config.to_vec() }))
        }
        b"mp4a" => {
            bytes.some(16)?;
            let channels = bytes.u16()?;
            bytes.some(6)?;
            let rate = bytes.u32()? >> 16;
            let mut esds = Bytes(child(bytes.0, &[b"esds"]).ok_or_else(|| bad("sin datos del sonido"))?);
            esds.u32()?;
            let (_, stream) = descriptor(&mut esds)?;
            let mut stream = Bytes(stream);
            stream.some(3)?;
            let (_, decoder) = descriptor(&mut stream)?;
            let mut decoder = Bytes(decoder);
            decoder.some(13)?;
            let (_, config) = descriptor(&mut decoder)?;
            Ok(Some(Format::Aac { rate, channels, config: config.to_vec() }))
        }
        _ => Ok(None),
    }
}

fn track(trak: &[u8], movie_scale: u32, file: u64) -> io::Result<Option<Track>> {
    let mdia = child(trak, &[b"mdia"]).ok_or_else(|| bad("pista vacia"))?;
    let stbl = child(mdia, &[b"minf", b"stbl"]).ok_or_else(|| bad("pista sin tabla"))?;
    let Some(format) = format(stbl)? else { return Ok(None) };
    let mut head = Bytes(child(mdia, &[b"mdhd"]).ok_or_else(|| bad("pista sin cabecera"))?);
    let long = head.u32()? >> 24 == 1;
    head.some(if long { 16 } else { 8 })?;
    let scale = head.u32()?.max(1);
    let name = child(mdia, &[b"hdlr"]).and_then(|data| data.get(24..)).map(|name| String::from_utf8_lossy(name).trim_end_matches('\0').to_string()).unwrap_or_default();

    // cuanto se salta al principio y cuanto se espera
    let (mut skip, mut wait) = (0_i64, 0_i64);
    if let Some(list) = child(trak, &[b"edts", b"elst"]) {
        let mut list = Bytes(list);
        let long = list.u32()? >> 24 == 1;
        for _ in 0..list.count(if long { 20 } else { 12 })? {
            let (length, media) = if long { (list.u64()? as i64, list.u64()? as i64) } else { (i64::from(list.u32()?), i64::from(list.u32()? as i32)) };
            list.u32()?;
            if media < 0 {
                wait += ticks(length, movie_scale);
            } else {
                skip = media;
                break;
            }
        }
    }

    let mut sizes = Bytes(child(stbl, &[b"stsz"]).ok_or_else(|| bad("pista sin tamanos"))?);
    sizes.u32()?;
    let same = sizes.u32()?;
    let sizes: Vec<u32> = if same == 0 {
        let count = sizes.count(4)?;
        (0..count).map(|_| sizes.u32()).collect::<io::Result<_>>()?
    } else {
        // todas iguales asi que no pueden ser mas que lo que ocupa el archivo
        let count = sizes.u32()?;
        if u64::from(count) * u64::from(same) > file {
            return Err(bad("una tabla no cabe en el archivo"));
        }
        vec![same; count as usize]
    };

    let mut times = Bytes(child(stbl, &[b"stts"]).ok_or_else(|| bad("pista sin tiempos"))?);
    times.u32()?;
    let mut lasting = Vec::with_capacity(sizes.len());
    for _ in 0..times.count(8)? {
        let (count, value) = (times.u32()? as usize, times.u32()?);
        lasting.extend(std::iter::repeat_n(value, count.min(sizes.len() - lasting.len())));
    }
    // con fotogramas que se muestran en otro orden no se puede cortar copiando
    let shuffled = child(stbl, &[b"ctts"]).is_some();

    let chunks: Vec<u64> = if let Some(list) = child(stbl, &[b"stco"]) {
        let mut list = Bytes(list);
        list.u32()?;
        (0..list.count(4)?).map(|_| list.u32().map(u64::from)).collect::<io::Result<_>>()?
    } else {
        let mut list = Bytes(child(stbl, &[b"co64"]).ok_or_else(|| bad("pista sin posiciones"))?);
        list.u32()?;
        (0..list.count(8)?).map(|_| list.u64()).collect::<io::Result<_>>()?
    };
    let mut list = Bytes(child(stbl, &[b"stsc"]).ok_or_else(|| bad("pista sin trozos"))?);
    list.u32()?;
    let mut groups = Vec::new();
    for _ in 0..list.count(12)? {
        groups.push((list.u32()? as usize, list.u32()? as usize));
        list.u32()?;
    }
    let keys: Option<Vec<u32>> = match child(stbl, &[b"stss"]) {
        Some(list) => {
            let mut list = Bytes(list);
            list.u32()?;
            Some((0..list.count(4)?).map(|_| list.u32()).collect::<io::Result<_>>()?)
        }
        None => None,
    };

    let mut entries = Vec::with_capacity(sizes.len());
    let mut media = 0_i64;
    let mut group = 0;
    'all: for (number, chunk) in chunks.iter().enumerate() {
        while groups.get(group + 1).is_some_and(|(first, _)| *first <= number + 1) {
            group += 1;
        }
        let mut offset = *chunk;
        for _ in 0..groups.get(group).map_or(0, |(_, count)| *count) {
            let index = entries.len();
            let (Some(&size), Some(&lasts)) = (sizes.get(index), lasting.get(index)) else { break 'all };
            if offset.checked_add(u64::from(size)).is_none_or(|end| end > file) {
                return Err(bad("una muestra esta fuera del archivo"));
            }
            let at = ticks(media - skip, scale) + wait;
            let next = ticks(media + i64::from(lasts) - skip, scale) + wait;
            let key = !shuffled && keys.as_ref().is_none_or(|keys| keys.binary_search(&(index as u32 + 1)).is_ok());
            entries.push(Entry { offset, size, at, lasts: next - at, key });
            offset += u64::from(size);
            media += i64::from(lasts);
        }
    }
    Ok(Some(Track { format, name, entries }))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Cursor;

    pub fn video(count: i64, from: i64) -> Track {
        let step = |index: i64| from + index * SECOND / 60;
        let entries = (0..count).map(|index| Entry { offset: 0, size: 50 + (index % 7) as u32, at: step(index), lasts: step(index + 1) - step(index), key: index % 60 == 0 }).collect();
        Track { format: Format::Video { hevc: false, width: 1920, height: 1080, config: vec![1, 100, 0, 40, 0xFF] }, name: "Video".into(), entries }
    }

    pub fn sound(name: &str, from: i64, until: i64) -> Track {
        let block = |index: i64| from + crate::ticks_at(index * 1024);
        let entries = (0..).take_while(|index| block(*index) < until).map(|index| Entry { offset: 0, size: 30, at: block(index), lasts: block(index + 1) - block(index), key: true }).collect();
        Track { format: Format::Aac { rate: 48_000, channels: 2, config: vec![0x11, 0x90] }, name: name.into(), entries }
    }

    pub fn saved(tracks: &[Track], start: i64, end: i64) -> Vec<u8> {
        let mut out = Vec::new();
        write(&mut out, tracks, start, end, |out, track, sample| {
            // cada muestra dice cual es
            out.write_all(&vec![(track * 100 + sample % 100) as u8; tracks[track].entries[sample].size as usize])
        })
        .unwrap();
        out
    }

    #[test]
    fn what_is_written_is_read_back() {
        let end = 5 * SECOND;
        let tracks = [video(300, 0), sound("Mezcla", -100_000, end), sound("Juego", 0, end)];
        let file = saved(&tracks, 0, end);
        let movie = read(&mut Cursor::new(&file)).unwrap();
        assert_eq!(movie.length, end);
        assert_eq!(movie.tracks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Video", "Mezcla", "Juego"]);
        for (track, (old, new)) in tracks.iter().zip(&movie.tracks).enumerate() {
            assert_eq!(old.format, new.format);
            assert_eq!(old.entries.len(), new.entries.len());
            for (sample, (a, b)) in old.entries.iter().zip(&new.entries).enumerate() {
                assert_eq!((a.size, a.key), (b.size, b.key));
                // el redondeo no pasa de una unidad de la pista
                assert!((a.at - b.at).abs() <= 210, "{track} {sample} {} {}", a.at, b.at);
                assert_eq!(file[b.offset as usize], (track * 100 + sample % 100) as u8);
            }
        }
    }

    #[test]
    fn a_broken_file_is_refused_without_panicking() {
        let file = saved(&[video(60, 0), sound("Mezcla", 0, SECOND)], 0, SECOND);
        for cut in 0..file.len() {
            let _ = read(&mut Cursor::new(&file[..cut]));
        }
        // y tampoco con bytes cambiados en el indice
        for at in 0..file.len().min(3000) {
            for value in [0, 0x7F, 0xFF] {
                let mut other = file.clone();
                other[at] = value;
                let _ = read(&mut Cursor::new(&other));
            }
        }
        assert!(read(&mut Cursor::new(b"hola")).is_err());
    }

    #[test]
    fn rounding_does_not_grow_with_the_length() {
        let track = video(60 * 60 * 30, 0);
        let end = 30 * 60 * SECOND;
        let movie = read(&mut Cursor::new(saved(&[track], 0, end))).unwrap();
        let last = movie.tracks[0].entries.last().unwrap();
        assert!((last.at + last.lasts - end).abs() < 200);
    }
}

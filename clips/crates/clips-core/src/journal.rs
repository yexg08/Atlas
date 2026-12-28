//! una grabacion larga que sobrevive a un cierre inesperado
//!
//! los datos van a un archivo `.part` y al lado un diario anota cada muestra
//! al terminar se escribe el indice y si algo se corta la siguiente vez se termina desde el diario

use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::mp4::{self, Entry, Format, Track};
use crate::reel::Sample;

const MARK: &[u8; 8] = b"ATCLIPS1";
const NOTE: usize = 1 + 1 + 8 + 8 + 4;

pub struct Journal {
    part: PathBuf,
    data: BufWriter<File>,
    notes: BufWriter<File>,
    tracks: Vec<Track>,
    at: u64,
    begun: bool,
}

fn notes_of(part: &Path) -> PathBuf {
    part.with_extension("diario")
}

fn text(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(bytes);
}

fn describe(tracks: &[(Format, String)]) -> Vec<u8> {
    let mut out = MARK.to_vec();
    out.push(tracks.len() as u8);
    for (format, name) in tracks {
        match format {
            Format::Video { hevc, width, height, config } => {
                out.push(u8::from(*hevc));
                out.extend_from_slice(&width.to_le_bytes());
                out.extend_from_slice(&height.to_le_bytes());
                text(&mut out, config);
            }
            Format::Aac { rate, channels, config } => {
                out.push(2);
                out.extend_from_slice(&channels.to_le_bytes());
                out.extend_from_slice(&rate.to_le_bytes());
                text(&mut out, config);
            }
        }
        text(&mut out, name.as_bytes());
    }
    out
}

impl Journal {
    /// empieza en `carpeta/nombre.part`
    pub fn begin(part: &Path, tracks: &[(Format, String)]) -> io::Result<Journal> {
        let mut data = BufWriter::with_capacity(1 << 20, OpenOptions::new().write(true).create_new(true).open(part)?);
        let head = mp4::file_type();
        data.write_all(&head)?;
        data.write_all(&mp4::wide_data_header(0))?;
        let mut notes = BufWriter::new(OpenOptions::new().write(true).create_new(true).open(notes_of(part))?);
        notes.write_all(&describe(tracks))?;
        let tracks = tracks.iter().map(|(format, name)| Track { format: format.clone(), name: name.clone(), entries: Vec::new() }).collect();
        Ok(Journal { part: part.to_path_buf(), data, notes, tracks, at: head.len() as u64 + 16, begun: false })
    }

    pub fn push(&mut self, track: usize, sample: &Sample) -> io::Result<()> {
        // la grabacion empieza en un fotograma clave
        self.begun |= track == 0 && sample.key;
        if !self.begun || track >= self.tracks.len() {
            return Ok(());
        }
        self.data.write_all(&sample.data)?;
        let entry = Entry { offset: self.at, size: sample.data.len() as u32, at: sample.at, lasts: sample.lasts, key: sample.key };
        let mut note = [0_u8; NOTE];
        note[0] = track as u8;
        note[1] = u8::from(sample.key);
        note[2..10].copy_from_slice(&entry.at.to_le_bytes());
        note[10..18].copy_from_slice(&entry.lasts.to_le_bytes());
        note[18..].copy_from_slice(&entry.size.to_le_bytes());
        self.notes.write_all(&note)?;
        self.at += u64::from(entry.size);
        self.tracks[track].entries.push(entry);
        Ok(())
    }

    /// deja en el disco lo que llevaba en memoria (cada segundo o asi)
    pub fn settle(&mut self) -> io::Result<()> {
        // primero los datos para que el diario nunca hable de algo que no esta
        self.data.flush()?;
        self.notes.flush()
    }

    pub fn length(&self) -> i64 {
        match (self.tracks[0].entries.first(), self.tracks[0].entries.last()) {
            (Some(first), Some(last)) => last.at + last.lasts - first.at,
            _ => 0,
        }
    }

    pub fn bytes(&self) -> u64 {
        self.at
    }

    /// termina el archivo y le da su nombre
    pub fn finish(mut self, target: &Path) -> io::Result<()> {
        self.settle()?;
        let Journal { part, data, notes, tracks, at, .. } = self;
        drop(notes);
        let file = data.into_inner().map_err(io::IntoInnerError::into_error)?;
        close(file, &part, tracks, at, target)
    }
}

fn close(mut file: File, part: &Path, mut tracks: Vec<Track>, at: u64, target: &Path) -> io::Result<()> {
    let (Some(first), Some(last)) = (tracks[0].entries.first().copied(), tracks[0].entries.last().copied()) else {
        drop(file);
        discard(part);
        return Err(io::Error::other("no se grabo nada"));
    };
    let (start, end) = (first.at, last.at + last.lasts);
    for track in &mut tracks {
        track.entries.retain(|entry| entry.at + entry.lasts > start && entry.at < end);
    }
    tracks.retain(|track| !track.entries.is_empty());
    let head = mp4::file_type().len() as u64;
    file.set_len(at)?;
    file.seek(SeekFrom::Start(at))?;
    file.write_all(&mp4::tail(&tracks, start, end))?;
    file.seek(SeekFrom::Start(head))?;
    file.write_all(&mp4::wide_data_header(at - head - 16))?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(part, target)?;
    let _ = std::fs::remove_file(notes_of(part));
    Ok(())
}

fn discard(part: &Path) {
    let _ = std::fs::remove_file(part);
    let _ = std::fs::remove_file(notes_of(part));
}

struct Notes<'a>(&'a [u8]);

impl<'a> Notes<'a> {
    fn some(&mut self, count: usize) -> Option<&'a [u8]> {
        let (now, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(now)
    }
    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.some(2)?.try_into().ok()?))
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.some(4)?.try_into().ok()?))
    }
    fn i64(&mut self) -> Option<i64> {
        Some(i64::from_le_bytes(self.some(8)?.try_into().ok()?))
    }
    fn text(&mut self) -> Option<&'a [u8]> {
        let size = self.u32()? as usize;
        self.some(size)
    }
}

fn described(notes: &mut Notes) -> Option<Vec<Track>> {
    if notes.some(8)? != MARK {
        return None;
    }
    let count = notes.some(1)?[0];
    (0..count)
        .map(|_| {
            let format = match notes.some(1)?[0] {
                kind @ (0 | 1) => Format::Video { hevc: kind == 1, width: notes.u16()?, height: notes.u16()?, config: notes.text()?.to_vec() },
                2 => {
                    let channels = notes.u16()?;
                    Format::Aac { channels, rate: notes.u32()?, config: notes.text()?.to_vec() }
                }
                _ => return None,
            };
            let name = String::from_utf8_lossy(notes.text()?).into_owned();
            Some(Track { format, name, entries: Vec::new() })
        })
        .collect()
}

/// termina una grabacion que se quedo a medias
pub fn recover(part: &Path, target: &Path) -> io::Result<()> {
    let mut bytes = Vec::new();
    File::open(notes_of(part))?.read_to_end(&mut bytes)?;
    let mut notes = Notes(&bytes);
    let mut tracks = described(&mut notes).filter(|tracks| !tracks.is_empty()).ok_or_else(|| io::Error::other("el diario no se entiende"))?;
    let file = OpenOptions::new().read(true).write(true).open(part)?;
    let there = file.metadata()?.len();
    let mut at = mp4::file_type().len() as u64 + 16;
    while let Some(note) = notes.some(NOTE) {
        let mut note = Notes(note);
        let (Some(head), Some(moment), Some(lasts), Some(size)) = (note.some(2), note.i64(), note.i64(), note.u32()) else { break };
        // lo que el diario anota pero no llego a los datos no cuenta
        if at + u64::from(size) > there {
            break;
        }
        let Some(track) = tracks.get_mut(usize::from(head[0])) else { break };
        track.entries.push(Entry { offset: at, size, at: moment, lasts, key: head[1] != 0 });
        at += u64::from(size);
    }
    close(file, part, tracks, at, target)
}

/// las grabaciones a medias que hay en una carpeta
pub fn unfinished(folder: &Path) -> Vec<PathBuf> {
    let Ok(list) = std::fs::read_dir(folder) else { return Vec::new() };
    list.flatten().map(|entry| entry.path()).filter(|path| path.extension().is_some_and(|kind| kind == "part") && notes_of(path).is_file()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SECOND;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("atlas-clips-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn formats() -> Vec<(Format, String)> {
        vec![
            (Format::Video { hevc: false, width: 640, height: 360, config: vec![1, 2, 3] }, "Video".into()),
            (Format::Aac { rate: 48_000, channels: 2, config: vec![0x11, 0x90] }, "Mezcla".into()),
        ]
    }

    fn fill(journal: &mut Journal, seconds: i64) {
        for index in 0..seconds * 10 {
            let at = index * SECOND / 10;
            journal.push(0, &Sample { data: vec![index as u8; 100].into(), at, lasts: SECOND / 10, key: index % 10 == 3 }).unwrap();
            journal.push(1, &Sample { data: vec![200; 40].into(), at, lasts: SECOND / 10, key: true }).unwrap();
        }
    }

    #[test]
    fn a_finished_recording_is_a_normal_file() {
        let folder = folder("diario");
        let (part, target) = (folder.join("a.part"), folder.join("a.mp4"));
        let mut journal = Journal::begin(&part, &formats()).unwrap();
        fill(&mut journal, 5);
        journal.finish(&target).unwrap();
        let movie = mp4::read(&mut File::open(&target).unwrap()).unwrap();
        // empezo en el primer fotograma clave
        assert_eq!(movie.tracks[0].entries.len(), 47);
        assert!(movie.tracks[0].entries[0].key);
        assert_eq!(movie.tracks.len(), 2);
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_cut_recording_is_recovered() {
        let folder = folder("corte");
        let (part, target) = (folder.join("b.part"), folder.join("b.mp4"));
        let mut journal = Journal::begin(&part, &formats()).unwrap();
        fill(&mut journal, 5);
        journal.settle().unwrap();
        drop(journal);
        // se perdio el final de los datos y el diario quedo a medio escribir
        let size = std::fs::metadata(&part).unwrap().len();
        OpenOptions::new().write(true).open(&part).unwrap().set_len(size - 250).unwrap();
        let notes = std::fs::metadata(notes_of(&part)).unwrap().len();
        OpenOptions::new().write(true).open(notes_of(&part)).unwrap().set_len(notes - 5).unwrap();
        assert_eq!(unfinished(&folder), [part.clone()]);
        recover(&part, &target).unwrap();
        let movie = mp4::read(&mut File::open(&target).unwrap()).unwrap();
        assert!((44..47).contains(&movie.tracks[0].entries.len()), "{}", movie.tracks[0].entries.len());
        assert!(unfinished(&folder).is_empty());
        // una grabacion vacia se descarta
        Journal::begin(&part, &formats()).unwrap().finish(&folder.join("c.mp4")).unwrap_err();
        assert!(!part.exists());
        std::fs::remove_dir_all(folder).unwrap();
    }
}

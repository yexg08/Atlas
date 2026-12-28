//! recortar copiando los datos (no se vuelve a codificar nada)

use std::io::{self, Read, Seek, SeekFrom, Write};

use crate::mp4::{self, Entry, Movie, Track};

/// lo que quedaria al cortar entre dos momentos
#[derive(Clone, Debug, PartialEq)]
pub struct Cut {
    pub tracks: Vec<Track>,
    pub start: i64,
    pub end: i64,
}

/// corta desde el fotograma clave anterior al principio pedido
pub fn cut(movie: &Movie, from: i64, until: i64) -> Option<Cut> {
    let video = movie.video()?;
    let start = video.entries.iter().rev().find(|entry| entry.key && entry.at <= from).or_else(|| video.entries.iter().find(|entry| entry.key))?.at;
    let end = video.entries.iter().rev().find(|entry| entry.at < until).map(|entry| entry.at + entry.lasts).filter(|end| *end > start)?;
    let inside = |entry: &&Entry| entry.at + entry.lasts > start && entry.at < end;
    let tracks = movie
        .tracks
        .iter()
        .map(|track| Track { format: track.format.clone(), name: track.name.clone(), entries: track.entries.iter().filter(inside).copied().collect() })
        .filter(|track| !track.entries.is_empty())
        .collect();
    Some(Cut { tracks, start, end })
}

/// donde empezaria de verdad un corte
pub fn snapped(movie: &Movie, from: i64) -> i64 {
    movie.video().and_then(|video| video.entries.iter().rev().find(|entry| entry.key && entry.at <= from)).map_or(0, |entry| entry.at)
}

pub fn write(source: &mut (impl Read + Seek), out: &mut impl Write, cut: &Cut) -> io::Result<()> {
    let mut buffer = Vec::new();
    mp4::write(out, &cut.tracks, cut.start, cut.end, |out, track, sample| {
        let entry = &cut.tracks[track].entries[sample];
        source.seek(SeekFrom::Start(entry.offset))?;
        buffer.resize(entry.size as usize, 0);
        source.read_exact(&mut buffer)?;
        out.write_all(&buffer)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SECOND;
    use crate::mp4::tests::{saved, sound, video};
    use std::io::Cursor;

    #[test]
    fn a_cut_keeps_every_track_in_time() {
        let end = 20 * SECOND;
        let file = saved(&[video(1200, 0), sound("Mezcla", 0, end), sound("Juego", 0, end)], 0, end);
        let movie = mp4::read(&mut Cursor::new(&file)).unwrap();
        // 5.4 s baja al fotograma clave del segundo 5
        let cut = cut(&movie, 5 * SECOND + SECOND * 4 / 10, 12 * SECOND).unwrap();
        assert!((cut.start - 5 * SECOND).abs() < 200 && (cut.end - 12 * SECOND).abs() < 200);
        let mut out = Vec::new();
        write(&mut Cursor::new(&file), &mut out, &cut).unwrap();
        let short = mp4::read(&mut Cursor::new(&out)).unwrap();
        assert_eq!(short.tracks.len(), 3);
        assert!((short.length - 7 * SECOND).abs() < 20_000);
        assert!(short.tracks[0].entries[0].key && short.tracks[0].entries[0].at == 0);
        // el sonido empieza como mucho un bloque antes que la imagen
        for (_, track) in short.sounds() {
            let first = track.entries[0].at;
            assert!((-220_000..=0).contains(&first), "{first}");
        }
        // son los mismos datos
        let (old, new) = (&cut.tracks[1].entries[10], &short.tracks[1].entries[10]);
        assert_eq!(file[old.offset as usize], out[new.offset as usize]);
    }

    #[test]
    fn an_empty_cut_is_nothing() {
        let file = saved(&[video(120, 0)], 0, 2 * SECOND);
        let movie = mp4::read(&mut Cursor::new(&file)).unwrap();
        assert!(cut(&movie, SECOND, SECOND).is_none());
        assert_eq!(snapped(&movie, SECOND + 5), movie.tracks[0].entries[60].at);
    }
}

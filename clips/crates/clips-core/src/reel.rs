//! los ultimos segundos ya codificados (viven en memoria y nunca tocan el disco)

use std::collections::VecDeque;
use std::sync::Arc;

use crate::mp4::{Entry, Format, Track};

/// un trozo codificado de una pista
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    pub data: Arc<[u8]>,
    pub at: i64,
    pub lasts: i64,
    /// se puede empezar a ver desde aqui
    pub key: bool,
}

/// la pista de video es siempre la primera
pub struct Reel {
    tracks: Vec<VecDeque<Sample>>,
    keep: i64,
    most: usize,
    bytes: usize,
}

/// una copia de los ultimos segundos (comparte los datos con el bufer)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Take {
    pub tracks: Vec<Vec<Sample>>,
    pub start: i64,
    pub end: i64,
}

impl Reel {
    pub fn new(tracks: usize, keep: i64, most: usize) -> Self {
        Self { tracks: vec![VecDeque::new(); tracks.max(1)], keep, most, bytes: 0 }
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn set_keep(&mut self, keep: i64) {
        self.keep = keep;
        self.trim();
    }

    pub fn clear(&mut self) {
        self.tracks.iter_mut().for_each(VecDeque::clear);
        self.bytes = 0;
    }

    /// cuanto hay guardado
    pub fn length(&self) -> i64 {
        match (self.tracks[0].front(), self.tracks[0].back()) {
            (Some(first), Some(last)) => last.at + last.lasts - first.at,
            _ => 0,
        }
    }

    /// hasta donde llega una pista
    pub fn reaches(&self, track: usize) -> Option<i64> {
        self.tracks.get(track)?.back().map(|sample| sample.at + sample.lasts)
    }

    pub fn push(&mut self, track: usize, sample: Sample) {
        // nada sirve antes del primer fotograma clave
        if track == 0 && self.tracks[0].is_empty() && !sample.key {
            return;
        }
        let Some(list) = self.tracks.get_mut(track) else { return };
        self.bytes += sample.data.len();
        list.push_back(sample);
        self.trim();
    }

    fn trim(&mut self) {
        let Some(newest) = self.tracks[0].back().map(|sample| sample.at + sample.lasts) else {
            // sin video solo se guarda un poco de sonido
            for list in &mut self.tracks[1..] {
                while list.len() > 100 {
                    self.bytes -= list.pop_front().map_or(0, |sample| sample.data.len());
                }
            }
            return;
        };
        // se va un grupo entero solo cuando el siguiente ya cubre lo pedido
        loop {
            let Some(next) = self.tracks[0].iter().skip(1).find(|sample| sample.key).map(|sample| sample.at) else { break };
            if next > newest - self.keep && self.bytes <= self.most {
                break;
            }
            while self.tracks[0].front().is_some_and(|sample| sample.at < next) {
                self.bytes -= self.tracks[0].pop_front().map_or(0, |sample| sample.data.len());
            }
        }
        let Some(first) = self.tracks[0].front().map(|sample| sample.at) else { return };
        for list in &mut self.tracks[1..] {
            while list.front().is_some_and(|sample| sample.at + sample.lasts <= first) {
                self.bytes -= list.pop_front().map_or(0, |sample| sample.data.len());
            }
        }
    }

    /// lo que se vio en los ultimos segundos antes de un momento
    ///
    /// empieza en un fotograma clave asi que puede traer hasta un segundo de mas
    pub fn cut(&self, until: i64, length: i64) -> Option<Take> {
        let video: Vec<&Sample> = self.tracks[0].iter().filter(|sample| sample.at < until).collect();
        let from = video.iter().rposition(|sample| sample.key && sample.at <= until - length).or_else(|| video.iter().position(|sample| sample.key))?;
        let video: Vec<Sample> = video[from..].iter().map(|sample| (*sample).clone()).collect();
        let start = video.first()?.at;
        let end = video.last().map(|sample| sample.at + sample.lasts)?;
        let mut tracks = vec![video];
        for list in &self.tracks[1..] {
            tracks.push(list.iter().filter(|sample| sample.at + sample.lasts > start && sample.at < end).cloned().collect());
        }
        Some(Take { tracks, start, end })
    }
}

impl Take {
    pub fn bytes(&self) -> usize {
        self.tracks.iter().flatten().map(|sample| sample.data.len()).sum()
    }

    /// escribe el clip (las pistas sin nada no se escriben)
    pub fn write(&self, out: &mut impl std::io::Write, formats: &[(Format, String)]) -> std::io::Result<()> {
        let used: Vec<usize> = (0..self.tracks.len().min(formats.len())).filter(|&track| !self.tracks[track].is_empty()).collect();
        let tracks: Vec<Track> = used
            .iter()
            .map(|&track| Track {
                format: formats[track].0.clone(),
                name: formats[track].1.clone(),
                entries: self.tracks[track].iter().map(|s| Entry { offset: 0, size: s.data.len() as u32, at: s.at, lasts: s.lasts, key: s.key }).collect(),
            })
            .collect();
        crate::mp4::write(out, &tracks, self.start, self.end, |out, track, index| out.write_all(&self.tracks[used[track]][index].data))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SECOND;

    const STEP: i64 = SECOND / 10;

    fn sample(at: i64, key: bool) -> Sample {
        Sample { data: vec![0; 100].into(), at, lasts: STEP, key }
    }

    /// diez fotogramas por segundo y uno clave cada segundo
    fn filled(seconds: i64, keep: i64) -> Reel {
        let mut reel = Reel::new(2, keep * SECOND, usize::MAX);
        for index in 0..seconds * 10 {
            reel.push(0, sample(index * STEP, index % 10 == 0));
            reel.push(1, sample(index * STEP, true));
        }
        reel
    }

    #[test]
    fn keeps_what_was_asked_and_at_most_one_group_more() {
        let reel = filled(100, 30);
        assert!(reel.length() >= 30 * SECOND && reel.length() <= 31 * SECOND, "{}", reel.length());
        assert!(reel.tracks[0][0].key);
        // el sonido no se queda mas atras que el video
        assert!(reel.tracks[1][0].at >= reel.tracks[0][0].at);
        assert_eq!(reel.bytes(), reel.tracks.iter().flatten().map(|s| s.data.len()).sum::<usize>());
    }

    #[test]
    fn a_take_starts_at_a_key_frame_and_covers_the_length() {
        let reel = filled(60, 30);
        let take = reel.cut(60 * SECOND, 10 * SECOND).unwrap();
        assert!(take.tracks[0][0].key);
        assert_eq!((take.start, take.end), (50 * SECOND, 60 * SECOND));
        // a mitad de un grupo se toma el fotograma clave anterior
        let take = reel.cut(60 * SECOND - 5 * STEP, 10 * SECOND).unwrap();
        assert_eq!(take.start, 49 * SECOND);
        assert!(take.end <= 60 * SECOND - 5 * STEP);
        // si hay menos de lo pedido se entrega lo que hay
        let short = filled(5, 30).cut(5 * SECOND, 30 * SECOND).unwrap();
        assert_eq!(short.start, 0);
        assert!(Reel::new(1, SECOND, 1).cut(0, SECOND).is_none());
    }

    #[test]
    fn never_grows_past_its_limit() {
        let mut reel = Reel::new(1, 1000 * SECOND, 5_000);
        for index in 0..5000 {
            reel.push(0, sample(index * STEP, index % 10 == 0));
            assert!(reel.bytes() <= 5_000 + 1_000);
        }
        // antes del primer fotograma clave no se guarda nada
        let mut reel = Reel::new(1, SECOND, 5_000);
        reel.push(0, sample(0, false));
        assert_eq!(reel.bytes(), 0);
    }
}

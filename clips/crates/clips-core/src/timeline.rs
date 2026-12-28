//! sonido colocado por el momento en que sono (los silencios quedan solos porque nadie escribe ahi)

/// un trozo circular de sonido estereo donde cada fuente escribe en su momento
pub struct Timeline {
    data: Vec<f32>,
    frames: i64,
    /// lo anterior ya se leyo y no se puede escribir
    read: i64,
}

impl Timeline {
    pub fn new(seconds: u32, from: i64) -> Self {
        let frames = i64::from(seconds.max(1)) * i64::from(crate::RATE);
        Self { data: vec![0.0; frames as usize * 2], frames, read: from }
    }

    pub fn add(&mut self, at: i64, stereo: &[f32]) {
        let last = self.read + self.frames;
        for (index, pair) in stereo.as_chunks::<2>().0.iter().enumerate() {
            let frame = at + index as i64;
            // tarde o demasiado pronto no hay donde ponerlo
            if frame < self.read || frame >= last {
                continue;
            }
            let place = (frame.rem_euclid(self.frames) * 2) as usize;
            self.data[place] += pair[0];
            self.data[place + 1] += pair[1];
        }
    }

    /// entrega el siguiente trozo y deja su sitio en silencio
    pub fn take(&mut self, out: &mut [f32]) {
        for (index, pair) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let place = ((self.read + index as i64).rem_euclid(self.frames) * 2) as usize;
            *pair = [std::mem::take(&mut self.data[place]), std::mem::take(&mut self.data[place + 1])];
        }
        self.read += (out.len() / 2) as i64;
    }

    pub fn position(&self) -> i64 {
        self.read
    }
}

/// une los paquetes de un aparato aunque su reloj no vaya igual que el del equipo
///
/// un hueco grande es silencio de verdad y uno pequeno es deriva que se corrige estirando apenas el sonido
#[derive(Default)]
pub struct Stitcher {
    next: Option<i64>,
    lean: f32,
}

/// a partir de aqui (diez milisegundos) ya no es deriva
const JUMP: i64 = 480;
/// por debajo de esto no se toca nada (un milisegundo)
const CLOSE: f32 = 48.0;

impl Stitcher {
    /// donde va un paquete que dice sonar en `at` y como queda
    pub fn place(&mut self, at: i64, stereo: &[f32]) -> (i64, Vec<f32>) {
        let frames = (stereo.len() / 2) as i64;
        let Some(next) = self.next.filter(|next| (at - next).abs() <= JUMP) else {
            self.next = Some(at + frames);
            self.lean = 0.0;
            return (at, stereo.to_vec());
        };
        // la diferencia se promedia porque las marcas de tiempo tiemblan
        self.lean = self.lean * 0.95 + (at - next) as f32 * 0.05;
        let change = if self.lean > CLOSE { 1 } else if self.lean < -CLOSE { -1 } else { 0 };
        let placed = if change == 0 || frames < 16 { stereo.to_vec() } else { stretched(stereo, (frames + change) as usize) };
        self.next = Some(next + (placed.len() / 2) as i64);
        (next, placed)
    }
}

fn stretched(stereo: &[f32], frames: usize) -> Vec<f32> {
    let old = stereo.len() / 2;
    let step = (old - 1) as f32 / (frames - 1).max(1) as f32;
    let mut out = Vec::with_capacity(frames * 2);
    for index in 0..frames {
        let from = index as f32 * step;
        let (left, part) = (from as usize, from.fract());
        let right = (left + 1).min(old - 1);
        for channel in 0..2 {
            out.push(stereo[left * 2 + channel] * (1.0 - part) + stereo[right * 2 + channel] * part);
        }
    }
    out
}

/// que nada pase del maximo sin que suene cortado
pub fn soften(value: f32) -> f32 {
    let size = value.abs();
    if size <= 0.8 { value } else { (0.8 + 0.2 * ((size - 0.8) / 0.2).tanh()) * value.signum() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_fills_itself_and_sources_add_up() {
        let mut line = Timeline::new(1, 100);
        line.add(102, &[0.5, 0.5, 0.25, 0.25]);
        line.add(103, &[0.25, 0.25]);
        // esto llega tarde y no se escucha en otro sitio
        line.add(50, &[1.0; 20]);
        let mut out = [9.0; 10];
        line.take(&mut out);
        assert_eq!(out, [0.0, 0.0, 0.0, 0.0, 0.5, 0.5, 0.5, 0.5, 0.0, 0.0]);
        // el sitio leido queda limpio para la siguiente vuelta
        let mut round = vec![9.0; 48_000 * 2];
        line.take(&mut round);
        assert!(round.iter().all(|value| *value == 0.0));
    }

    #[test]
    fn a_device_with_another_clock_stays_in_time() {
        // un aparato que entrega 480 muestras cada 480.05 del reloj del equipo durante media hora
        let mut stitcher = Stitcher::default();
        let packet = vec![0.1_f32; 960];
        let mut worst = 0;
        let mut end = None;
        for index in 0..180_000_i64 {
            let at = index * 480 + index / 20;
            let (place, data) = stitcher.place(at, &packet);
            if let Some(end) = end {
                assert_eq!(place, end, "sin huecos ni encimas");
            }
            end = Some(place + (data.len() / 2) as i64);
            worst = worst.max((place - at).abs());
        }
        assert!(worst < 200, "{worst}");
    }

    #[test]
    fn a_real_pause_is_kept() {
        let mut stitcher = Stitcher::default();
        assert_eq!(stitcher.place(0, &[0.0; 960]).0, 0);
        assert_eq!(stitcher.place(48_000, &[0.0; 960]).0, 48_000);
        assert!(soften(3.0) <= 1.0 && soften(-3.0) >= -1.0 && soften(0.5) == 0.5);
    }
}

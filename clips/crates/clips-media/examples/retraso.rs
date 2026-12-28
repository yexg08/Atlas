//! un golpe en la muestra diez mil para medir lo que se atrasa el codificador (`retraso <archivo.mp4>`)

use clips_core::mp4::{Entry, Track};
use clips_core::{BLOCK, ticks_at};

fn main() {
    clips_media::prepare().unwrap();
    let mut encoder = clips_media::aac::AacEncoder::new().unwrap();
    let mut sound = vec![0.0_f32; BLOCK * 2 * 40];
    sound[20_000] = 0.9;
    sound[20_001] = 0.9;
    let mut samples = Vec::new();
    for (index, block) in sound.chunks(BLOCK * 2).enumerate() {
        encoder.encode((index * BLOCK) as i64, block, &mut samples).unwrap();
    }
    let entries = samples.iter().map(|s| Entry { offset: 0, size: s.data.len() as u32, at: s.at, lasts: s.lasts, key: true }).collect();
    let track = Track { format: encoder.format(), name: "Mezcla".into(), entries };
    let mut out = std::fs::File::create(std::env::args().nth(1).unwrap()).unwrap();
    clips_core::mp4::write(&mut out, &[track], 0, ticks_at(BLOCK as i64 * 36), |out, _, index| std::io::Write::write_all(out, &samples[index].data)).unwrap();
}

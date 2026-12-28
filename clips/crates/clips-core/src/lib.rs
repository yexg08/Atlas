//! lo que atlas clips puede hacer sin pantalla ni sonido (todo se prueba en cualquier equipo)

pub mod games;
pub mod hotkey;
pub mod journal;
pub mod library;
pub mod mp4;
pub mod nal;
pub mod reel;
pub mod remote;
pub mod settings;
pub mod timeline;
pub mod trim;

/// el tiempo se cuenta en unidades de cien nanosegundos como en Windows
pub const SECOND: i64 = 10_000_000;

/// muestras de sonido por segundo en todas las pistas
pub const RATE: u32 = 48_000;

/// muestras de sonido en un bloque AAC
pub const BLOCK: usize = 1024;

/// la muestra de sonido que suena en un momento
pub fn frame_at(ticks: i64) -> i64 {
    (i128::from(ticks) * i128::from(RATE)).div_euclid(i128::from(SECOND)) as i64
}

/// el momento en que suena una muestra
pub fn ticks_at(frame: i64) -> i64 {
    (i128::from(frame) * i128::from(SECOND)).div_euclid(i128::from(RATE)) as i64
}

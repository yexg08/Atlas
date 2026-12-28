//! sonido a AAC con el codificador de Windows

use std::sync::Arc;

use clips_core::mp4::Format;
use clips_core::reel::Sample;
use clips_core::{BLOCK, RATE, SECOND, ticks_at};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};

use crate::{Result, Step};

pub struct AacEncoder {
    transform: IMFTransform,
    config: Vec<u8>,
    /// la muestra donde empieza el siguiente bloque codificado
    next: Option<i64>,
}

impl AacEncoder {
    pub fn new() -> Result<AacEncoder> {
        let transform: IMFTransform = unsafe { CoCreateInstance(&AACMFTEncoder, None, CLSCTX_INPROC_SERVER) }.step("codificador de sonido")?;
        let kind = |sub| -> Result<IMFMediaType> {
            let kind = unsafe { MFCreateMediaType() }.step("formato de sonido")?;
            unsafe {
                kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).step("formato de sonido")?;
                kind.SetGUID(&MF_MT_SUBTYPE, &sub).step("formato de sonido")?;
                kind.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE).step("formato de sonido")?;
                kind.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2).step("formato de sonido")?;
                kind.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16).step("formato de sonido")?;
            }
            Ok(kind)
        };
        let input = kind(MFAudioFormat_PCM)?;
        unsafe { input.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4) }.step("formato de sonido")?;
        unsafe { input.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, RATE * 4) }.step("formato de sonido")?;
        let output = kind(MFAudioFormat_AAC)?;
        // 192 kbps
        unsafe { output.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 24_000) }.step("formato de sonido")?;
        unsafe {
            transform.SetInputType(0, &input, 0).step("formato de sonido")?;
            transform.SetOutputType(0, &output, 0).step("formato de sonido")?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0).step("sonido")?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0).step("sonido")?;
        }
        let current = unsafe { transform.GetOutputCurrentType(0) }.step("formato de sonido")?;
        let mut data = vec![0; unsafe { current.GetBlobSize(&MF_MT_USER_DATA) }.step("formato de sonido")? as usize];
        unsafe { current.GetBlob(&MF_MT_USER_DATA, &mut data, None) }.step("formato de sonido")?;
        // los primeros doce bytes son una cabecera de Windows
        let config = data.get(12..).filter(|config| config.len() >= 2).ok_or("formato de sonido")?.to_vec();
        Ok(AacEncoder { transform, config, next: None })
    }

    pub fn format(&self) -> Format {
        Format::Aac { rate: RATE, channels: 2, config: self.config.clone() }
    }

    /// codifica un bloque estereo que empieza en la muestra `frame`
    pub fn encode(&mut self, frame: i64, stereo: &[f32], out: &mut Vec<Sample>) -> Result<()> {
        debug_assert_eq!(stereo.len(), BLOCK * 2);
        // el codificador de Windows no atrasa el sonido (medido con el ejemplo `retraso`)
        self.next.get_or_insert(frame);
        let size = stereo.len() * 2;
        let buffer = unsafe { MFCreateMemoryBuffer(size as u32) }.step("sonido")?;
        let mut data = std::ptr::null_mut();
        unsafe {
            buffer.Lock(&mut data, None, None).step("sonido")?;
            // SAFETY (el bufer mide justo estas muestras de dos bytes)
            let to = std::slice::from_raw_parts_mut(data.cast::<i16>(), stereo.len());
            for (to, from) in to.iter_mut().zip(stereo) {
                *to = (clips_core::timeline::soften(*from) * 32767.0) as i16;
            }
            buffer.Unlock().step("sonido")?;
            buffer.SetCurrentLength(size as u32).step("sonido")?;
        }
        let sample = unsafe { MFCreateSample() }.step("sonido")?;
        unsafe {
            sample.AddBuffer(&buffer).step("sonido")?;
            sample.SetSampleTime(ticks_at(frame)).step("sonido")?;
            sample.SetSampleDuration(BLOCK as i64 * SECOND / i64::from(RATE)).step("sonido")?;
            self.transform.ProcessInput(0, &sample, 0).step("codificar el sonido")?;
        }
        loop {
            let sample = unsafe { MFCreateSample() }.step("sonido")?;
            let buffer = unsafe { MFCreateMemoryBuffer(8192) }.step("sonido")?;
            unsafe { sample.AddBuffer(&buffer) }.step("sonido")?;
            let mut data = [MFT_OUTPUT_DATA_BUFFER { pSample: std::mem::ManuallyDrop::new(Some(sample)), ..Default::default() }];
            let mut status = 0;
            let result = unsafe { self.transform.ProcessOutput(0, &mut data, &mut status) };
            // SAFETY (cada campo se toma una vez y no se vuelve a usar)
            let sample = unsafe { std::mem::ManuallyDrop::take(&mut data[0].pSample) };
            unsafe { std::mem::ManuallyDrop::drop(&mut data[0].pEvents) };
            match result {
                Ok(()) => {}
                Err(error) if error.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(()),
                Err(error) => return Err(format!("sonido codificado ({error})")),
            }
            let Some(sample) = sample else { return Ok(()) };
            // los bloques van seguidos asi que basta contarlos
            let first = self.next.unwrap_or(frame);
            self.next = Some(first + BLOCK as i64);
            let (at, next) = (ticks_at(first), ticks_at(first + BLOCK as i64));
            out.push(Sample { data: Arc::from(crate::video::contents(&sample)?), at, lasts: next - at, key: true });
        }
    }
}

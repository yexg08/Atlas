//! ver y oir lo que hay en un clip

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use clips_core::mp4::{Format, Movie, Track};
use clips_core::{BLOCK, RATE, frame_at};
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::{GUID, HSTRING, Interface};

use crate::gpu::Gpu;
use crate::{Result, Step};

/// una imagen lista para mostrar
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub at: i64,
    pub width: u32,
    pub height: u32,
    /// azul verde rojo y opacidad
    pub pixels: Vec<u8>,
}

/// las imagenes de un clip en orden
pub struct VideoReader {
    reader: IMFSourceReader,
    size: (u32, u32),
    /// las filas vienen de abajo arriba
    upside: bool,
    row: usize,
}

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

/// una medida que cabe en otra sin deformarse y con numeros pares
pub fn inside(size: (u32, u32), most: (u32, u32)) -> (u32, u32) {
    let scale = (f64::from(most.0) / f64::from(size.0.max(1))).min(f64::from(most.1) / f64::from(size.1.max(1))).min(1.0);
    let even = |value: u32| ((f64::from(value) * scale / 2.0).round() as u32 * 2).max(2);
    (even(size.0), even(size.1))
}

fn source(path: &Path, gpu: Option<&Gpu>) -> Result<IMFSourceReader> {
    let mut attributes = None;
    unsafe { MFCreateAttributes(&mut attributes, 3) }.step("abrir el clip")?;
    let attributes = attributes.ok_or("abrir el clip")?;
    unsafe { attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1) }.step("abrir el clip")?;
    if let Some(gpu) = gpu {
        let (mut token, mut manager) = (0, None);
        unsafe { MFCreateDXGIDeviceManager(&mut token, &mut manager) }.step("grafica")?;
        let manager = manager.ok_or("grafica")?;
        unsafe {
            manager.ResetDevice(&gpu.device, token).step("grafica")?;
            attributes.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &manager).step("grafica")?;
            attributes.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1).step("grafica")?;
        }
    }
    let reader = unsafe { MFCreateSourceReaderFromURL(&HSTRING::from(path), &attributes) }.step("abrir el clip")?;
    unsafe {
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false).step("abrir el clip")?;
        reader.SetStreamSelection(VIDEO, true).step("el clip no tiene imagen")?;
    }
    Ok(reader)
}

fn ask(reader: &IMFSourceReader, kind: &GUID, size: Option<(u32, u32)>) -> Result<IMFMediaType> {
    let wanted = unsafe { MFCreateMediaType() }.step("formato")?;
    unsafe {
        wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).step("formato")?;
        wanted.SetGUID(&MF_MT_SUBTYPE, kind).step("formato")?;
        if let Some((width, height)) = size {
            wanted.SetUINT64(&MF_MT_FRAME_SIZE, (u64::from(width) << 32) | u64::from(height)).step("formato")?;
        }
        reader.SetCurrentMediaType(VIDEO, None, &wanted).step("formato del video")?;
        reader.GetCurrentMediaType(VIDEO).step("formato del video")
    }
}

fn frame_size(kind: &IMFMediaType) -> (u32, u32) {
    let size = unsafe { kind.GetUINT64(&MF_MT_FRAME_SIZE) }.unwrap_or(0);
    ((size >> 32) as u32, size as u32)
}

fn go(reader: &IMFSourceReader, at: i64) -> Result<()> {
    unsafe { reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(at.max(0))) }.step("moverse por el clip")
}

/// la siguiente muestra (`None` al final)
fn next(reader: &IMFSourceReader) -> Result<Option<(i64, IMFSample)>> {
    loop {
        let (mut flags, mut at, mut sample) = (0, 0, None);
        unsafe { reader.ReadSample(VIDEO, 0, None, Some(&mut flags), Some(&mut at), Some(&mut sample)) }.step("leer el video")?;
        if let Some(sample) = sample {
            return Ok(Some((at, sample)));
        }
        if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 | MF_SOURCE_READERF_ERROR.0) as u32 != 0 {
            return Ok(None);
        }
    }
}

impl VideoReader {
    /// abre un clip para verlo a un tamano que quepa en `most`
    pub fn open(path: &Path, most: (u32, u32)) -> Result<VideoReader> {
        // con la grafica es mucho mas liviano y sin ella tambien funciona
        let gpu = crate::gpu::adapters().first().and_then(|adapter| Gpu::open(adapter).ok());
        match gpu.and_then(|gpu| Self::with(path, most, Some(&gpu)).ok()) {
            Some(reader) => Ok(reader),
            None => Self::with(path, most, None),
        }
    }

    fn with(path: &Path, most: (u32, u32), gpu: Option<&Gpu>) -> Result<VideoReader> {
        let reader = source(path, gpu)?;
        let native = frame_size(&unsafe { reader.GetNativeMediaType(VIDEO, 0) }.step("formato del video")?);
        let kind = ask(&reader, &MFVideoFormat_RGB32, Some(inside(native, most)))?;
        let size = frame_size(&kind);
        if size.0 == 0 || size.1 == 0 {
            return Err("el clip no tiene tamano".into());
        }
        let stride = unsafe { kind.GetUINT32(&MF_MT_DEFAULT_STRIDE) }.map_or(size.0 as i32 * 4, |value| value as i32);
        Ok(VideoReader { reader, size, upside: stride < 0, row: stride.unsigned_abs().max(size.0 * 4) as usize })
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// la siguiente imagen sera la del fotograma clave anterior a `at`
    pub fn seek(&mut self, at: i64) -> Result<()> {
        go(&self.reader, at)
    }

    pub fn next(&mut self) -> Result<Option<Picture>> {
        let Some((at, sample)) = next(&self.reader)? else { return Ok(None) };
        let bytes = crate::video::contents(&sample)?;
        let (wide, tall) = (self.size.0 as usize * 4, self.size.1 as usize);
        if bytes.len() < self.row * (tall - 1) + wide {
            return Err("la imagen llego incompleta".into());
        }
        let mut pixels = Vec::with_capacity(wide * tall);
        for row in 0..tall {
            let row = if self.upside { tall - 1 - row } else { row };
            pixels.extend_from_slice(&bytes[row * self.row..row * self.row + wide]);
        }
        // el sistema deja la opacidad sin escribir
        pixels.iter_mut().skip(3).step_by(4).for_each(|alpha| *alpha = 255);
        Ok(Some(Picture { at, width: self.size.0, height: self.size.1, pixels }))
    }

    /// la imagen que se ve en un momento
    pub fn at(&mut self, at: i64) -> Result<Option<Picture>> {
        self.seek(at)?;
        let mut last = None;
        while let Some(picture) = self.next()? {
            if picture.at > at && last.is_some() {
                break;
            }
            let enough = picture.at >= at;
            last = Some(picture);
            if enough {
                break;
            }
        }
        Ok(last)
    }
}

/// las imagenes de un clip dentro de la grafica (para volver a codificar)
pub struct TextureReader {
    reader: IMFSourceReader,
    size: (u32, u32),
}

impl TextureReader {
    pub fn open(path: &Path, gpu: &Gpu, size: (u32, u32)) -> Result<TextureReader> {
        let reader = source(path, Some(gpu))?;
        ask(&reader, &MFVideoFormat_NV12, None)?;
        Ok(TextureReader { reader, size })
    }

    pub fn seek(&mut self, at: i64) -> Result<()> {
        go(&self.reader, at)
    }

    /// momento textura lugar en la textura y tamano visible
    pub fn next(&mut self) -> Result<Option<(i64, ID3D11Texture2D, u32, (u32, u32), IMFSample)>> {
        let Some((at, sample)) = next(&self.reader)? else { return Ok(None) };
        let buffer: IMFDXGIBuffer = unsafe { sample.GetBufferByIndex(0) }.and_then(|buffer| buffer.cast()).step("la imagen no esta en la grafica")?;
        let mut texture: Option<ID3D11Texture2D> = None;
        unsafe { buffer.GetResource(&ID3D11Texture2D::IID, (&raw mut texture).cast()) }.step("la imagen no esta en la grafica")?;
        let slice = unsafe { buffer.GetSubresourceIndex() }.step("la imagen no esta en la grafica")?;
        // la muestra se devuelve porque mientras viva nadie reutiliza su textura
        Ok(Some((at, texture.ok_or("la imagen no esta en la grafica")?, slice, self.size, sample)))
    }
}

/// el sonido de una pista
pub struct SoundReader {
    file: File,
    track: Track,
    next: usize,
    /// la muestra donde empieza lo siguiente que salga
    head: Option<i64>,
    decoder: IMFTransform,
    config: Vec<u8>,
}

fn decoder(config: &[u8], rate: u32, channels: u16) -> Result<IMFTransform> {
    let decoder: IMFTransform = unsafe { CoCreateInstance(&CMSAACDecMFT, None, CLSCTX_INPROC_SERVER) }.step("abrir el sonido")?;
    unsafe {
        let input = MFCreateMediaType().step("sonido")?;
        input.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).step("sonido")?;
        input.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC).step("sonido")?;
        input.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate).step("sonido")?;
        input.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, u32::from(channels)).step("sonido")?;
        input.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0).step("sonido")?;
        input.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16).step("sonido")?;
        // la cabecera de Windows (sin perfil declarado) y los datos del codificador
        let mut data = vec![0, 0, 0xFE, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        data.extend_from_slice(config);
        input.SetBlob(&MF_MT_USER_DATA, &data).step("sonido")?;
        decoder.SetInputType(0, &input, 0).step("sonido")?;
        // de lo que ofrece se elige el que tiene decimales
        let output = (0..)
            .map_while(|index| decoder.GetOutputAvailableType(0, index).ok())
            .find(|kind| kind.GetGUID(&MF_MT_SUBTYPE).is_ok_and(|kind| kind == MFAudioFormat_Float))
            .ok_or("sonido")?;
        decoder.SetOutputType(0, &output, 0).step("sonido")?;
        decoder.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0).step("sonido")?;
    }
    Ok(decoder)
}

impl SoundReader {
    /// `track` es el numero de la pista dentro del archivo
    pub fn open(path: &Path, movie: &Movie, track: usize) -> Result<SoundReader> {
        let track = movie.tracks.get(track).ok_or("esa pista no existe")?.clone();
        let Format::Aac { rate, channels, config } = track.format.clone() else { return Err("esa pista no es de sonido".into()) };
        if rate != RATE {
            return Err("ese sonido no es de Atlas Clips".into());
        }
        let decoder = decoder(&config, rate, channels)?;
        Ok(SoundReader { file: File::open(path).map_err(|error| error.to_string())?, track, next: 0, head: None, decoder, config })
    }

    pub fn seek(&mut self, at: i64) -> Result<()> {
        let index = self.track.entries.partition_point(|entry| entry.at + entry.lasts <= at);
        // el bloque anterior hace falta para que este suene completo
        self.next = index.saturating_sub(1);
        self.head = None;
        self.decoder = decoder(&self.config, RATE, 2)?;
        Ok(())
    }

    /// el siguiente trozo estereo y la muestra donde empieza
    pub fn next(&mut self) -> Result<Option<(i64, Vec<f32>)>> {
        while let Some(entry) = self.track.entries.get(self.next).copied() {
            self.next += 1;
            // el decodificador guarda un bloque asi que lo que sale es de antes de lo que entra
            self.head.get_or_insert(frame_at(entry.at + 100));
            let mut data = vec![0; entry.size as usize];
            self.file.seek(SeekFrom::Start(entry.offset)).and_then(|_| self.file.read_exact(&mut data)).map_err(|error| error.to_string())?;
            let sample = unsafe { MFCreateSample() }.step("sonido")?;
            let buffer = unsafe { MFCreateMemoryBuffer(entry.size.max(1)) }.step("sonido")?;
            unsafe {
                let mut to = std::ptr::null_mut();
                buffer.Lock(&mut to, None, None).step("sonido")?;
                // SAFETY (el bufer mide lo mismo que los datos)
                std::ptr::copy_nonoverlapping(data.as_ptr(), to, data.len());
                buffer.Unlock().step("sonido")?;
                buffer.SetCurrentLength(entry.size).step("sonido")?;
                sample.AddBuffer(&buffer).step("sonido")?;
                sample.SetSampleTime(entry.at.max(0)).step("sonido")?;
                self.decoder.ProcessInput(0, &sample, 0).step("sonido")?;
            }
            if let Some(stereo) = self.decoded()? {
                let head = self.head.unwrap_or_default();
                self.head = Some(head + (stereo.len() / 2) as i64);
                return Ok(Some((head, stereo)));
            }
        }
        Ok(None)
    }

    fn decoded(&self) -> Result<Option<Vec<f32>>> {
        let mut out = Vec::new();
        // con menos sitio del que pide no entrega nada ni dice por que
        let room = unsafe { self.decoder.GetOutputStreamInfo(0) }.step("sonido")?.cbSize.max((BLOCK * 8) as u32);
        loop {
            let sample = unsafe { MFCreateSample() }.step("sonido")?;
            let buffer = unsafe { MFCreateMemoryBuffer(room) }.step("sonido")?;
            unsafe { sample.AddBuffer(&buffer) }.step("sonido")?;
            let mut data = [MFT_OUTPUT_DATA_BUFFER { pSample: std::mem::ManuallyDrop::new(Some(sample)), ..Default::default() }];
            let mut status = 0;
            let result = unsafe { self.decoder.ProcessOutput(0, &mut data, &mut status) };
            // SAFETY (cada campo se toma una vez y no se vuelve a usar)
            let sample = unsafe { std::mem::ManuallyDrop::take(&mut data[0].pSample) };
            unsafe { std::mem::ManuallyDrop::drop(&mut data[0].pEvents) };
            match result {
                Ok(()) => {
                    let Some(sample) = sample else { break };
                    let bytes = crate::video::contents(&sample)?;
                    out.extend(bytes.as_chunks::<4>().0.iter().map(|value| f32::from_le_bytes(*value)));
                }
                Err(error) if error.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => break,
                Err(error) if error.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    let kind = unsafe { self.decoder.GetOutputAvailableType(0, 0) }.step("sonido")?;
                    unsafe { self.decoder.SetOutputType(0, &kind, 0) }.step("sonido")?;
                }
                Err(error) => return Err(format!("sonido ({error})")),
            }
        }
        Ok((!out.is_empty()).then_some(out))
    }
}

/// lee el indice de un clip
pub fn movie(path: &Path) -> Result<Movie> {
    File::open(path).and_then(|mut file| clips_core::mp4::read(&mut file)).map_err(|error| format!("No se pudo leer el clip. {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clips_core::ticks_at;

    #[test]
    fn a_picture_is_made_smaller_in_even_numbers() {
        assert_eq!(inside((1920, 1080), (960, 540)), (960, 540));
        assert_eq!(inside((1920, 1080), (320, 320)), (320, 180));
        assert_eq!(inside((640, 360), (1920, 1080)), (640, 360));
        assert_eq!(inside((642, 398), (300, 300)), (300, 186));
        assert_eq!(inside((0, 0), (10, 10)).0 % 2, 0);
    }

    /// un golpe sale en la misma muestra en que entro (con los codificadores de Windows)
    #[test]
    fn sound_comes_back_at_the_same_moment() {
        // un Windows sin paquete multimedia no tiene con que probar
        if crate::prepare().is_err() {
            return;
        }
        let Ok(mut encoder) = crate::aac::AacEncoder::new() else { return };
        let mut sound = vec![0.0_f32; BLOCK * 2 * 40];
        (sound[20_000], sound[20_001]) = (0.9, 0.9);
        let mut samples = Vec::new();
        for (index, block) in sound.chunks(BLOCK * 2).enumerate() {
            encoder.encode((index * BLOCK) as i64, block, &mut samples).unwrap();
        }
        let path = std::env::temp_dir().join(format!("atlas-clips-golpe-{}.mp4", std::process::id()));
        let entries = samples.iter().map(|s| clips_core::mp4::Entry { offset: 0, size: s.data.len() as u32, at: s.at, lasts: s.lasts, key: true }).collect();
        let track = Track { format: encoder.format(), name: "Mezcla".into(), entries };
        let mut file = File::create(&path).unwrap();
        clips_core::mp4::write(&mut file, &[track], 0, ticks_at(BLOCK as i64 * 36), |out, _, index| std::io::Write::write_all(out, &samples[index].data)).unwrap();
        drop(file);
        let movie = movie(&path).unwrap();
        for from in [0, ticks_at(9_000)] {
            let mut reader = SoundReader::open(&path, &movie, 0).unwrap();
            reader.seek(from).unwrap();
            let mut loudest = (0, 0.0_f32);
            while let Some((start, stereo)) = reader.next().unwrap() {
                for (index, pair) in stereo.as_chunks::<2>().0.iter().enumerate() {
                    if pair[0].abs() > loudest.1 {
                        loudest = (start + index as i64, pair[0].abs());
                    }
                }
            }
            assert!((loudest.0 - 10_000).abs() <= 2 && loudest.1 > 0.3, "{loudest:?} desde {from}");
        }
        std::fs::remove_file(path).unwrap();
    }
}

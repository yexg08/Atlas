//! el codificador de video de la grafica (Media Foundation) y el de Windows por si no hay otro

use std::sync::Arc;

use clips_core::mp4::Format;
use clips_core::nal::{self, Codec};
use clips_core::reel::Sample;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_NV12;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Variant::VARIANT;
use windows::core::{GUID, Interface};

use crate::gpu::Gpu;
use crate::{Result, Step};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spec {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bits: u32,
    pub hevc: bool,
}

pub struct VideoEncoder {
    transform: IMFTransform,
    /// los de la grafica avisan cuando quieren otra imagen
    events: Option<IMFMediaEventGenerator>,
    codec: Option<ICodecAPI>,
    gpu: Gpu,
    /// copia legible para el codificador de Windows
    staging: Option<ID3D11Texture2D>,
    spec: Spec,
    pub name: String,
    pub hardware: bool,
    wants: usize,
    inside: usize,
    headers: [Option<Vec<u8>>; 3],
}

fn pair(high: u32, low: u32) -> u64 {
    (u64::from(high) << 32) | u64::from(low)
}

/// los codificadores que ofrece Windows (los de una grafica o los de programa)
fn found(hevc: bool, gpu: Option<&Gpu>) -> Vec<IMFActivate> {
    let output = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: if hevc { MFVideoFormat_HEVC } else { MFVideoFormat_H264 } };
    let mut attributes = None;
    let flags = if let Some(gpu) = gpu {
        if unsafe { MFCreateAttributes(&mut attributes, 1) }.is_ok()
            && let Some(attributes) = &attributes
        {
            let mut luid = [0_u8; 8];
            luid[..4].copy_from_slice(&gpu.luid.LowPart.to_ne_bytes());
            luid[4..].copy_from_slice(&gpu.luid.HighPart.to_ne_bytes());
            let _ = unsafe { attributes.SetBlob(&MFT_ENUM_ADAPTER_LUID, &luid) };
        }
        MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER
    } else {
        MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER
    };
    let (mut list, mut count) = (std::ptr::null_mut(), 0);
    if unsafe { MFTEnum2(MFT_CATEGORY_VIDEO_ENCODER, flags, None, Some(&output), attributes.as_ref(), &mut list, &mut count) }.is_err() || list.is_null() {
        return Vec::new();
    }
    // SAFETY (Windows entrega `count` referencias y la lista se libera despues de tomarlas)
    let taken = unsafe { std::slice::from_raw_parts_mut(list, count as usize) }.iter_mut().filter_map(Option::take).collect();
    unsafe { CoTaskMemFree(Some(list.cast())) };
    taken
}

fn name_of(activate: &IMFActivate) -> String {
    let mut text = [0_u16; 128];
    let mut length = 0;
    let _ = unsafe { activate.GetString(&MFT_FRIENDLY_NAME_Attribute, &mut text, Some(&mut length)) };
    String::from_utf16_lossy(&text[..(length as usize).min(text.len())]).replace("Â®", "")
}

impl VideoEncoder {
    /// el mejor que funcione en esta grafica
    pub fn open(gpu: &Gpu, spec: Spec) -> Result<VideoEncoder> {
        // las pruebas pueden pedir el de programa
        if std::env::var_os("ATLAS_CLIPS_SOFTWARE").is_some() {
            return Self::open_software(gpu, spec);
        }
        let mut why = String::from("no hay codificador");
        for (hardware, activate) in found(spec.hevc, Some(gpu)).into_iter().map(|a| (true, a)).chain(found(spec.hevc, None).into_iter().map(|a| (false, a))) {
            match Self::with(gpu, spec, &activate, hardware) {
                Ok(encoder) => return Ok(encoder),
                Err(error) => why = format!("{} ({error})", name_of(&activate)),
            }
        }
        Err(why)
    }

    /// solo el de programa (para comparar y para equipos sin grafica)
    pub fn open_software(gpu: &Gpu, spec: Spec) -> Result<VideoEncoder> {
        found(spec.hevc, None).first().ok_or_else(|| "no hay codificador de programa".to_string()).and_then(|activate| Self::with(gpu, spec, activate, false))
    }

    fn with(gpu: &Gpu, spec: Spec, activate: &IMFActivate, hardware: bool) -> Result<VideoEncoder> {
        let transform: IMFTransform = unsafe { activate.ActivateObject() }.step("activar")?;
        if hardware {
            let attributes = unsafe { transform.GetAttributes() }.step("atributos")?;
            unsafe { attributes.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1) }.step("desbloquear")?;
            let (mut token, mut manager) = (0, None);
            unsafe { MFCreateDXGIDeviceManager(&mut token, &mut manager) }.step("grafica compartida")?;
            let manager = manager.ok_or("grafica compartida")?;
            unsafe { manager.ResetDevice(&gpu.device, token) }.step("grafica compartida")?;
            unsafe { transform.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, manager.as_raw() as usize) }.step("grafica del codificador")?;
        }
        let codec = transform.cast::<ICodecAPI>().ok();
        let output = unsafe { MFCreateMediaType() }.step("formato")?;
        unsafe {
            output.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).step("formato")?;
            output.SetGUID(&MF_MT_SUBTYPE, if spec.hevc { &MFVideoFormat_HEVC } else { &MFVideoFormat_H264 }).step("formato")?;
            output.SetUINT32(&MF_MT_AVG_BITRATE, spec.bits).step("formato")?;
            output.SetUINT64(&MF_MT_FRAME_SIZE, pair(spec.width, spec.height)).step("formato")?;
            output.SetUINT64(&MF_MT_FRAME_RATE, pair(spec.fps, 1)).step("formato")?;
            output.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1)).step("formato")?;
            output.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32).step("formato")?;
            let profile = if spec.hevc { eAVEncH265VProfile_Main_420_8.0 } else { eAVEncH264VProfile_High.0 };
            output.SetUINT32(&MF_MT_VIDEO_PROFILE, profile as u32).step("formato")?;
        }
        let tune = |id: &GUID, value: u32| codec.as_ref().is_some_and(|codec| unsafe { codec.SetValue(id, &VARIANT::from(value)) }.is_ok());
        // el peso sube en las escenas movidas y baja en las quietas
        if !(tune(&CODECAPI_AVEncCommonRateControlMode, eAVEncCommonRateControlMode_PeakConstrainedVBR.0 as u32) && tune(&CODECAPI_AVEncCommonMaxBitRate, spec.bits / 2 * 3)) {
            tune(&CODECAPI_AVEncCommonRateControlMode, eAVEncCommonRateControlMode_CBR.0 as u32);
        }
        tune(&CODECAPI_AVEncCommonMeanBitRate, spec.bits);
        // un fotograma clave por segundo y ninguno que dependa del siguiente
        tune(&CODECAPI_AVEncMPVGOPSize, spec.fps);
        tune(&CODECAPI_AVEncMPVDefaultBPictureCount, 0);
        if let Some(codec) = &codec {
            let _ = unsafe { codec.SetValue(&CODECAPI_AVLowLatencyMode, &VARIANT::from(true)) };
        }
        unsafe { transform.SetOutputType(0, &output, 0) }.step("formato de salida")?;

        let input = unsafe { MFCreateMediaType() }.step("formato")?;
        unsafe {
            input.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).step("formato")?;
            input.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12).step("formato")?;
            input.SetUINT64(&MF_MT_FRAME_SIZE, pair(spec.width, spec.height)).step("formato")?;
            input.SetUINT64(&MF_MT_FRAME_RATE, pair(spec.fps, 1)).step("formato")?;
            input.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1)).step("formato")?;
            input.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32).step("formato")?;
            transform.SetInputType(0, &input, 0).step("formato de entrada")?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0).step("empezar")?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0).step("empezar")?;
        }
        let events = if hardware { Some(transform.cast::<IMFMediaEventGenerator>().step("avisos")?) } else { None };
        let staging = if hardware {
            None
        } else {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: spec.width,
                Height: spec.height,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_NV12,
                SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_STAGING,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                ..Default::default()
            };
            let mut texture = None;
            unsafe { gpu.device.CreateTexture2D(&desc, None, Some(&mut texture)) }.step("copia de la imagen")?;
            texture
        };
        Ok(VideoEncoder { transform, events, codec, gpu: gpu.clone(), staging, spec, name: name_of(activate), hardware, wants: usize::from(!hardware), inside: 0, headers: Default::default() })
    }

    /// si puede recibir otra imagen ahora
    pub fn ready(&self) -> bool {
        self.wants > 0 && self.inside + 3 < crate::scale::ROUND
    }

    /// pide que la siguiente imagen sea clave
    pub fn force_key(&self) {
        if let Some(codec) = &self.codec {
            let _ = unsafe { codec.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &VARIANT::from(1_u32)) };
        }
    }

    pub fn submit(&mut self, texture: &ID3D11Texture2D, at: i64) -> Result<()> {
        let buffer = if self.hardware {
            let buffer = unsafe { MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, texture, 0, false) }.step("imagen")?;
            if let Ok(flat) = buffer.cast::<IMF2DBuffer>()
                && let Ok(length) = unsafe { flat.GetContiguousLength() }
            {
                let _ = unsafe { buffer.SetCurrentLength(length) };
            }
            buffer
        } else {
            self.readable(texture)?
        };
        let sample = unsafe { MFCreateSample() }.step("imagen")?;
        unsafe {
            sample.AddBuffer(&buffer).step("imagen")?;
            sample.SetSampleTime(at).step("imagen")?;
            sample.SetSampleDuration(clips_core::SECOND / i64::from(self.spec.fps)).step("imagen")?;
            self.transform.ProcessInput(0, &sample, 0).step("codificar")?;
        }
        self.inside += 1;
        if self.hardware {
            self.wants -= 1;
        }
        Ok(())
    }

    fn readable(&self, texture: &ID3D11Texture2D) -> Result<IMFMediaBuffer> {
        let staging = self.staging.as_ref().ok_or("copia de la imagen")?;
        let (width, height) = (self.spec.width as usize, self.spec.height as usize);
        let size = width * height * 3 / 2;
        let buffer = unsafe { MFCreateMemoryBuffer(size as u32) }.step("imagen")?;
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            self.gpu.context.CopyResource(staging, texture);
            self.gpu.context.Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped)).step("leer la imagen")?;
            let mut to = std::ptr::null_mut();
            let locked = buffer.Lock(&mut to, None, None);
            if locked.is_ok() {
                // SAFETY (el bufer mide lo mismo que las filas de brillo y color)
                for row in 0..height * 3 / 2 {
                    std::ptr::copy_nonoverlapping((mapped.pData as *const u8).add(row * mapped.RowPitch as usize), to.add(row * width), width);
                }
                let _ = buffer.Unlock();
            }
            self.gpu.context.Unmap(staging, 0);
            locked.step("imagen")?;
            buffer.SetCurrentLength(size as u32).step("imagen")?;
        }
        Ok(buffer)
    }

    /// recoge lo que ya esta codificado
    pub fn collect(&mut self, out: &mut Vec<Sample>) -> Result<()> {
        let Some(events) = self.events.clone() else {
            while self.one(out)? {}
            return Ok(());
        };
        loop {
            let event = match unsafe { events.GetEvent(MF_EVENT_FLAG_NO_WAIT) } {
                Ok(event) => event,
                Err(error) if error.code() == MF_E_NO_EVENTS_AVAILABLE => return Ok(()),
                Err(error) => return Err(format!("avisos del codificador ({error})")),
            };
            let kind = unsafe { event.GetType() }.step("aviso")?;
            if kind == METransformNeedInput.0 as u32 {
                self.wants += 1;
            } else if kind == METransformHaveOutput.0 as u32 {
                self.one(out)?;
            } else if kind == MEError.0 as u32 {
                return Err("el codificador fallo".into());
            }
        }
    }

    fn one(&mut self, out: &mut Vec<Sample>) -> Result<bool> {
        let info = unsafe { self.transform.GetOutputStreamInfo(0) }.step("salida")?;
        let own = info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0) as u32 != 0;
        let given = if own {
            None
        } else {
            let sample = unsafe { MFCreateSample() }.step("salida")?;
            let buffer = unsafe { MFCreateMemoryBuffer(info.cbSize.max(self.spec.width * self.spec.height)) }.step("salida")?;
            unsafe { sample.AddBuffer(&buffer) }.step("salida")?;
            Some(sample)
        };
        let mut data = [MFT_OUTPUT_DATA_BUFFER { pSample: std::mem::ManuallyDrop::new(given), ..Default::default() }];
        let mut status = 0;
        let result = unsafe { self.transform.ProcessOutput(0, &mut data, &mut status) };
        // SAFETY (cada campo se toma una vez y no se vuelve a usar)
        let sample = unsafe { std::mem::ManuallyDrop::take(&mut data[0].pSample) };
        unsafe { std::mem::ManuallyDrop::drop(&mut data[0].pEvents) };
        match result {
            Ok(()) => {}
            Err(error) if error.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(false),
            Err(error) if error.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                let next = unsafe { self.transform.GetOutputAvailableType(0, 0) }.step("formato de salida")?;
                unsafe { self.transform.SetOutputType(0, &next, 0) }.step("formato de salida")?;
                return Ok(true);
            }
            Err(error) => return Err(format!("salida del codificador ({error})")),
        }
        self.inside = self.inside.saturating_sub(1);
        let sample = sample.ok_or("el codificador no entrego nada")?;
        let at = unsafe { sample.GetSampleTime() }.step("salida")?;
        let bytes = contents(&sample)?;
        let mut picture = nal::picture(if self.spec.hevc { Codec::Hevc } else { Codec::H264 }, &bytes);
        for (kept, new) in self.headers.iter_mut().zip([picture.vps.take(), picture.sps.take(), picture.pps.take()]) {
            if new.is_some() {
                *kept = new;
            }
        }
        if !picture.data.is_empty() {
            out.push(Sample { data: Arc::from(picture.data), at, lasts: clips_core::SECOND / i64::from(self.spec.fps), key: picture.key });
        }
        Ok(true)
    }

    /// lo que necesita el MP4 (`None` antes del primer fotograma)
    pub fn format(&self) -> Option<Format> {
        let [vps, sps, pps] = &self.headers;
        let (sps, pps) = (sps.as_ref()?, pps.as_ref()?);
        let config = if self.spec.hevc { nal::hevc_config(vps.as_ref()?, sps, pps) } else { nal::avc_config(sps, pps) };
        Some(Format::Video { hevc: self.spec.hevc, width: self.spec.width as u16, height: self.spec.height as u16, config })
    }

    /// termina lo que queda dentro
    pub fn drain(&mut self, out: &mut Vec<Sample>) -> Result<()> {
        unsafe {
            self.transform.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0).step("terminar")?;
            self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0).step("terminar")?;
        }
        let limit = crate::now() + clips_core::SECOND * 2;
        while self.inside > 0 && crate::now() < limit {
            self.collect(out)?;
            if self.events.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        Ok(())
    }
}

impl Drop for VideoEncoder {
    fn drop(&mut self) {
        unsafe {
            let _ = self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
            let _ = self.transform.ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
            if let Ok(shutdown) = self.transform.cast::<IMFShutdown>() {
                let _ = shutdown.Shutdown();
            }
        }
    }
}

/// los bytes de una muestra de Media Foundation
pub fn contents(sample: &IMFSample) -> Result<Vec<u8>> {
    let buffer = unsafe { sample.ConvertToContiguousBuffer() }.step("leer la muestra")?;
    let (mut data, mut length) = (std::ptr::null_mut(), 0);
    unsafe { buffer.Lock(&mut data, None, Some(&mut length)) }.step("leer la muestra")?;
    // SAFETY (Windows dice cuantos bytes hay mientras el bufer esta tomado)
    let bytes = unsafe { std::slice::from_raw_parts(data, length as usize) }.to_vec();
    let _ = unsafe { buffer.Unlock() };
    Ok(bytes)
}

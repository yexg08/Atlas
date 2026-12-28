//! de la imagen de la pantalla a lo que pide el codificador (tamano fijo y color de video)

use std::mem::ManuallyDrop;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709, DXGI_FORMAT_NV12, DXGI_RATIONAL, DXGI_SAMPLE_DESC,
};
use windows::core::Interface;

use crate::capture::Frame;
use crate::gpu::Gpu;
use crate::{Result, Step};

/// texturas que rotan (el codificador todavia puede estar leyendo las anteriores)
pub const ROUND: usize = 12;

struct Machine {
    from: (u32, u32),
    /// la imagen ya viene en color de video
    video: bool,
    list: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    outputs: Vec<ID3D11VideoProcessorOutputView>,
}

pub struct Scaler {
    device: ID3D11VideoDevice,
    context: ID3D11VideoContext1,
    textures: Vec<ID3D11Texture2D>,
    next: usize,
    size: (u32, u32),
    fps: u32,
    machine: Option<Machine>,
}

/// donde cabe una imagen dentro de otra sin deformarse
pub fn fitted(from: (u32, u32), into: (u32, u32)) -> RECT {
    let (wide, tall) = (u64::from(from.0.max(1)), u64::from(from.1.max(1)));
    let (width, height) = (u64::from(into.0), u64::from(into.1));
    let (w, h) = if wide * height >= width * tall { (width, (tall * width / wide).max(2)) } else { ((wide * height / tall).max(2), height) };
    // en numeros pares porque el color va de dos en dos
    let (w, h) = if width - w <= 2 && height - h <= 2 { (width, height) } else { (w / 2 * 2, h / 2 * 2) };
    let (x, y) = ((width - w) / 4 * 2, (height - h) / 4 * 2);
    RECT { left: x as i32, top: y as i32, right: (x + w) as i32, bottom: (y + h) as i32 }
}

impl Scaler {
    pub fn new(gpu: &Gpu, size: (u32, u32), fps: u32) -> Result<Scaler> {
        let device: ID3D11VideoDevice = gpu.device.cast().step("la grafica no procesa video")?;
        let context: ID3D11VideoContext1 = gpu.context.cast().step("la grafica no procesa video")?;
        let desc = D3D11_TEXTURE2D_DESC {
            Width: size.0,
            Height: size.1,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_NV12,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            ..Default::default()
        };
        let textures = (0..ROUND)
            .map(|_| {
                let mut texture = None;
                unsafe { gpu.device.CreateTexture2D(&desc, None, Some(&mut texture)) }.step("texturas de video")?;
                texture.ok_or_else(|| "texturas de video".to_string())
            })
            .collect::<Result<_>>()?;
        Ok(Scaler { device, context, textures, next: 0, size, fps, machine: None })
    }

    fn machine(&mut self, from: (u32, u32), video: bool) -> Result<&Machine> {
        if self.machine.as_ref().is_none_or(|machine| (machine.from, machine.video) != (from, video)) {
            let rate = DXGI_RATIONAL { Numerator: self.fps, Denominator: 1 };
            let content = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputFrameRate: rate,
                InputWidth: from.0,
                InputHeight: from.1,
                OutputFrameRate: rate,
                OutputWidth: self.size.0,
                OutputHeight: self.size.1,
                Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
            };
            let list = unsafe { self.device.CreateVideoProcessorEnumerator(&content) }.step("cambio de tamano")?;
            let processor = unsafe { self.device.CreateVideoProcessor(&list, 0) }.step("cambio de tamano")?;
            let desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC { ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D, ..Default::default() };
            let outputs = self
                .textures
                .iter()
                .map(|texture| {
                    let mut view = None;
                    unsafe { self.device.CreateVideoProcessorOutputView(texture, &list, &desc, Some(&mut view)) }.step("salida de video")?;
                    view.ok_or_else(|| "salida de video".to_string())
                })
                .collect::<Result<_>>()?;
            let whole = RECT { left: 0, top: 0, right: self.size.0 as i32, bottom: self.size.1 as i32 };
            unsafe {
                self.context.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
                self.context.VideoProcessorSetStreamFrameFormat(&processor, 0, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);
                self.context.VideoProcessorSetStreamColorSpace1(&processor, 0, if video { DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709 } else { DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709 });
                self.context.VideoProcessorSetOutputColorSpace1(&processor, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709);
                self.context.VideoProcessorSetOutputTargetRect(&processor, true, Some(&whole));
                // negro donde la imagen no llega
                let black = D3D11_VIDEO_COLOR { Anonymous: D3D11_VIDEO_COLOR_0 { YCbCr: D3D11_VIDEO_COLOR_YCbCrA { Y: 16.0 / 255.0, Cb: 0.5, Cr: 0.5, A: 1.0 } } };
                self.context.VideoProcessorSetOutputBackgroundColor(&processor, true, &black);
            }
            self.machine = Some(Machine { from, video, list, processor, outputs });
        }
        self.machine.as_ref().ok_or_else(|| "cambio de tamano".to_string())
    }

    /// deja la imagen lista y devuelve su textura
    pub fn convert(&mut self, frame: &Frame) -> Result<ID3D11Texture2D> {
        self.convert_texture(&frame.texture, 0, (frame.width, frame.height))
    }

    /// `slice` es el lugar dentro de una textura con varias imagenes
    pub fn convert_texture(&mut self, texture: &ID3D11Texture2D, slice: u32, shown: (u32, u32)) -> Result<ID3D11Texture2D> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { texture.GetDesc(&mut desc) };
        let place = self.next;
        self.next = (self.next + 1) % self.textures.len();
        let size = self.size;
        let (device, context) = (self.device.clone(), self.context.clone());
        let machine = self.machine((desc.Width, desc.Height), desc.Format == DXGI_FORMAT_NV12)?;
        let view_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPIV { MipSlice: 0, ArraySlice: slice } },
            ..Default::default()
        };
        let mut view = None;
        unsafe { device.CreateVideoProcessorInputView(texture, &machine.list, &view_desc, Some(&mut view)) }.step("entrada de video")?;
        let source = RECT { left: 0, top: 0, right: shown.0.min(desc.Width) as i32, bottom: shown.1.min(desc.Height) as i32 };
        let target = fitted(shown, size);
        let mut stream = D3D11_VIDEO_PROCESSOR_STREAM { Enable: true.into(), pInputSurface: ManuallyDrop::new(view), ..Default::default() };
        let drawn = unsafe {
            context.VideoProcessorSetStreamSourceRect(&machine.processor, 0, true, Some(&source));
            context.VideoProcessorSetStreamDestRect(&machine.processor, 0, true, Some(&target));
            context.VideoProcessorBlt(&machine.processor, &machine.outputs[place], 0, std::slice::from_ref(&stream))
        };
        // SAFETY (la vista se solto una sola vez y ya no se usa)
        unsafe { ManuallyDrop::drop(&mut stream.pInputSurface) };
        drawn.step("convertir la imagen")?;
        Ok(self.textures[place].clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_fits_without_changing_its_shape() {
        let rect = |from, into| {
            let r = fitted(from, into);
            (r.left, r.top, r.right, r.bottom)
        };
        assert_eq!(rect((1920, 1080), (1920, 1080)), (0, 0, 1920, 1080));
        assert_eq!(rect((1366, 768), (1920, 1080)), (0, 0, 1920, 1080));
        assert_eq!(rect((1280, 1024), (1920, 1080)), (284, 0, 1634, 1080));
        assert_eq!(rect((3440, 1440), (1920, 1080)), (0, 138, 1920, 940));
        let tiny = fitted((1, 5000), (1920, 1080));
        assert!(tiny.right > tiny.left && tiny.bottom > tiny.top);
    }
}

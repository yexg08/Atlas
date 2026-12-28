//! la imagen de una pantalla o de una ventana (Windows.Graphics.Capture)

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Graphics::Capture::{Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureAccess, GraphicsCaptureAccessKind, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::core::Interface;

use crate::gpu::Gpu;
use crate::{Result, Step};

const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Monitor(isize),
    Window(isize),
}

pub struct Capture {
    winrt: IDirect3DDevice,
    item: GraphicsCaptureItem,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    size: SizeInt32,
    closed: Arc<AtomicBool>,
}

/// una imagen recien llegada (se devuelve a Windows al soltarla)
pub struct Frame {
    frame: Direct3D11CaptureFrame,
    pub texture: ID3D11Texture2D,
    pub width: u32,
    pub height: u32,
}

impl Drop for Frame {
    fn drop(&mut self) {
        let _ = self.frame.Close();
    }
}

impl Capture {
    pub fn open(gpu: &Gpu, target: Target, fps: u32) -> Result<Capture> {
        let dxgi: IDXGIDevice = gpu.device.cast().step("grafica")?;
        let winrt: IDirect3DDevice = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi) }.and_then(|device| device.cast()).step("grafica para capturar")?;
        let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>().step("captura de Windows")?;
        let item: GraphicsCaptureItem = match target {
            Target::Monitor(monitor) => unsafe { interop.CreateForMonitor(HMONITOR(monitor as *mut _)) },
            Target::Window(window) => unsafe { interop.CreateForWindow(HWND(window as *mut _)) },
        }
        .step("capturar")?;
        let size = item.Size().step("tamano de la imagen")?;
        if size.Width <= 0 || size.Height <= 0 {
            return Err("la ventana no tiene imagen".into());
        }
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&winrt, FORMAT, 3, size).step("bufer de captura")?;
        let session = pool.CreateCaptureSession(&item).step("sesion de captura")?;
        // sin borde amarillo si Windows lo permite
        if GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless).and_then(|asked| asked.join()).is_ok() {
            let _ = session.SetIsBorderRequired(false);
        }
        // un poco menos que un fotograma para no perder ninguno
        let _ = session.SetMinUpdateInterval(TimeSpan { Duration: clips_core::SECOND / i64::from(fps.max(1)) * 8 / 10 });
        let closed = Arc::new(AtomicBool::new(false));
        let flag = closed.clone();
        let _ = item.Closed(&TypedEventHandler::new(move |_, _| {
            flag.store(true, Ordering::Relaxed);
            Ok(())
        }));
        session.StartCapture().step("empezar a capturar")?;
        Ok(Capture { winrt, item, pool, session, size, closed })
    }

    pub fn size(&self) -> (u32, u32) {
        (self.size.Width.max(1) as u32, self.size.Height.max(1) as u32)
    }

    /// la ventana se cerro o la pantalla se desconecto
    pub fn ended(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }

    /// la imagen mas nueva (`None` si nada cambio)
    pub fn newest(&mut self) -> Result<Option<Frame>> {
        let mut newest: Option<Direct3D11CaptureFrame> = None;
        while let Ok(frame) = self.pool.TryGetNextFrame() {
            if let Some(old) = newest.replace(frame) {
                let _ = old.Close();
            }
        }
        let Some(frame) = newest else { return Ok(None) };
        let content = frame.ContentSize().step("tamano de la imagen")?;
        let texture = frame.Surface().and_then(|surface| surface.cast::<IDirect3DDxgiInterfaceAccess>()).and_then(|access| unsafe { access.GetInterface::<ID3D11Texture2D>() }).step("imagen capturada")?;
        let shown = Frame { frame, texture, width: content.Width.clamp(1, self.size.Width) as u32, height: content.Height.clamp(1, self.size.Height) as u32 };
        if content != self.size && content.Width > 0 && content.Height > 0 {
            // cambio de tamano (la siguiente imagen ya llega completa)
            self.size = content;
            self.pool.Recreate(&self.winrt, FORMAT, 3, content).step("cambiar el tamano de la captura")?;
        }
        Ok(Some(shown))
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
        let _ = &self.item;
    }
}

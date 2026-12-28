//! la grafica que muestra una pantalla (capturar y codificar ahi evita copiar entre graficas)

use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_SOURCE_DEVICE_NAME, DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS,
    QueryDisplayConfig,
};
use windows::Win32::Foundation::{ERROR_SUCCESS, HMODULE, LUID};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread,
};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter1, IDXGIDevice, IDXGIFactory1};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITORINFO, MONITORINFOEXW};
use windows::core::Interface;

use crate::{Result, Step};

#[derive(Clone)]
pub struct Gpu {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    pub name: String,
    pub vendor: u32,
    pub luid: LUID,
}

pub fn adapters() -> Vec<IDXGIAdapter1> {
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else { return Vec::new() };
    (0..).map_while(|index| unsafe { factory.EnumAdapters1(index) }.ok()).collect()
}

/// la grafica que mueve una pantalla segun la configuracion de Windows
///
/// en un portatil con dos graficas DXGI dice que la pantalla es de la que use el programa y eso no sirve
fn owner_of(monitor: isize) -> Option<LUID> {
    let mut info = MONITORINFOEXW { monitorInfo: MONITORINFO { cbSize: size_of::<MONITORINFOEXW>() as u32, ..Default::default() }, ..Default::default() };
    unsafe { GetMonitorInfoW(HMONITOR(monitor as *mut _), (&raw mut info).cast()) }.as_bool().then_some(())?;
    let (mut paths, mut modes) = (0, 0);
    if unsafe { GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes) } != ERROR_SUCCESS {
        return None;
    }
    let (mut path_list, mut mode_list) = (vec![Default::default(); paths as usize], vec![Default::default(); modes as usize]);
    if unsafe { QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut paths, path_list.as_mut_ptr(), &mut modes, mode_list.as_mut_ptr(), None) } != ERROR_SUCCESS {
        return None;
    }
    path_list.truncate(paths as usize);
    path_list.iter().find_map(|path| {
        let mut name = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                adapterId: path.sourceInfo.adapterId,
                id: path.sourceInfo.id,
            },
            ..Default::default()
        };
        (unsafe { DisplayConfigGetDeviceInfo(&mut name.header) } == 0 && name.viewGdiDeviceName == info.szDevice).then_some(path.sourceInfo.adapterId)
    })
}

fn luid_of(adapter: &IDXGIAdapter1) -> Option<LUID> {
    unsafe { adapter.GetDesc1() }.ok().map(|desc| desc.AdapterLuid)
}

fn shows(adapter: &IDXGIAdapter1, monitor: isize) -> bool {
    (0..).map_while(|index| unsafe { adapter.EnumOutputs(index) }.ok()).any(|output| unsafe { output.GetDesc() }.is_ok_and(|desc| desc.Monitor.0 as isize == monitor))
}

impl Gpu {
    pub fn open(adapter: &IDXGIAdapter1) -> Result<Gpu> {
        let desc = unsafe { adapter.GetDesc1() }.step("datos de la grafica")?;
        let (mut device, mut context) = (None, None);
        let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT;
        unsafe { D3D11CreateDevice(adapter, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context)) }.step("abrir la grafica")?;
        let (device, context) = device.zip(context).ok_or("la grafica no respondio")?;
        // el codificador usa el mismo aparato desde otros hilos
        if let Ok(many) = context.cast::<ID3D11Multithread>() {
            let _ = unsafe { many.SetMultithreadProtected(true) };
        }
        // si un juego ocupa la grafica la grabacion pasa antes (no todos los equipos lo permiten)
        if let Ok(dxgi) = device.cast::<IDXGIDevice>() {
            let _ = unsafe { dxgi.SetGPUThreadPriority(5) };
        }
        let end = desc.Description.iter().position(|letter| *letter == 0).unwrap_or(desc.Description.len());
        Ok(Gpu { device, context, name: String::from_utf16_lossy(&desc.Description[..end]), vendor: desc.VendorId, luid: desc.AdapterLuid })
    }

    /// la grafica conectada a una pantalla (o la primera si Windows no lo dice)
    pub fn of_monitor(monitor: isize) -> Result<Gpu> {
        let all = adapters();
        let owner = owner_of(monitor);
        let real = all.iter().find(|adapter| owner.is_some() && luid_of(adapter) == owner);
        let adapter = real.or_else(|| all.iter().find(|adapter| shows(adapter, monitor))).or(all.first()).ok_or("no hay grafica")?;
        Gpu::open(adapter)
    }

    pub fn lost(&self) -> bool {
        unsafe { self.device.GetDeviceRemovedReason() }.is_err()
    }
}

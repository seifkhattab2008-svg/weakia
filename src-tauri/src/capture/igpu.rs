use windows::core::Interface;
use windows::Win32::Foundation::{E_FAIL, HMODULE};
use windows::Win32::Graphics::{Direct3D::*, Direct3D11::*, Dxgi::*};

#[derive(Debug, serde::Serialize)]
pub struct IgpuError { pub reason: String, pub fix: Vec<&'static str> }

impl std::fmt::Display for IgpuError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} Fix: {}", self.reason, self.fix.join(" → "))
    }
}

fn fail(reason: impl Into<String>) -> IgpuError {
    IgpuError {
        reason: reason.into(),
        fix: vec![
            "Enable the integrated GPU (multi-monitor) in BIOS/UEFI",
            "Install its current driver",
            "Connect the captured monitor to the motherboard output, or use hybrid mode on a laptop",
            "Press Re-check",
        ],
    }
}

fn create(adapter: Option<&IDXGIAdapter1>) -> windows::core::Result<ID3D11Device> {
    let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT;
    let mut device = None;
    unsafe {
        match adapter {
            Some(a) => D3D11CreateDevice(a, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), flags,
                None, D3D11_SDK_VERSION, Some(&mut device), None, None)?,
            None => D3D11CreateDevice(None::<&IDXGIAdapter>, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), flags,
                None, D3D11_SDK_VERSION, Some(&mut device), None, None)?,
        }
    }
    device.ok_or_else(|| windows::core::Error::from(E_FAIL))
}

/// The hardware adapter with the least dedicated memory, checked with DXGI duplication.
fn integrated() -> Result<(ID3D11Device, String), IgpuError> {
    let err = |e: windows::core::Error| fail(format!("DXGI error: {e}."));
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().map_err(err)?;
        let mut found = Vec::new();
        let mut i = 0;
        while let Ok(a) = factory.EnumAdapters1(i) {
            let d = a.GetDesc1().map_err(err)?;
            if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0 {
                found.push((d.DedicatedVideoMemory, d, a));
            }
            i += 1;
        }
        if found.len() < 2 { return Err(fail("Only one hardware GPU is visible.")); }
        found.sort_by_key(|f| f.0);
        let (_, desc, adapter) = found.remove(0);
        let name = String::from_utf16_lossy(&desc.Description).trim_end_matches('\0').to_string();
        let device = create(Some(&adapter)).map_err(err)?;
        let output = adapter.EnumOutputs(0)
            .map_err(|_| fail(format!("No display is attached to {name}.")))?;
        output.cast::<IDXGIOutput1>().and_then(|o| o.DuplicateOutput(&device))
            .map_err(|e| fail(format!("Desktop duplication failed on {name}: {e}.")))?;
        Ok((device, name))
    }
}

pub fn device(use_igpu: bool) -> Result<(ID3D11Device, String), String> {
    if use_igpu {
        integrated().map_err(|e| e.to_string())
    } else {
        create(None).map(|d| (d, "default GPU".into())).map_err(|e| e.to_string())
    }
}

/// The hardware adapters, in DXGI order.
fn adapters() -> Vec<(String, IDXGIAdapter1)> {
    let mut found = Vec::new();
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else { return found };
        let mut i = 0;
        while let Ok(a) = factory.EnumAdapters1(i) {
            if let Ok(d) = a.GetDesc1() {
                if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0 {
                    found.push((String::from_utf16_lossy(&d.Description).trim_end_matches('\0').to_string(), a));
                }
            }
            i += 1;
        }
    }
    found
}

pub fn adapter_names() -> Vec<String> { adapters().into_iter().map(|a| a.0).collect() }

pub fn adapter_device(index: u32) -> Result<(ID3D11Device, String), String> {
    let (name, adapter) = adapters().into_iter().nth(index as usize)
        .ok_or_else(|| "The chosen graphics card is not available.".to_string())?;
    create(Some(&adapter)).map(|d| (d, name)).map_err(|e| e.to_string())
}

pub fn recheck() -> Result<String, IgpuError> { integrated().map(|(_, name)| name) }
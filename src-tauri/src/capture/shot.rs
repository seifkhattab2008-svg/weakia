use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::{factory, Error, Interface};
use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat};
use windows::Win32::Foundation::{E_FAIL, HWND, POINT};
use windows::Win32::Graphics::{Direct3D11::*, Dxgi::IDXGIDevice, Gdi::*};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
use crate::settings::ShotSettings;

type Image = (i32, i32, Vec<u8>);

pub fn take(cfg: &ShotSettings) -> Result<String, String> {
    if cfg.format != "png" { return Err("Only PNG is supported so far.".into()); }
    std::thread::sleep(Duration::from_secs(cfg.delay_s.min(30)));
    let image = grab()?;

    let dir = if cfg.folder.is_empty() {
        format!("{}\\Pictures\\weakia", std::env::var("USERPROFILE").map_err(|e| e.to_string())?)
    } else { cfg.folder.clone() };
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let ts = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    let path = format!("{dir}\\{}.png", cfg.filename.replace("{ts}", &ts.to_string()));

    let file = std::fs::OpenOptions::new().write(true).create_new(true).open(&path).map_err(|e| e.to_string())?;
    write_png(file, image)?;
    Ok(path)
}

pub fn capture_png(path: &Path) -> Result<(), String> {
    let image = grab()?;
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    write_png(file, image)
}

fn write_png(file: std::fs::File, (w, h, px): Image) -> Result<(), String> {
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().and_then(|mut wr| wr.write_image_data(&px)).map_err(|e| e.to_string())
}

/// Windows.Graphics.Capture first, BitBlt if that fails. Returns RGBA.
fn grab() -> Result<Image, String> {
    let (w, h, mut px) = match unsafe { wgc() } {
        Ok(image) => image,
        Err(_) => unsafe { bitblt()? },
    };
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
        p[3] = 255;
    }
    Ok((w, h, px))
}

unsafe fn wgc() -> windows::core::Result<Image> {
    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    if !GraphicsCaptureSession::IsSupported()? {
        return Err(Error::new(E_FAIL, "Capture is not supported."));
    }
    let (device, _) = super::igpu::device(false).map_err(|e| Error::new(E_FAIL, e))?;
    let context = device.GetImmediateContext()?;
    let monitor = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
    let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    let item: GraphicsCaptureItem = interop.CreateForMonitor(monitor)?;
    let size = item.Size()?;
    let d3d: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?)?.cast()?;
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&d3d, DirectXPixelFormat::B8G8R8A8UIntNormalized, 1, size)?;
    let session = pool.CreateCaptureSession(&item)?;
    session.StartCapture()?;

    let deadline = Instant::now() + Duration::from_secs(1);
    let frame = loop {
        if let Ok(frame) = pool.TryGetNextFrame() { break frame; }
        if Instant::now() > deadline { return Err(Error::new(E_FAIL, "No frame.")); }
        std::thread::sleep(Duration::from_millis(10));
    };
    let tex: ID3D11Texture2D = frame.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()?;
    let mut d = D3D11_TEXTURE2D_DESC::default();
    tex.GetDesc(&mut d);
    d.Usage = D3D11_USAGE_STAGING;
    d.BindFlags = 0;
    d.MiscFlags = 0;
    d.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
    let mut staging = None;
    device.CreateTexture2D(&d, None, Some(&mut staging))?;
    let staging = staging.ok_or_else(|| Error::new(E_FAIL, "No staging texture."))?;
    context.CopyResource(&staging, &tex);

    let mut map = D3D11_MAPPED_SUBRESOURCE::default();
    context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
    let row = d.Width as usize * 4;
    let mut px = vec![0u8; row * d.Height as usize];
    for (y, out) in px.chunks_exact_mut(row).enumerate() {
        let src = (map.pData as *const u8).add(y * map.RowPitch as usize);
        std::ptr::copy_nonoverlapping(src, out.as_mut_ptr(), row);
    }
    context.Unmap(&staging, 0);
    let _ = session.Close();
    let _ = pool.Close();
    Ok((d.Width as i32, d.Height as i32, px))
}

unsafe fn bitblt() -> Result<Image, String> {
    let (w, h) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
    let screen = GetDC(HWND::default());
    let mem = CreateCompatibleDC(screen);
    let bmp = CreateCompatibleBitmap(screen, w, h);
    let old = SelectObject(mem, bmp);
    let copied = BitBlt(mem, 0, 0, w, h, screen, 0, 0, SRCCOPY | CAPTUREBLT);
    SelectObject(mem, old);
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut px = vec![0u8; (w * h * 4) as usize];
    let lines = GetDIBits(mem, bmp, 0, h as u32, Some(px.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
    let _ = DeleteObject(bmp);
    let _ = DeleteDC(mem);
    ReleaseDC(HWND::default(), screen);
    copied.map_err(|e| e.to_string())?;
    if lines != h { return Err("Could not read the screen pixels.".into()); }
    Ok((w, h, px))
}
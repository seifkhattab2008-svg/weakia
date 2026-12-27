use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::{factory, Error, Interface, GUID, HSTRING};
use windows::Win32::Graphics::GdiPlus::{EncoderParameter, EncoderParameters, GdipCreateBitmapFromScan0, GdipDisposeImage,
    GdipSaveImageToFile, GdiplusShutdown, GdiplusStartup, GdiplusStartupInput, Ok as Ok_};
use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat};
use windows::Win32::Foundation::{E_FAIL, HWND, RECT};
use windows::Win32::Graphics::{Direct3D11::*, Dxgi::IDXGIDevice, Gdi::*};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use crate::settings::ShotSettings;

type Image = (i32, i32, Vec<u8>);

/// `lines` are drawn in the top-left corner when the metrics option is on.
pub fn take(cfg: &ShotSettings, lines: &[String]) -> Result<String, String> {
    if !["png", "jpg"].contains(&cfg.format.as_str()) { return Err("Only PNG and JPEG are supported.".into()); }
    let window = match cfg.target.as_str() {
        "window" => Some(super::sources::window(&cfg.window_exe, &cfg.window_title)?),
        _ => None,
    };
    let mut image = grab(cfg.monitor, window, cfg.cursor)?;
    if cfg.target == "region" {
        image = crop(image, cfg.region_x, cfg.region_y, cfg.region_width, cfg.region_height)?;
    }

    burn(&mut image, lines);

    let dir = if cfg.folder.is_empty() {
        format!("{}\\Pictures\\weakia", std::env::var("USERPROFILE").map_err(|e| e.to_string())?)
    } else { cfg.folder.clone() };
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let ts = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    // The smart name is the game, else the title of the window in front.
    let pattern = if cfg.smart_name { "{title}_{date}_{time}" } else { cfg.filename.as_str() };
    let pattern = if cfg.smart_name && super::naming::has_game() { "{game}_{date}_{time}" } else { pattern };
    let path = super::naming::unused_path(&dir, pattern, &cfg.format, ts);

    let file = std::fs::OpenOptions::new().write(true).create_new(true).open(&path).map_err(|e| e.to_string())?;
    let written = if cfg.format == "jpg" {
        // GDI+ opens the path itself.
        drop(file);
        unsafe { write_jpeg(&path, image, cfg.jpeg_quality.clamp(10, 100)) }
    } else {
        write_png(file, image)
    };
    if let Err(e) = written {
        let _ = std::fs::remove_file(&path);
        return Err(e);
    }
    Ok(path.to_string_lossy().into_owned())
}

fn burn((w, h, px): &mut Image, lines: &[String]) {
    let (w, h) = (*w as usize, *h as usize);
    let mut top = h / 50;
    for line in lines {
        let Some(mark) = super::watermark::Watermark::new(line, h as u32) else { continue };
        mark.apply_at(px, w, h, h / 50, top);
        top += mark.line_height() + 2;
    }
}

pub fn capture_png(path: &Path) -> Result<(), String> {
    let image = grab(0, None, true)?;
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
fn grab(monitor: u32, window: Option<HWND>, cursor: bool) -> Result<Image, String> {
    let (w, h, mut px) = match window {
        // No BitBlt fallback here: it would pick up whatever covers the window.
        Some(window) => unsafe { wgc(Target::Window(window), cursor) }
            .map_err(|_| "Could not capture the window. Make sure it is not minimised.".to_string())?,
        None => {
            let monitor = super::sources::monitor(monitor)?;
            match unsafe { wgc(Target::Monitor(monitor.handle), cursor) } {
                Ok(image) => image,
                Err(_) => unsafe { bitblt(monitor.rect)? },
            }
        }
    };
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
        p[3] = 255;
    }
    Ok((w, h, px))
}

enum Target { Monitor(HMONITOR), Window(HWND) }

fn crop((w, h, px): Image, x: u32, y: u32, cw: u32, ch: u32) -> Result<Image, String> {
    if cw == 0 || ch == 0 { return Err("Set the region width and height first.".into()); }
    if x.saturating_add(cw) > w as u32 || y.saturating_add(ch) > h as u32 {
        return Err("The region does not fit on the chosen monitor.".into());
    }
    let out = px.chunks_exact(w as usize * 4).skip(y as usize).take(ch as usize)
        .flat_map(|row| &row[x as usize * 4..(x + cw) as usize * 4]).copied().collect();
    Ok((cw as i32, ch as i32, out))
}

/// Takes RGBA, as `grab` returns it.
unsafe fn write_jpeg(path: &Path, (w, h, mut px): Image, quality: u32) -> Result<(), String> {
    for p in px.chunks_exact_mut(4) { p.swap(0, 2); }
    let input = GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() };
    let mut token = 0usize;
    if GdiplusStartup(&mut token, &input, std::ptr::null_mut()) != Ok_ {
        return Err("Could not save the JPEG.".into());
    }
    let mut bitmap = std::ptr::null_mut();
    // 0x22009 is PixelFormat32bppRGB.
    let mut status = GdipCreateBitmapFromScan0(w, h, w * 4, 0x22009, Some(px.as_ptr()), &mut bitmap);
    if status == Ok_ {
        let jpeg = GUID::from_u128(0x557cf401_1a04_11d3_9a73_0000f81ef32e);
        let mut value = quality;
        let params = EncoderParameters {
            Count: 1,
            Parameter: [EncoderParameter {
                Guid: GUID::from_u128(0x1d5be4b5_fa4a_452d_9cdd_5db35105e7eb),
                NumberOfValues: 1,
                Type: 4, // a 32-bit integer
                Value: (&mut value as *mut u32).cast(),
            }],
        };
        status = GdipSaveImageToFile(bitmap.cast(), &HSTRING::from(path.as_os_str()), &jpeg, &params);
        GdipDisposeImage(bitmap.cast());
    }
    GdiplusShutdown(token);
    if status == Ok_ { Ok(()) } else { Err("Could not save the JPEG.".into()) }
}

unsafe fn wgc(target: Target, cursor: bool) -> windows::core::Result<Image> {
    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    if !GraphicsCaptureSession::IsSupported()? {
        return Err(Error::new(E_FAIL, "Capture is not supported."));
    }
    let (device, _) = super::igpu::device(false).map_err(|e| Error::new(E_FAIL, e))?;
    let context = device.GetImmediateContext()?;
    let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    let item: GraphicsCaptureItem = match target {
        Target::Monitor(monitor) => interop.CreateForMonitor(monitor)?,
        Target::Window(window) => interop.CreateForWindow(window)?,
    };
    let size = item.Size()?;
    let d3d: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?)?.cast()?;
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&d3d, DirectXPixelFormat::B8G8R8A8UIntNormalized, 1, size)?;
    let session = pool.CreateCaptureSession(&item)?;
    // Older Windows cannot turn the cursor off; fail rather than include it.
    if !cursor { session.SetIsCursorCaptureEnabled(false)?; }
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

unsafe fn bitblt(area: RECT) -> Result<Image, String> {
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    let screen = GetDC(HWND::default());
    let mem = CreateCompatibleDC(screen);
    let bmp = CreateCompatibleBitmap(screen, w, h);
    let old = SelectObject(mem, bmp);
    let copied = BitBlt(mem, 0, 0, w, h, screen, area.left, area.top, SRCCOPY | CAPTUREBLT);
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
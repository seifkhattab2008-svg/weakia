# weakia

A Windows hardware overlay and control panel built with Rust and Tauri v2.

## Features

**Overlay:** position presets and custom position, monitor choice, lock, font, scale, update interval, hotkeys.

**Styles:** line, afterburner, chips, bars, compact, card, minimal, stack, neon, classic.

**Device:** CPU, GPU, RAM, storage, network and battery readings.

**Recording:** monitor capture to MP4 (H.264 or HEVC), resolution, frame rate and bitrate, optional iGPU path.
Not yet available: audio, window capture, MKV. Quality presets have no effect.

**Screenshots:** PNG of the primary monitor, delay, folder and filename pattern.
Not yet available: JPEG, BMP, monitor choice, cursor, clipboard copy.

**Filters:** brightness, contrast, saturation, hue, warmth and presets. Gamma is not applied.

**Languages:** English and Arabic with right-to-left layout. Some labels and error messages remain in English.

**Performance:** resource use has not been measured yet.

## Install

1. Run the installer.
2. If SmartScreen appears: **More info → Run anyway**.
3. If UAC asks: **Yes**.

## Usage

Open the panel from the tray icon. Default hotkeys (change them on the Overlay page):

| Action | Hotkey |
|---|---|
| Show or hide overlay | Ctrl+Shift+O |
| Open panel | Ctrl+Shift+W |
| Record | Ctrl+Shift+R |
| Screenshot | Ctrl+Shift+S |

Recordings are saved to `Videos\weakia` and screenshots to `Pictures\weakia` unless you choose another folder.
Settings are stored in `%APPDATA%\weakia\settings.json`.

## Recording on the integrated GPU

This option captures on the integrated GPU while a game runs on the dedicated one. It has not been verified
on real hardware, and the encoder actually used is not confirmed by the app. If it reports a problem:

1. Enable the integrated GPU (multi-monitor) in BIOS/UEFI.
2. Install its current driver.
3. Connect the captured monitor to the motherboard output, or use hybrid mode on a laptop.
4. Press **Re-check**.

## Requirements

Windows 10 version 1903 or later, 64-bit, with the WebView2 runtime.

## Troubleshooting

- **FPS shows N/A:** try running as administrator, and make sure a game or other 3D app is active.
- **No CPU temperature:** some systems do not expose it. Try running as administrator.
- **Filters do not affect a game:** exclusive fullscreen can bypass them. Use borderless windowed mode.
- **Overlay hidden behind a game:** use borderless windowed mode instead of exclusive fullscreen.

## Credits

Designed, specified, assembled and built by Noor (Instinct). All source code written by Claude.

## License

MIT
# weakia

A purple standalone hardware overlay and control panel for Windows: what your machine is doing while you play, on top of the game, plus the tools around it (recording, screenshots, filters, reports).

Built with Rust and Tauri v2. One installer, no service, no account, nothing sent anywhere.

![The overlay over a game window](docs/shots/overlay.png)

## What it does

- **Overlay** — FPS, frame times, 1% and 0.1% lows, frame budget, jitter, CPU/GPU load, temperatures, power, RAM, disks, network, and more. Ten built-in styles including an NVIDIA-style bar, value colouring against your own limits, per-game layouts, and a session timer.
- **Performance page** — session summary when you stop playing, session comparison, reports (PDF, HTML, monthly heatmap, share card), alerts for heat, low FPS and high ping, throttling and crash logs.
- **Recording** — monitor, window or region capture, instant replay, trim, separate microphone track, MKV, camera bubble, auto bitrate, macro buttons, controller start/stop, and a Library page for everything you recorded.
- **Screenshots** — window, region or full screen, cursor on or off, quick editor, OCR, before/after compare, metrics burned in, countdown, and a share link.
- **Filters** — brightness, contrast, saturation, gamma, hue, warmth, presets, colour-blind modes, per-game profiles, A/B switching, and per-monitor application.
- **System** — startup manager, process list, game priority, DNS flush, full diagnostic, device health report, HWiNFO sensors when it is running, and an update check.
- **Arabic and English**, with right-to-left layout.

![The Performance page](docs/shots/performance.png)

## Install

1. Download the latest installer from [Releases](https://github.com/seifkhattab2008-svg/weakia/releases).
2. Run it. If SmartScreen appears: **More info → Run anyway**.
3. If UAC asks: **Yes**.

The stable release is **v0.1.0**. The **v0.2.0-dev** pre-release carries the full feature set described above and is the one to try if you want the new pages; it is a pre-release because it has been built and smoke-tested in CI but not yet exercised on real gaming hardware.

## Requirements

- Windows 10 version 1903 or later, 64-bit, with the WebView2 runtime.
- **Administrator rights for some readings.** FPS comes from ETW and CPU temperature from MSR/PawnIO; without elevation those show a dash. The app says so in the panel instead of showing a wrong number.

## Usage

Open the panel from the tray icon. Default hotkeys (change them on the Overlay page):

| Action | Hotkey |
|---|---|
| Show or hide overlay | Ctrl+Shift+O |
| Open panel | Ctrl+Shift+W |
| Record | Ctrl+Shift+R |
| Screenshot | Ctrl+Shift+S |

Recordings go to `Videos\weakia`, screenshots to `Pictures\weakia`, settings to `%APPDATA%\weakia\settings.json`. Anything unreadable on your hardware shows a dash, never a made-up value.

## Known limits

- Exclusive fullscreen can hide the overlay and bypass the filters; borderless windowed mode avoids both.
- GPU latency needs PresentMon and shows a dash until it is integrated.
- Charger wattage is not reported by every laptop.
- Network use per program is not available from the Windows counters.
- The "blurred plate" option dims the plate rather than blurring: a layered window cannot blur what is behind it.
- A per-monitor filter applies brightness, contrast, gamma and warmth; saturation, hue and colour-blind modes apply to all monitors.
- HWiNFO sensors appear only while HWiNFO is running and sharing its memory.

## Credits

Designed, specified, assembled and built by Noor (Instinct). All source code written by Claude.

## License

MIT

# weakia changes

Copy the folders over your project. Paths are the real ones.

## Latest session
- Screenshots: Browse button for the save folder.
- Gamma: slider wired to the display gamma ramp. The original is saved first and restored on off, reset, exit, or the next start after a crash.
- CPU temperature: one button installs the bundled PawnIO 2.2.0; the module for the CPU is loaded from inside the app. Readers added for AMD 0Fh, 10h-16h and 17h-1Ah.
- `setup/` must be committed (it is compiled into the exe): `git add -f setup`.
- Not compiled or run on Windows yet.

## What changed and why
| # | Change |
|---|---|
| 1 | GPUs with the same vendor, device and subsystem ID are merged; NVML's count protects real twin cards. |
| 2 | CPU temperature from MSR 0x1B1 (TjMax from 0x1A2) and voltage from 0x198, through PawnIO. The row shows why when unavailable; voltage is hidden if unreadable. |
| 3 | FPS shows "requires admin" / "no game detected". Added Direct3D 9 and graphics-kernel (OpenGL, Vulkan) events. |
| 4 | Drive temperature, NVMe wear, PCIe or SATA link speed. PCIe speed comes from the Windows device tree: NVMe Identify does not contain it. |
| 5 | Browse button for the recording folder. |
| 6 | The panel hotkey opens an in-game panel (Esc or the hotkey closes it). The full window opens from the tray or from the panel. |
| 7 | New "Statistics bar" layout, plus GPU voltage and memory clock metrics. |
| 8 | Overlay page rebuilt as "Heads up display" with sliders, preview, REC and MIC indicators. |
| 9 | Hidden windows get no snapshots, idle overlay wakes half as often and repaints only on change, drives are polled less, PDH buffers are reused, unscaled recording copies whole rows. |
| C | Quality, system audio and microphone work. Import and reset now apply "Start with Windows". Arabic typo fixed. |
| Also | "Reset min/max" called a command that was never registered. |

## Setup on the laptop
1. Open Device and press the CPU temperature button. No manual PawnIO or module copying.
2. To keep the temperature after a restart, enable "Always run as administrator" in General.
3. Your saved settings keep the old look: choose Layout > Statistics bar, then tick the metrics you want under Items.

## Differences from the screenshots
- No LAT section: system latency needs game-side support that weakia does not read.
- The second FPS value is frame time.
- GPU voltage uses an undocumented NVIDIA call and may show N/A.
- No Instant Replay, Highlights or logging indicators, since weakia has no such features.
- The in-game panel cannot draw over exclusive full screen; use borderless. It beeps instead of minimising the game.

## What was checked
- Type-checked for x86_64-pc-windows-msvc, with stand-ins for the modules not in your package. Not linked, not run.
- New UI scripts load in a simulated browser in Arabic without errors.
- Not checked: how anything looks, and every hardware path. GitHub Actions is the first real build.

## Test first
Single GPU entry; CPU temperature against another monitor tool; FPS in one DirectX and one Vulkan game;
open and close the panel in a borderless game; a 30 s recording with both audio sources.

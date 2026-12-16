# Wireless Battery Monitor

<p align="center">
  <strong>English</strong> | <a href="README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <a href="https://github.com/moeyui1/wireless-battery-monitor/actions/workflows/ci.yml"><img src="https://github.com/moeyui1/wireless-battery-monitor/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="License: MIT"></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%20%2F%2011-0078D6.svg" alt="Windows 10/11">
  <img src="https://img.shields.io/badge/built%20with-Rust-orange.svg" alt="Rust">
</p>

A lightweight, zero-runtime-dependency Windows 10/11 battery monitor for **2.4G wireless HID peripherals** and **Windows Bluetooth devices**. Features a sleek **Taskbar Capsule** (default) showing stacked multi-device battery progress bars right on your taskbar — or switchable to a **single multi-bar tray icon** — paired with a **native Windows 11 Acrylic flyout** that adapts to your system theme and accent color.

<p align="center">
  <img src="docs/assets/flyout-preview-en.png" alt="Wireless Battery Monitor Win11 Acrylic Flyout Preview" width="440">
</p>

## Features

- **Two Display Modes + Native Win11 Acrylic Flyout**:
  - **Taskbar Capsule (Default)**: A clean translucent pill displaying up to 6 stacked horizontal battery bars (1–3 devices in a compact single column, 4–6 devices in a crisp two-column grid; additional devices remain visible in the flyout), configurable between **Left of Tray** and **Taskbar Left** presets, with adaptive DPI/taskbar-height sizing, auto-hide tracking, fullscreen hiding, and automatic tray fallback on vertical taskbars.
  - **System Tray Icon**: Switch anytime via right-click → **Display Mode** to a single compact multi-bar tray icon with hover summary.
  - Left-clicking either opens a frosted Win11 Acrylic (`DWMSBT_TRANSIENTWINDOW`) flyout synced live with your Windows shell theme and accent palette.
- **Bilingual UI (English / 简体中文)**: Automatically follows your Windows UI language and can be switched live anytime from the tray menu (`Auto / English / 简体中文`).
- **2.4G HID + Windows Bluetooth Unified**: Reads vendor-specific 2.4G wireless dongles via direct Win32 HID alongside connected Bluetooth mice, keyboards, headsets, and gamepads via native Windows PnP properties — automatically filtering out disconnected/stale Bluetooth devices.
- **Ultra-Lightweight, Zero Runtime Dependencies**: Pure Rust + Win32 / DWM / GDI+ / WinHTTP (standalone `.exe` under 1 MB, zero `.NET` / `WebView2` / `Electron` / `Python` dependencies). Idle background memory sits at `~0.1–0.2 MB` Task Manager Private Working Set (`~2–3 MB` committed) with `0.00%` idle CPU and EcoQoS E-core scheduling for background polls.
- **Game-Friendly Low Interference**: Defaults to a 5-minute poll interval, caches matched HID paths between polls, pauses scheduled polling automatically in fullscreen games/videos (`SHQueryUserNotificationState`) and when locked, and refreshes immediately when you open the flyout afterward.
- **Safe On-Demand Updates**: Checks GitHub Releases via native WinHTTP only when you open the flyout panel (can be toggled off in tray menu). Never auto-installs — prompts for manual confirmation, verifies `SHA256SUMS.txt`, and atomically swaps & restarts with rollback protection.
- **Effortless Device Contributions**: Built-in `devices/*.toml` catalogs are auto-discovered at build time (`build.rs`), and users can test new devices live without recompiling using `devices.local.toml` + `--validate` + right-click reload.
- **Privacy-First**: Zero telemetry, no log files by default, no background network polling while idle (optional GitHub Releases check runs only on panel open and can be disabled), and strictly read-only battery queries.

## Supported Devices

See the full catalog and verification status in **[docs/SUPPORTED_DEVICES.md](docs/SUPPORTED_DEVICES.md)** ([中文清单](docs/SUPPORTED_DEVICES.zh-CN.md)).

- **Bluetooth**: Any Bluetooth mouse, keyboard, headset (HFP), or gamepad whose battery is reported by Windows Settings (toggleable in tray menu).
- **2.4G Wireless HID**: Built-in support for **Razer** (`razer90`, Synapse-safe), **MCHOSE** (`mchose_qhw` & `generic_frame`), **Logitech LIGHTSPEED / Unifying / Bolt / Nano** (`logitech_hidpp`, multi-slot), **ROYUAN / ROYALAXE** (`rongyuan_f7`), and **Redragon / Compx** (`compx_08`), plus a zero-code `generic_frame` TOML driver (with optional `sum8` / `xor8` checksums) for adding other 2.4G devices.

Want to add your mouse, keyboard, or headset? Read **[docs/ADDING_DEVICES.md](docs/ADDING_DEVICES.md)** ([中文适配指南](docs/ADDING_DEVICES.zh-CN.md)) — most devices require **only ~10 lines of TOML and zero Rust code** — or let your AI coding agent adapt it & open a PR with **[docs/AGENT_DEVICE_GUIDE.md](docs/AGENT_DEVICE_GUIDE.md)** ([AI Agent 适配指南](docs/AGENT_DEVICE_GUIDE.zh-CN.md)).

## Quick Start

1. Download `wireless-battery-monitor.exe` from [Releases](https://github.com/moeyui1/wireless-battery-monitor/releases) (or build from source below).
2. Double-click `wireless-battery-monitor.exe` — it runs directly in the system tray with no console window.
3. **Left-click** the taskbar capsule (or tray icon) to open/close the flyout; **right-click** to switch **Display Mode (Taskbar Capsule: Left of Tray / Taskbar Left, or System Tray Icon)**, **Sort Devices (By Type: Mouse / Keyboard / Headset / Gamepad, or Lowest Battery First)**, Refresh, Reload Device Config, Check for Updates, Poll Interval (`1 / 2 / 5 / 10 min`), Language (`Auto / English / 简体中文`), Bluetooth Monitoring, Pause in Fullscreen, Check Updates on Open, Low-Battery Alerts (`15%` / `10%`), and Launch at Startup.

### CLI & Diagnostic Mode

```powershell
# Read all matched 2.4G & connected Bluetooth devices once
.\wireless-battery-monitor.exe --once | Out-Host

# Export readings as JSON (useful for widgets/scripts)
.\wireless-battery-monitor.exe --once --json | Out-Host

# Read-only scan of all local HID interfaces (for adding new devices or filing an issue)
.\wireless-battery-monitor.exe --scan | Out-Host

# Validate built-in and local devices.local.toml catalogs
.\wireless-battery-monitor.exe --validate | Out-Host

# Check GitHub Releases for a newer version
.\wireless-battery-monitor.exe --check-update | Out-Host

# Trace raw TX/RX frames to stderr
.\wireless-battery-monitor.exe --once --debug | Out-Host
```

## Building from Source

Works with both `x86_64-pc-windows-msvc` and `x86_64-pc-windows-gnu`:

```powershell
cargo test
cargo run -- --validate
cargo build --release
# Output: target\release\wireless-battery-monitor.exe
```

## Architecture

```text
build.rs                Auto-discovers and embeds devices/*.toml at compile time
devices/                Declarative per-vendor TOML device definitions
src/
  model.rs              Core types (DeviceSnapshot, BatteryReading, ChargeState)
  registry.rs           TOML loader, local override merging, schema validation, HID matching
  bluetooth.rs          Native Windows SetupAPI Bluetooth PnP battery reader
  hid/                  Mockable HidTransport trait + Win32 OVERLAPPED async HID & device mutex
  protocols/            Protocol families (razer90, mchose_qhw, logitech_hidpp, generic_frame)
  monitor.rs            Cached polling engine, sleep memory, low-battery alert deduplication
  ui/                   Win32 tray icon, DWM Acrylic + 32-bit PARGB GDI+ flyout, theme sync
```

## Contributing

Contributions — especially new device definitions and hardware verifications — are very welcome!
- Adding a new device: **[docs/ADDING_DEVICES.md](docs/ADDING_DEVICES.md)**
- Using an AI coding agent (Codex / Claude Code / Cursor / Copilot) to adapt your own hardware & open a PR: **[docs/AGENT_DEVICE_GUIDE.md](docs/AGENT_DEVICE_GUIDE.md)**
- Development & PR guidelines: **[CONTRIBUTING.md](CONTRIBUTING.md)**
- Can't reverse-engineer your device yet? Open a [Device Support Request](https://github.com/moeyui1/wireless-battery-monitor/issues/new?template=device_request.yml) with your `--scan` output.

## FAQ

**Q: Does it work when installed inside Remote Desktop (RDP / Parsec / Moonlight / ToDesk) or a VM?**
No. Remote desktop sessions only forward virtual mouse/keyboard input events — they do not expose the local machine's physical 2.4G USB HID vendor interfaces or Bluetooth PnP battery properties. Install and run **Wireless Battery Monitor** on the local host where your 2.4G receivers and Bluetooth peripherals are physically connected.

**Q: Why does Windows SmartScreen or Defender warn when downloading the `.exe`?**
Because the release binary is not yet Authenticode code-signed. Every release is built transparently from source by GitHub Actions (`.github/workflows/release.yml`) and published with `SHA256SUMS.txt`. You can also verify and build it yourself with `cargo build --release`.

**Q: Why is my 2.4G or Bluetooth device missing or showing as sleeping?**
- 2.4G peripherals that stay powered off or unresponsive for 15 minutes are automatically hidden from the capsule and flyout, and reappear once awakened (move/press a key and open the panel or click Refresh; configurable via `sleep_hide_after_secs` in `config.toml`, `0` to disable).
- Bluetooth devices appear automatically only while connected and when Windows **Settings → Bluetooth & devices** reports their battery level.
- For unadapted 2.4G models, run `.\wireless-battery-monitor.exe --scan | Out-Host` and see [docs/ADDING_DEVICES.md](docs/ADDING_DEVICES.md).

## Credits & Inspiration

Inspired by [yszyszysz233/2.4G-battery-viewer](https://github.com/yszyszysz233/2.4G-battery-viewer) and protocol documentation from the open-source peripheral community (including OpenRazer and HID++ 2.0).

## License

[MIT](LICENSE)

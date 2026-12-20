# Supported Devices

<p>
  <strong>English</strong> | <a href="SUPPORTED_DEVICES.zh-CN.md">简体中文</a>
</p>

This document lists all peripherals supported by **Wireless Battery Monitor** across both **Windows Bluetooth** and **2.4G Wireless HID**.

### Verification Status Legend

- ✅ **Hardware Verified**: Tested directly on physical hardware (live battery percentage, error/sleep handling verified).
- 🧪 **Protocol Verified / Community Test Welcome**: Uses a verified protocol family or packet-captured unit tests; awaiting confirmation on that specific hardware PID.

---

## 1. Bluetooth Devices (Zero Configuration)

Windows 10/11 natively reads battery levels for standard **BLE GATT Battery Service (`0x180F`)** peripherals and **Bluetooth Classic HFP** headsets and exposes them through PnP device property `{104EA319-6EE2-4701-BD47-8DDBF425BBE5}, 2`.

| Category | Examples | Protocol | Capabilities | Status |
|---|---|---|---|---|
| Bluetooth Headsets & Earbuds (HFP) | Sony WH/WF series, Bose, OPPO Enco, Mi Air, etc. | `bluetooth_pnp` | Battery %, Live connect/disconnect filtering | ✅ Built-in |
| BLE Mice & Keyboards | Keychron, Logitech MX/Pebble (BT mode), Microsoft Surface, etc. | `bluetooth_pnp` | Battery %, Live connect/disconnect filtering | ✅ Built-in |
| Bluetooth Gamepads | Xbox Wireless Controller, DualSense (when reported by Windows) | `bluetooth_pnp` | Battery %, Live connect/disconnect filtering | ✅ Built-in |

> **Note**: If a Bluetooth device shows its battery in **Windows Settings → Bluetooth & devices**, it should appear automatically when connected (toggleable via tray right-click → **监控蓝牙设备**). Proprietary multi-cell reports (such as AirPods left/right/case split) are not exposed by standard Windows PnP properties.

---

## 2. 2.4G Wireless HID Devices

### Razer (`devices/razer.toml`)

| Model | Kind | VID:PID | Interface Filter | Protocol | Capabilities | Status |
|---|---|---|---|---|---|---|
| Razer Basilisk V3 Pro (2.4G) | Mouse | `1532:00AB` | `UP=0x0001 U=0x0002 feat=91` | `razer90` | Battery %, Charging, Sleep, Synapse-safe | ✅ Hardware Verified |
| Razer Basilisk V3 Pro (Wired) | Mouse | `1532:00AA` | `UP=0x0001 U=0x0002 feat=91` | `razer90` | Battery %, Charging, auto-merged with 2.4G | ✅ Hardware Verified |
| Razer Viper V2 Pro (2.4G) | Mouse | `1532:00A6` | `UP=0x0001 U=0x0002 feat=91` | `razer90` | Battery %, Charging, Sleep | 🧪 Protocol Verified |
| Razer DeathAdder V3 Pro (2.4G) | Mouse | `1532:00B7` | `UP=0x0001 U=0x0002 feat=91` | `razer90` | Battery %, Charging, Sleep | 🧪 Protocol Verified |

### MCHOSE (`devices/mchose.toml`)

| Model | Kind | VID:PID | Interface Filter | Protocol | Capabilities | Status |
|---|---|---|---|---|---|---|
| MCHOSE G87 V3 (2.4G) | Keyboard | `3837:1015` | `UP=0xFF80 U=0x0001 in=64 out=64`, `"G87 V3"` | `mchose_qhw` | Battery %, Charging/Full, Sleep, XOR check | ✅ Hardware Verified |
| MCHOSE K87 V3 (2.4G) | Keyboard | `3837:1015` | `UP=0xFF80 U=0x0001 in=64 out=64`, `"K87 V3"` | `mchose_qhw` | Battery %, Charging/Full, Sleep, XOR check | 🧪 Protocol Verified |
| MCHOSE G98 V3 (2.4G) | Keyboard | `3837:1015` | `UP=0xFF80 U=0x0001 in=64 out=64`, `"G98 V3"` | `mchose_qhw` | Battery %, Charging/Full, Sleep, XOR check | 🧪 Protocol Verified |
| MCHOSE X9 (2.4G) | Headset | `3837:6045` | `UP=0xFF90 U=0x0001 in=64 out=64`, `"MCHOSE X9"` | `generic_frame` | Battery %, Charging/Full, Sleep | 🧪 Protocol Verified |

### Logitech LIGHTSPEED / Unifying / Bolt / Nano (`devices/logitech.toml`)

| Model | Kind | VID:PID | Interface Filter | Protocol | Capabilities | Status |
|---|---|---|---|---|---|---|
| Logitech LIGHTSPEED (`C547`, e.g. GPW2 / Superlight) | Mouse | `046D:C547` | `UP=0xFF00 U=0x0002 in=20 out=20` | `logitech_hidpp` | HID++ 2.0 (`0x1004`/`0x1000`/`0x1001`), Charging, Sleep | 🧪 Protocol Verified |
| Logitech G304 / G305 (`C53F`) | Mouse | `046D:C53F` | `UP=0xFF00 U=0x0002 in=20 out=20` | `logitech_hidpp` | HID++ 2.0 Voltage (Alkaline AA curve), Sleep | 🧪 Protocol Verified |
| Logitech G Pro Wireless (`C539`) | Mouse | `046D:C539` | `UP=0xFF00 U=0x0002 in=20 out=20` | `logitech_hidpp` | HID++ 2.0 (`0x1004`/`0x1000`/`0x1001`), Charging, Sleep | 🧪 Protocol Verified |
| Logitech Unifying Receiver (`C52B`, e.g. M590 / MX series) | Auto (Mouse / Keyboard) | `046D:C52B` | `UP=0xFF00 U=0x0002 in=20 out=20` (+ Short `U=0x0001`) | `logitech_hidpp` | Multi-slot (`1..6`), auto name/type (`0x0005`), HID++ 2.0 & 1.0 | 🧪 Protocol Verified |
| Logi Bolt Receiver (`C548`) | Auto (Mouse / Keyboard) | `046D:C548` | `UP=0xFF00 U=0x0002 in=20 out=20` (+ Short `U=0x0001`) | `logitech_hidpp` | Multi-slot (`1..6`), auto name/type (`0x0005`), HID++ 2.0 | 🧪 Protocol Verified |
| Logitech Nano Receiver (`C534` / `C52F`) | Auto (Mouse / Keyboard) | `046D:C534`, `046D:C52F` | `UP=0xFF00 U=0x0002 in=20 out=20` (+ Short `U=0x0001`) | `logitech_hidpp` | Multi-slot, auto name/type (`0x0005`), HID++ 2.0 & 1.0 | 🧪 Protocol Verified |

### ROYUAN / ROYALAXE (`devices/royuan.toml`)

| Model | Kind | VID:PID | Interface Filter | Protocol | Capabilities | Status |
|---|---|---|---|---|---|---|
| ROYALAXE R108 (2.4G / Wired) | Keyboard | `3151:4007` | `UP=0xFFFF U=0x0002 feat=65`, `"ROYALAXE R108"` | `rongyuan_f7` | Battery %, Sleep (`0xF7` + wired `0x82` fallback) | 🧪 Protocol Verified |

### Redragon / Compx (`devices/redragon.toml`)

| Model | Kind | VID:PID | Interface Filter | Protocol | Capabilities | Status |
|---|---|---|---|---|---|---|
| Redragon G62 (2.4G / Bluetooth) | Mouse | `25A7:FA7C` (2.4G), `25A7:FA6C` (BLE) | `UP=0xFF02 U=0x0002 feat=17` (+ `UP=0xFF01 in=17`) | `compx_08` + `bluetooth_pnp` | Battery %, Charging, live `0x03` online check, tri-mode auto-merge | ✅ Hardware Verified |
| Redragon G62 (Wired) | Mouse | `25A7:FA7B` | `UP=0xFF02 U=0x0002 feat=17` (+ `UP=0xFF01 in=17`) | `compx_08` | Battery %, Charging, auto-merged with 2.4G | 🧪 Protocol Verified |

---

## Known Unsupported Devices (Hardware Limitations)

The following wireless peripherals have been investigated on real hardware and are **explicitly not supported** because their receivers do not expose readable battery percentage data over USB HID:

| Model | VID:PID | Reason |
|---|---|---|
| Microsoft Sculpt Ergonomic Mouse / 2.4 GHz Transceiver v9.0 | `045E:07A5` | Neither Microsoft Mouse and Keyboard Center nor Windows PnP (`System.Devices.BatteryLife`) reports a battery level; vendor HID reports `0x21` / `0x28` on `MI_02 COL01` only expose a wireless link-status bit (`0x10`), not a battery percentage. |
| Flydigi APEX 4 (2.4G XInput mode) | `045E:028E` | In XInput mode the receiver binds to Windows' standard Xbox 360 driver (`xusb22.sys`) with no vendor HID collection (`UP=0xFFA0`), and `XInputGetBatteryInformation` returns a hardcoded `Wired / Full` placeholder; reading battery in XInput mode requires Flydigi's proprietary kernel filter driver / Space Station background service. |

---

## Don't See Your Device?

1. Run `.\wireless-battery-monitor.exe --scan | Out-Host` to inspect its `VID:PID` and HID interfaces.
2. Follow **[ADDING_DEVICES.md](ADDING_DEVICES.md)** to add a TOML entry (often zero Rust code!) and test it live with `devices.local.toml`.
3. Or hand **[AGENT_DEVICE_GUIDE.md](AGENT_DEVICE_GUIDE.md)** to your AI coding agent (Codex, Claude Code, Cursor, Copilot, etc.) on the PC where the device is connected to safely probe, implement, test, and open a PR.
4. Or open a [Device Support Request](https://github.com/moeyui1/wireless-battery-monitor/issues/new?template=device_request.yml) and attach your `--scan` output. If you tested a 🧪 entry on real hardware, feel free to open a PR updating its status to ✅!

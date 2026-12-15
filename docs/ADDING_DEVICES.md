# Adding New Device Support

<p>
  <strong>English</strong> | <a href="ADDING_DEVICES.zh-CN.md">简体中文</a>
</p>

**Wireless Battery Monitor** decouples **device catalogs (TOML)**, **protocol drivers (`ProtocolDriver`)**, and **Win32 HID / UI**. In most cases, adding a new 2.4G wireless peripheral requires **zero Rust code**.

> **Using an AI coding agent?** Hand your agent **[AGENT_DEVICE_GUIDE.md](AGENT_DEVICE_GUIDE.md)** — it includes copy-paste prompts, read-only HID probing safety rules, and a step-by-step PR template.

---

## Step 1: Inspect Your Device's HID Interfaces (Read-Only)

Plug in your 2.4G receiver, wake up the device, and run:

```powershell
.\wireless-battery-monitor.exe --scan | Out-Host
```

Record the target device's `VID`, `PID`, `PROD` (product string), vendor `UP` (Usage Page), `U` (Usage), and report sizes (`in`, `out`, `feat`).

---

## Step 2: Test Locally Without Recompiling (`devices.local.toml`)

Copy `devices/TEMPLATE.toml.example` to `devices.local.toml` next to `wireless-battery-monitor.exe` (or `%APPDATA%\wireless-battery-monitor\devices.toml`). You can validate and test live immediately:

```powershell
.\wireless-battery-monitor.exe --validate | Out-Host
.\wireless-battery-monitor.exe --once --debug | Out-Host
```

While the tray app is running, edit `devices.local.toml` and click **Tray Right-Click → 重新加载设备配置 (Reload Device Config)** to apply changes immediately without restarting. Any TOML syntax or parameter error is surfaced via a system notification.

### Option A: Reuse an Existing Protocol Family (Zero Rust Code)

Supported built-in protocol families:

| Protocol | Target Devices | Key `[devices.params]` |
|---|---|---|
| `razer90` | Razer 90-byte Feature Report mice/peripherals | `transaction_id` (default `0x1F`; some older models use `0x3F` or `0xFF`) |
| `mchose_qhw` | MCHOSE QHW keyboards (`UP=0xFF80`, Report ID `0x4D`, cmd `0x0904`) | *(none required)* |
| `logitech_hidpp` | Logitech HID++ 2.0 receivers (`UP=0xFF00`, 20-byte long reports) | `device_index` (default `1`), `chemistry` (`"liion"` or `"alkaline"`) |

Example:

```toml
[[devices]]
id = "razer-my-mouse-wireless"
name = "Razer My Mouse"
kind = "mouse"                 # mouse | keyboard | headset | gamepad | other
vendor_id = 0x1532
product_id = 0x00XX
usage_page = 0x0001
usage = 0x0002
feature_len = 91
protocol = "razer90"

[devices.params]
transaction_id = 0x1F
```

### Option B: Zero-Code Request/Reply Driver (`generic_frame`)

Works for most proprietary 2.4G peripherals that follow *"send fixed report → optional `sum8`/`xor8` checksum → match reply prefix → read battery & status bytes"*:

```toml
[[devices]]
id = "vendor-model-24g"
name = "Vendor Model"
kind = "mouse"
vendor_id = 0x1234
product_id = 0x5678
product_contains = "My Mouse"  # optional case-insensitive filter
usage_page = 0xFF05
usage = 0x0001
input_len = 64
output_len = 64
protocol = "generic_frame"

[devices.params]
mode = "output_input"          # "output_input" (default) or "feature"
report_len = 64
request_hex = "08 7D 72 02 00 01 07 01"
# Optional checksums ("sum8" or "xor8"):
# request_checksum = "sum8"
# request_checksum_start = 0
# request_checksum_end = 19
# request_checksum_offset = 19
# reply_checksum = "sum8"
# reply_checksum_start = 0
# reply_checksum_end = 19
# reply_checksum_offset = 19
reply_prefix_hex = "72"
reply_match_offset = 1
battery_offset = 7
battery_max = 100              # set to 255 if raw value is 0..255
status_offset = 3              # optional
charging_values = [3]
full_values = [4]
discharging_values = [2]
sleeping_values = [0x1A]
```

---

## Step 3: Contribute Your Device Back to the Repo

### TOML-Only PR (Recommended Whenever Possible)

1. Add your `[[devices]]` entry to `devices/<brand>.toml` (or create a brand-new `devices/<brand>.toml` — `build.rs` auto-discovers every `devices/*.toml`, so **no Rust changes are needed**).
2. Update [SUPPORTED_DEVICES.md](SUPPORTED_DEVICES.md) and [SUPPORTED_DEVICES.zh-CN.md](SUPPORTED_DEVICES.zh-CN.md).
3. Run `cargo test` and `cargo run -- --validate`.
4. Open a Pull Request!

### Custom Binary Protocol PR (CRC16 / TLV / Multi-Packet)

1. Create `src/protocols/<protocol_name>.rs` implementing `ProtocolDriver` against the abstract `HidTransport` trait (never call Win32 HID APIs directly inside a protocol driver).
2. Register your driver in `ALL_DRIVERS` inside `src/protocols/mod.rs`.
3. Add unit tests using `crate::hid::mock::MockTransport` covering real captured frames, corrupted checksums, charging state, and sleep/timeout behavior — this lets maintainers verify your PR in CI without owning the physical device.
4. Add the device TOML entry under `devices/` and update both `SUPPORTED_DEVICES` docs.

---

## Safety Rules (Required for All PRs)

- **Read-only battery queries only**: Never send lighting, DPI, macro, keymap, or firmware/flash write commands.
- **Strict interface filtering**: Always constrain `vendor_id`, `product_id`, `usage_page`, `usage`, and report lengths (plus `product_contains` when multiple models share a VID:PID) so unrelated HID devices are never probed.
- **Never fake `0%` when sleeping**: Timeouts, missing responses, and sleep placeholder bytes must return `BatteryReading::sleeping(...)`.

# AI Agent Playbook: Adding Unsupported Device Support & Opening a PR

<p>
  <strong>English</strong> | <a href="AGENT_DEVICE_GUIDE.zh-CN.md">简体中文</a>
</p>

This playbook is written for **AI coding agents** (Codex, Claude Code, Cursor, GitHub Copilot, Aider, Windsurf, etc.) running directly on a contributor's Windows PC where an **unsupported wireless peripheral** (for example, a Microsoft Sculpt Ergonomic `045E:07A5`, a new 2.4G mouse/keyboard, or a wireless headset) is physically connected.

---

## Quick-Start Prompt for Users

Clone the repo on the Windows PC with your device plugged in, open your coding agent in the repo root, and paste:

```text
Read docs/AGENT_DEVICE_GUIDE.md and add battery monitoring support for my "<Device Name>" currently connected to this Windows PC.
Strictly follow all read-only hardware safety rules, verify live readings against the real device, add MockTransport unit tests, run all checks, and help me open a Pull Request.
```

---

## Non-Negotiable Safety & Quality Rules (Agent Must Obey)

1. **Read-only hardware probing ONLY.**
   - **NEVER** fuzz, brute-force, or send undocumented `SetFeature` / `WriteFile` opcodes to a user's peripheral. Blind writes can corrupt DPI profiles, keymaps, RGB flash, RF pairing, or enter firmware bootloader mode.
   - Only send a query frame when it comes from: (a) a documented open-source protocol, (b) an existing driver in `src/protocols/`, or (c) a real USBPcap capture of the vendor's official software reading battery status.
2. **Never fabricate battery percentages.**
   - Timeouts, sleep placeholders, and disconnected states MUST return `BatteryReading::sleeping(...)` (never fake `0%`).
   - If hardware only reports coarse states (e.g. Good / Low) or does not expose battery over USB at all, report the finding honestly to the user instead of inventing precision.
3. **Keep the repository clean and zero-dependency.**
   - Put any temporary Win32 HID inspection scripts in `$env:TEMP` and delete them before committing.
   - Do not add external crates to `Cargo.toml` for a device driver.
4. **Match HID interfaces strictly.**
   - Always pin `vendor_id`, `product_id`, `usage_page`, `usage`, and report sizes (`input_len` / `output_len` / `feature_len`).
   - Add `product_contains` whenever a `VID:PID` is shared across multiple models (e.g. `3837:1015`, `3151:*`).
   - Set `group = "<model-slug>"` when the same physical device has both 2.4G and wired USB charging PIDs so plugging in a cable updates one card in place instead of creating a duplicate.
5. **Confirm before publishing.**
   - Ask the user for explicit confirmation before `git push` or `gh pr create`.
   - **Do NOT bump `Cargo.toml` version or push git tags** in a contributor PR — maintainers handle versioning and Releases.

---

## End-to-End Agent Workflow

### Phase 1 — Scan & Classify the Connected Hardware

Run the built-in read-only scanner and diagnostic poller from PowerShell:

```powershell
cargo run -- --scan
cargo run -- --once --debug
```

Classify the target device before writing any code:

- **Bluetooth device**: Ask the user whether Windows **Settings → Bluetooth & devices** shows a battery percentage. If yes, `src/bluetooth.rs` already reads `DEVPKEY_Bluetooth_Battery` automatically — check `--once --debug` logs for `[bluetooth]` lines rather than writing a HID driver.
- **Wired-only device with no battery** (e.g. corded headsets/keyboards): Stop and inform the user.
- **2.4G Wireless HID receiver**: Record its `VID`, `PID`, `MFG`, `PROD`, and every `UP`, `U`, `in`, `out`, `feat` line.

---

### Phase 2 — Check Existing Protocol Families First (Fast Path)

Many brands share OEM chipsets. Check if the scanned interface matches a built-in protocol in `src/protocols/`:

| Observed HID Shape | Built-in Protocol | Code Needed | Notes |
|---|---|---|---|
| `046D:*`, `UP=0xFF00 U=0x0002 in=20 out=20` | `logitech_hidpp` | TOML only | Supports `max_slots = 6` + sibling Short `U=0x0001` for multi-device receivers (`0x1004`/`0x1000`/`0x1001` & HID++ 1.0) |
| `1532:*`, `UP=0x0001 U=0x0002 feat=91` | `razer90` | TOML only | Set `transaction_id` (`0x1F` / `0x3F` / `0xFF`); use `group` if pairing wired + 2.4G PIDs |
| `3151:*` / `391D:*` / `38A9:*` / `374A:*`, `UP=0xFFFF U=0x0002 feat=65` | `rongyuan_f7` | TOML only | Feature Report `0xF7` status query + wired `0x82` fallback |
| `25A7:*` / `3554:*`, `UP=0xFF02 U=0x0002 feat=17` (+ `UP=0xFF01 in=17`) or `in=17 out=17` | `compx_08` | TOML only | 17-byte `0x08/0x04` Compx/Areson/Fantech/Redragon protocol with `0x55` sum check (`scale = "percent"` or `"tens"`) |
| `3837:1015`, `UP=0xFF80 U=0x0001 in=64 out=64` | `mchose_qhw` | TOML only | Add `product_contains` to distinguish models sharing `3837:1015` |
| Known fixed request/reply frame (optional `sum8`/`xor8` checksum) | `generic_frame` | TOML only | See `devices/TEMPLATE.toml.example` and `docs/ADDING_DEVICES.md` |

Before doing black-box probing on an unknown VID:PID, check whether reputable open-source projects (OpenRazer, Solaar, HeadsetControl, Linux `drivers/hid/`, `2.4G-battery-viewer`) already document its read-only battery query.

---

### Phase 3 — Safe Read-Only Discovery for Unknown Devices

Example: **Microsoft Sculpt Ergonomic (`045E:07A5`)** or any undocumented 2.4G receiver.

1. **Inspect declared HID Report IDs (read-only).**
   - Use Windows HID APIs (`HidD_GetPreparsedData`, `HidP_GetCaps`, `HidP_GetValueCaps`, `HidP_GetButtonCaps`) in a temporary script under `$env:TEMP` to list all declared Feature, Input, and Output Report IDs and byte lengths on the device's vendor/consumer collections (e.g. `UP >= 0xFF00` or `UP=0x000C`).
   - **Do NOT open or log keyboard boot/typing collections (`UP=0x0001 U=0x0006`)** to avoid capturing user keystrokes.
2. **Passive read-only observation first.**
   - Call `HidD_GetFeature` ONLY for declared Feature Report IDs, using their exact declared byte length.
   - Passively listen with `ReadFile` on non-keyboard vendor/consumer Input collections for 10–15 seconds to see if the receiver pushes periodic heartbeat/status reports on its own.
3. **Controlled A/B ground-truth comparison with the user.**
   - Ask the user to perform simple state changes while recording passive/Feature snapshots:
     - **Awake vs. Switched Off / Sleeping** (identifies link/online flags vs. sleep bytes).
     - **Charging vs. Discharging** (for rechargeable devices: plug/unplug USB cable, check if a wired PID also appears).
     - **Full battery vs. Low battery** (for AA/AAA devices like Microsoft Sculpt `045E:07A5`: swap between a fresh battery and a nearly drained battery and diff the exact bytes!).
4. **Official vendor software capture (highest confidence).**
   - If the vendor's official Windows app (e.g. *Microsoft Mouse and Keyboard Center*, *Logi Options+*, *Razer Synapse*, vendor web driver) displays battery status, guide the user to capture 5–10 seconds in **Wireshark + USBPcap** while opening the app and refreshing battery.
   - Filter to the receiver's USB address (`usb.transfer_type == 0x01 || usb.transfer_type == 0x02`), isolate the single read-only query and reply frame, and confirm it sends zero configuration writes.
5. **Mandatory Stop-and-Report Gate.**
   - If descriptor inspection, passive reads, battery A/B swaps, and official-app capture show that the receiver **does not transmit battery level over USB** (or only reports link on/off), **STOP**.
   - Delete any temporary scripts in `$env:TEMP`, summarize the exact bytes/evidence for the user, and offer to post the findings as a comment on the relevant GitHub Issue so future contributors don't repeat the same work.

---

### Phase 4 — Implement the Support Cleanly

#### Path A: Declarative TOML Only (Preferred — Zero Rust Code)

1. Add a `[[devices]]` block to `devices/<brand>.toml` (or create a new `devices/<brand>.toml` — `build.rs` auto-discovers and embeds every `devices/*.toml` file at compile time).
2. Validate and test live:
   ```powershell
   cargo run -- --validate
   cargo run -- --once --debug
   ```

#### Path B: New Rust Protocol Driver (Only When Existing Drivers Cannot Express the Protocol)

1. Create `src/protocols/<protocol_name>.rs` implementing `ProtocolDriver` (`src/protocols/mod.rs`):
   - `access_mode`: Prefer `AccessMode::FeatureOnly` for Feature-Report protocols so the driver never interferes with Windows mouse/keyboard input; use `AccessMode::ReadWrite` only when `WriteFile`/`ReadFile` Output/Input reports are required.
   - `validate_spec`: Validate any custom TOML `params` cleanly so `--validate` catches typos.
   - `read_battery` (or `read_devices` ONLY for multi-slot receivers pairing multiple peripherals on one dongle):
     - Verify response header, command/report ID, value range (`0..=100` or valid mV range), and checksum/CRC.
     - Reject echoed requests, all-zero frames, and corrupted packets.
     - Return `BatteryReading::sleeping(...)` on timeout/sleep/offline; keep timeouts short and bounded so polling never stalls.
2. Register the driver in `src/protocols/mod.rs` (`pub mod ...` and `ALL_DRIVERS`).
3. Add the device entry in `devices/<brand>.toml`.

---

### Phase 5 — Unit Tests & Real Hardware Verification

1. **Add `MockTransport` unit tests** (`crate::hid::mock::MockTransport`) covering:
   - Real captured online battery frame (exact bytes observed from `--once --debug` or capture).
   - Charging and/or full state (if the protocol reports it).
   - Sleeping / offline / timeout state (asserting `ReadStatus::Sleeping`, `percent == None`).
   - Corrupted checksum, echoed request, or truncated frame rejection.
2. **Run all repository checks** (must all pass with zero warnings):
   ```powershell
   cargo fmt --all -- --check
   cargo clippy --all-targets -- -D warnings
   cargo test
   cargo run -- --validate
   ```
3. **Verify on the physical device with the user:**
   - Compare `cargo run -- --once --debug` percentage & charging status against the vendor's official app or known battery state.
   - Turn the device off / let it sleep and verify it reports sleeping (not `0%`), then wake it and verify it recovers cleanly.
   - If dual-mode (2.4G + wired USB charging), plug in the cable and verify it merges into one device card (`group`) instead of duplicating.
   - Confirm normal cursor/typing responsiveness is unaffected during polling.
4. **Delete all temporary probe scripts** from `$env:TEMP` and confirm `git status` contains only clean project files.

---

### Phase 6 — Update Documentation

Update **both** device catalog tables:

- `docs/SUPPORTED_DEVICES.md`
- `docs/SUPPORTED_DEVICES.zh-CN.md`

Use honest verification badges:
- `✅ Hardware Verified` / `✅ 真机已验证` — live battery reading (and sleep/charging if applicable) verified on physical hardware.
- `🧪 Protocol Verified` / `🧪 协议已验证` — unit-tested against captured frames only (not yet verified live on the physical model).

---

### Phase 7 — Guide the User to Open a Pull Request

Once all checks and hardware tests pass, walk the user through opening a clean PR (ask before pushing or creating the PR!).

#### 1. Create a Fork & Feature Branch

If the user has GitHub CLI (`gh`) installed and authenticated:

```powershell
gh repo fork moeyui1/wireless-battery-monitor --remote
git checkout -b feat/device-<brand>-<model>
```

Or if they already forked on GitHub:

```powershell
git checkout -b feat/device-<brand>-<model>
```

#### 2. Commit Cleanly

```powershell
git status
git add devices/ src/ docs/
git commit -m "feat(devices): add <Brand Model> battery support"
```

#### 3. Push & Open the PR (After User Confirmation)

```powershell
git push -u origin feat/device-<brand>-<model>
@'
## Device / 新增设备
- **Model**: <Brand Model>
- **Kind**: Mouse / Keyboard / Headset / Gamepad
- **VID:PID**: `XXXX:XXXX` (wired PID if dual-mode: `XXXX:YYYY`)
- **HID Interface**: `UP=0xXXXX U=0xXXXX in=.. out=.. feat=..`
- **Protocol**: `<existing protocol or new driver name>`

## Protocol & Verification Notes / 协议与实测说明
- Protocol source / discovery method: <e.g. open-source spec / read-only descriptor + USBPcap capture>
- Verified on physical hardware: Yes / No
- Comparison with vendor software / known battery state: <e.g. `--once` reports 78%, vendor app reports 78%>
- Sleep / wake / charging / wired handoff tested: <brief notes>

## Sample `--once --debug` Output / 实测报文摘录
```text
<paste sanitized TX/RX and parsed output here>
```

## Checklist
- [x] Read-only battery queries only (no lighting/DPI/keymap/firmware writes)
- [x] Strict HID interface matching (`VID:PID`, `UP`, `U`, lengths, `product_contains` if shared)
- [x] Sleep/offline returns `BatteryReading::sleeping(...)` (never fake `0%`)
- [x] `MockTransport` unit tests added and passing
- [x] `cargo fmt --all -- --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `cargo run -- --validate` all pass
- [x] Updated `docs/SUPPORTED_DEVICES.md` and `docs/SUPPORTED_DEVICES.zh-CN.md`

<!-- If this resolves an existing Device Support Request issue, uncomment: -->
<!-- Closes #<issue-number> -->
'@ | gh pr create --draft --title "feat(devices): add <Brand Model> support" --body-file -
```

If `gh` is not installed, give the user the exact `git push` command, the GitHub Compare/PR URL (`https://github.com/moeyui1/wireless-battery-monitor/compare`), and the filled-out Markdown PR body ready to paste.

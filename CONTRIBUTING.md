# Contributing to Wireless Battery Monitor

Thank you for your interest in contributing! Whether you're adding a new 2.4G wireless device, verifying an existing model on physical hardware, or improving the Win11 tray & flyout UI, contributions are warmly welcomed.

*(中文贡献指南请同时参考 [docs/ADDING_DEVICES.zh-CN.md](docs/ADDING_DEVICES.zh-CN.md)。)*

## Adding a New Device (Fast Path)

Most new devices only need a TOML entry in `devices/<brand>.toml` — no Rust code required.
See **[docs/ADDING_DEVICES.md](docs/ADDING_DEVICES.md)** ([简体中文](docs/ADDING_DEVICES.zh-CN.md)) for the full guide and `devices/TEMPLATE.toml.example`.

## Adapting an Unsupported Device with an AI Coding Agent

Have an unsupported peripheral plugged into your Windows PC? Point your coding agent (Codex, Claude Code, Cursor, Copilot, etc.) at **[docs/AGENT_DEVICE_GUIDE.md](docs/AGENT_DEVICE_GUIDE.md)** ([简体中文](docs/AGENT_DEVICE_GUIDE.zh-CN.md)) for read-only HID discovery rules, testing requirements, and a ready-to-use PR workflow.

## Development Checks

Before opening a Pull Request, please run:

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo run -- --validate
```

## PR Checklist

- [ ] Read-only battery queries only (no lighting/DPI/keymap/firmware writes).
- [ ] Strict HID interface matching (`vendor_id`, `product_id`, `usage_page`, `usage`, report lengths).
- [ ] Sleep/offline states return `BatteryReading::sleeping(...)` instead of `0%`.
- [ ] Protocol drivers include `MockTransport` unit tests for real frames, bad checksums, and timeouts.
- [ ] Updated `docs/SUPPORTED_DEVICES.md` and `docs/SUPPORTED_DEVICES.zh-CN.md` with honest verification status (✅ hardware verified vs 🧪 unit-tested).

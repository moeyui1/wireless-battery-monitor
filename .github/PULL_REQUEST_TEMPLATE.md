## Summary / 改动说明

- What does this PR add or fix?
- If adding a device, specify brand, model, `VID:PID`, and connection mode (2.4G / Wired / Bluetooth).

## Verification / 验证情况

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --all-targets -- -D warnings`
- [ ] `cargo test`
- [ ] `cargo run -- --validate`
- [ ] Tested on real hardware (state exact readings & states tested, or note if unit-tested only)

## Safety & Docs Checklist / 安全与文档检查

- [ ] Strictly read-only battery queries (no lighting, DPI, keymap, or firmware writes)
- [ ] Strict HID interface filtering (`vendor_id`, `product_id`, `usage_page`, `usage`, report lengths)
- [ ] Updated `docs/SUPPORTED_DEVICES.md` and `docs/SUPPORTED_DEVICES.zh-CN.md` (if adding/verifying devices)

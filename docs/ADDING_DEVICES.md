# 添加新设备支持指南

`hidbat` 将 **设备清单（TOML）**、**协议族驱动（`ProtocolDriver`）** 与 **HID 传输 / UI** 完全解耦。大多数情况下，新增一款同品牌或简单请求-回复协议的 2.4G 外设**不需要写任何 Rust 代码**。

## 第 1 步：只读扫描本机 HID 接口

插上你的 2.4G 接收器并唤醒外设，执行：

```powershell
.\hidbat.exe --scan | Out-Host
```

记录目标设备的 `VID`、`PID`、`PROD`（产品名）、厂商自定义接口的 `UP`（Usage Page）、`U`（Usage）以及 `in` / `out` / `feat` 报文长度。

## 第 2 步：免编译本地验证（`devices.local.toml`）

在 `hidbat.exe` 同目录（或 `%APPDATA%\hidbat\devices.toml`）新建 `devices.local.toml`，按协议类型添加条目即可直接用 `hidbat.exe --once --debug` 验证，无需重新编译。

### 情况 A：复用已有协议族（如 `razer90`、`mchose_qhw`）

```toml
[[devices]]
id = "razer-my-mouse"
name = "Razer My Mouse"
kind = "mouse"          # mouse | keyboard | headset | gamepad | other
vendor_id = 0x1532
product_id = 0x00XX
usage_page = 0x0001
usage = 0x0002
feature_len = 91
protocol = "razer90"

[devices.params]
transaction_id = 0x1F
```

### 情况 B：零代码通用帧协议（`generic_frame`）

适用于「发送固定请求帧 → 校验回复前缀 → 从固定偏移取电量字节」的常见 2.4G 外设：

```toml
[[devices]]
id = "vendor-model-24g"
name = "My Wireless Device"
kind = "mouse"
vendor_id = 0x1234
product_id = 0x5678
product_contains = "My Mouse"   # 可选，用于区分同 VID:PID 型号
usage_page = 0xFF05
usage = 0x0001
input_len = 64
output_len = 64
protocol = "generic_frame"

[devices.params]
mode = "output_input"           # "output_input"（默认）或 "feature"
report_len = 64
request_hex = "08 7D 72 02 00 01 07 01"
reply_prefix_hex = "72"
reply_match_offset = 1
battery_offset = 7
battery_max = 100               # 原始值为 0~255 时填 255
# 可选状态字节映射：
status_offset = 3
charging_values = [3]
full_values = [4]
discharging_values = [2]
sleeping_values = [0x1A]
```

## 第 3 步：实现全新私有协议驱动（可选）

如果设备使用复杂校验（CRC16、TLV、序列号或分包），请按以下 3 步提交 PR：

1. 在 `src/protocols/` 新增文件实现 `ProtocolDriver` Trait（仅通过抽象的 `HidTransport` 收发字节，不直接调用 Win32 API）。
2. 在 `src/protocols/mod.rs` 的 `ALL_DRIVERS` 数组中注册该驱动。
3. 使用 `crate::hid::mock::MockTransport` 编写单元测试，覆盖真实抓包、坏校验拒绝、充电状态与休眠超时处理，确保没有真机的维护者也能通过 `cargo test` 验证。

## 提交 PR 前的安全约定

- **只发电量查询命令**：绝不发送改灯效、改 DPI、改键位或写 Flash/配置命令。
- **严格匹配接口**：尽量同时限定 `vendor_id`、`product_id`、`usage_page`、`usage` 和报文长度，必要时加 `product_contains`，避免误触同厂其他设备。
- **休眠绝不伪造 0%**：无回复、超时或休眠占位态必须返回 `BatteryReading::sleeping(...)`。

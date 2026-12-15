# 添加新设备支持指南

<p>
  <a href="ADDING_DEVICES.md">English</a> | <strong>简体中文</strong>
</p>

**Wireless Battery Monitor** 将 **声明式设备表（TOML）**、**协议族驱动（`ProtocolDriver`）** 与 **Win32 HID / UI 层** 完全解耦。大多数情况下，新增一台 2.4G 无线外设**不需要写任何 Rust 代码**。

> **准备用 AI Coding Agent 帮你适配？** 直接把 **[AGENT_DEVICE_GUIDE.zh-CN.md](AGENT_DEVICE_GUIDE.zh-CN.md)** 交给你的 Agent，内含开箱即用提示词、只读硬件安全红线、测试清单与提 PR 模板。

---

## 第 1 步：只读扫描本机 HID 接口

插上 2.4G 接收器并唤醒外设，执行：

```powershell
.\wireless-battery-monitor.exe --scan | Out-Host
```

记录目标设备的 `VID`、`PID`、`PROD`（产品名）、厂商自定义接口的 `UP`（Usage Page）、`U`（Usage）以及 `in` / `out` / `feat` 报文长度。

---

## 第 2 步：免编译本地实测（`devices.local.toml`）

复制 `devices/TEMPLATE.toml.example` 到 `wireless-battery-monitor.exe` 同目录并重命名为 `devices.local.toml`（或放到 `%APPDATA%\wireless-battery-monitor\devices.toml`），然后直接校验与实测：

```powershell
.\wireless-battery-monitor.exe --validate | Out-Host
.\wireless-battery-monitor.exe --once --debug | Out-Host
```

托盘常驻时，改完 `devices.local.toml` 可直接右键托盘 → **「重新加载设备配置」** 立即生效，无需重启；若配置有语法或参数错误，会直接弹系统通知指出问题。

### 方式 A：复用已有协议族（零 Rust 代码）

| 协议名 | 适用设备 | 常用 `[devices.params]` |
|---|---|---|
| `razer90` | 雷蛇 90 字节 Feature Report 无线鼠标/外设 | `transaction_id`（默认 `0x1F`，部分老型号为 `0x3F` 或 `0xFF`） |
| `mchose_qhw` | 迈从 QHW 方案键盘（`UP=0xFF80`，Report ID `0x4D`，命令 `0x0904`） | *(无需额外参数)* |
| `logitech_hidpp` | 罗技 HID++ 2.0 接收器（`UP=0xFF00`，20 字节长报文） | `device_index`（默认 `1`）、`chemistry`（`"liion"` 或 `"alkaline"`） |

示例：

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

### 方式 B：零代码通用帧驱动（`generic_frame`）

适用于大多数「发送固定请求帧 → 可选 `sum8`/`xor8` 校验 → 校验回复前缀 → 从固定偏移读取电量与充电状态」的 2.4G 外设：

```toml
[[devices]]
id = "vendor-model-24g"
name = "Vendor Model"
kind = "mouse"
vendor_id = 0x1234
product_id = 0x5678
product_contains = "My Mouse"  # 可选，区分同 VID:PID 不同型号
usage_page = 0xFF05
usage = 0x0001
input_len = 64
output_len = 64
protocol = "generic_frame"

[devices.params]
mode = "output_input"          # "output_input"（默认）或 "feature"
report_len = 64
request_hex = "08 7D 72 02 00 01 07 01"
# 可选请求/回复校验（"sum8" 或 "xor8"）：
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
battery_max = 100              # 原始值为 0~255 时填 255
status_offset = 3              # 可选
charging_values = [3]
full_values = [4]
discharging_values = [2]
sleeping_values = [0x1A]
```

---

## 第 3 步：提交 PR 贡献给社区

### 纯 TOML 贡献（推荐）

1. 将条目加到对应的 `devices/<brand>.toml`，或直接新建 `devices/<brand>.toml`（`build.rs` 会自动扫描打包，**完全不用改 Rust 代码**）。
2. 同步更新 [SUPPORTED_DEVICES.md](SUPPORTED_DEVICES.md) 和 [SUPPORTED_DEVICES.zh-CN.md](SUPPORTED_DEVICES.zh-CN.md)。
3. 本地跑通 `cargo test` 与 `cargo run -- --validate` 后提交 PR。

### 新增自定义私有协议驱动（CRC16 / TLV / 多包交互）

1. 在 `src/protocols/` 新增 `<protocol_name>.rs`，面向抽象 `HidTransport` 实现 `ProtocolDriver` Trait（不要在协议驱动里直接调 Win32 API）。
2. 在 `src/protocols/mod.rs` 的 `ALL_DRIVERS` 数组中注册该驱动。
3. 使用 `crate::hid::mock::MockTransport` 编写单测，覆盖真实抓包、坏校验拒绝、充电状态与休眠超时，让没有真机的维护者也能在 CI 里通过 `cargo test` 验 PR。
4. 补上 `devices/*.toml` 条目并更新中英文支持设备清单。

---

## 安全约定（所有 PR 必须遵守）

- **只发只读电量查询**：绝不发送改灯效、改 DPI、改键位、写宏或写 Flash/配置命令。
- **严格限定接口匹配**：务必同时限定 `vendor_id`、`product_id`、`usage_page`、`usage` 与报文长度（同 VID:PID 多型号时加 `product_contains`），杜绝向无关 HID 设备盲发报文。
- **休眠绝不伪造 0%**：无回复、超时或休眠占位态必须返回 `BatteryReading::sleeping(...)`。

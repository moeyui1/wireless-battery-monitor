# AI Agent 新设备适配与提 PR 指南

<p>
  <a href="AGENT_DEVICE_GUIDE.md">English</a> | <strong>简体中文</strong>
</p>

本文档面向运行在贡献者本机 Windows 电脑上的 **AI Coding Agent**（Codex、Claude Code、Cursor、GitHub Copilot、Aider、Windsurf 等）：当你手头有一台**尚未支持的无线外设**（例如微软 Sculpt Ergonomic 大馒头 `045E:07A5`、新款 2.4G 键鼠或无线耳机）时，可以直接让你的 Agent 严格按照本手册安全完成「只读探测 → 适配开发 → 单元测试与真机验证 → 提 PR」全流程。

---

## 用户开箱即用提示词（直接复制给你的 Agent）

在插着目标外设的 Windows 电脑上克隆本仓库，在仓库根目录打开你的 Coding Agent，直接粘贴：

```text
请阅读 docs/AGENT_DEVICE_GUIDE.zh-CN.md，帮我为当前插在这台 Windows 电脑上的「<你的设备名称，例如：微软 Sculpt 大馒头>」适配电量监控支持。
请严格遵守只读硬件安全红线，完成真机验证、补充 MockTransport 单元测试、跑完所有检查，并引导我提交 Pull Request。
```

---

## 硬件安全与代码红线（Agent 必须严格遵守）

1. **严禁盲写，全程只读探测。**
   - **绝对禁止**对用户外设穷举、fuzz 或发送未知操作码的 `SetFeature` / `WriteFile`。盲目写入可能破坏 DPI、改键配置、灯效闪存、2.4G 对码状态，甚至误触发固件升级（Bootloader）模式。
   - 只有在以下三种来源之一证实为只读状态查询时，才允许发送查询报文：(a) 已公开可靠的开源协议资料；(b) 本仓库 `src/protocols/` 已有协议族；(c) 对厂商官方软件读取电量过程实抓的 USBPcap 报文。
2. **绝不伪造电量百分比。**
   - 超时、休眠占位值、设备关机必须返回 `BatteryReading::sleeping(...)`，严禁伪造 `0%`。
   - 若硬件本身仅上报粗粒度档位（如「良好/低电量」），或抓包证实接收器压根不向 USB 传输电池字段，应如实向用户说明硬件限制，不要强行伪造 1% 步进百分比。
3. **保持仓库零额外依赖、无临时脚本残留。**
   - 临时探测脚本统一放在 `$env:TEMP`，提交前务必删除。
   - 不得为了适配单个设备向 `Cargo.toml` 引入额外第三方 crate。
4. **严格限定 HID 接口匹配条件。**
   - 必须精确匹配 `vendor_id`、`product_id`、`usage_page`、`usage` 及报文长度（`input_len` / `output_len` / `feature_len`）。
   - 多个型号共用同一 `VID:PID` 时（如 `3837:1015`、`3151:*`），必须同时填写 `product_contains`。
   - 双模外设（2.4G 接收器 + USB 有线充电口有不同 PID）应设置相同的 `group = "<型号标识>"`，插线充电时自动合并为单条卡片，避免重复显示。
5. **发布前向用户确认。**
   - 在执行 `git push` 或 `gh pr create` 之前，必须先请用户确认。
   - 贡献者 PR **不要自行修改 `Cargo.toml` 版本号或推送 Git Tag**，发版与版本号由仓库维护者统一管理。

---

## Agent 端到端适配流程

### 阶段 1：扫描并归类本机外设

在 PowerShell 运行只读扫描与诊断命令：

```powershell
cargo run -- --scan
cargo run -- --once --debug
```

动手前先明确设备归类：

- **蓝牙设备**：先请用户确认 Windows「设置 → 蓝牙和其他设备」是否显示该设备电量。若系统设置里已能显示，`src/bluetooth.rs` 会自动读取 `DEVPKEY_Bluetooth_Battery`，只需查看 `--once --debug` 的 `[bluetooth]` 日志排查，无需写 HID 驱动。
- **纯有线无电池设备**（如常规有线键鼠/有线耳机）：直接告知用户无需适配并结束。
- **2.4G 无线 HID 接收器**：记录目标设备的 `VID`、`PID`、`MFG`、`PROD` 以及所有 `UP`、`U`、`in`、`out`、`feat` 信息。

---

### 阶段 2：优先核对现有协议族（零 Rust 代码快车道）

大量外设共用公版主控或品牌协议，先对照下表检查是否可直接复用 `src/protocols/` 已有驱动：

| 扫描到的 HID 接口特征 | 对应内置协议 | 所需改动 | 说明 |
|---|---|---|---|
| `046D:*`, `UP=0xFF00 U=0x0002 in=20 out=20` | `logitech_hidpp` | 仅 TOML | 支持 `max_slots = 6` 多设备接收器（配合 Short `U=0x0001`），覆盖 `0x1004`/`0x1000`/`0x1001` 与 HID++ 1.0 |
| `1532:*`, `UP=0x0001 U=0x0002 feat=91` | `razer90` | 仅 TOML | 配置 `transaction_id`（`0x1F` / `0x3F` / `0xFF`）；有线+无线双 PID 用 `group` 合并 |
| `3151:*` / `391D:*` / `38A9:*` / `374A:*`, `UP=0xFFFF U=0x0002 feat=65` | `rongyuan_f7` | 仅 TOML | 65 字节 Feature Report `0xF7` 接收器查询 + 有线 `0x82` 回退 |
| `25A7:*` / `3554:*`, `UP=0xFF02 U=0x0002 feat=17`（配合 `UP=0xFF01 in=17`）或 `in=17 out=17` | `compx_08` | 仅 TOML | 17 字节 `0x08/0x04` Compx/Areson/红龙协议，`0x55` 字节和校验（`scale = "percent"` 或 `"tens"`） |
| `3837:1015`, `UP=0xFF80 U=0x0001 in=64 out=64` | `mchose_qhw` | 仅 TOML | 务必配 `product_contains` 区分同 VID:PID 型号 |
| 已知固定请求/回复帧（可选 `sum8`/`xor8` 校验） | `generic_frame` | 仅 TOML | 详见 `devices/TEMPLATE.toml.example` 与 `docs/ADDING_DEVICES.zh-CN.md` |

若属于未知 `VID:PID`，动手黑盒探测前先查询可靠的开源外设项目（如 OpenRazer、Solaar、HeadsetControl、Linux 内核 `drivers/hid/`、`2.4G-battery-viewer` 等）是否已有文档化的只读电量协议。

---

### 阶段 3：未知协议的安全只读探测（以微软大馒头 `045E:07A5` 为例）

1. **只读解析 HID 报告描述符。**
   - 在 `$env:TEMP` 编写临时脚本调用 Windows HID API（`HidD_GetPreparsedData`、`HidP_GetCaps`、`HidP_GetValueCaps`、`HidP_GetButtonCaps`），枚举厂商/消费者集合（如 `UP >= 0xFF00` 或 `UP=0x000C`）中所有声明的 Feature / Input / Output Report ID 与字节长度。
   - **严禁打开或记录键盘输入集合（`UP=0x0001 U=0x0006`）**，避免接触用户按键隐私。
2. **先做纯被动只读采集。**
   - 仅针对描述符中明确声明的 Feature Report ID，按声明的准确长度调用只读 `HidD_GetFeature`。
   - 在非键盘的厂商/消费者 Input 集合上用 `ReadFile` 被动监听 10~15 秒，观察接收器是否会定时主动推送心跳/状态报文。
3. **与用户配合做受控 A/B 对照测试。**
   - 请用户配合切换明确状态，逐字节对比只读快照差异：
     - **开机活跃 vs. 关机/休眠**：定位在线/连接标志位与休眠占位字节。
     - **充电 vs. 放电**（可充电设备）：插拔有线充电线，同时观察是否出现额外的有线 PID。
     - **满电 vs. 低电**（5 号/7 号干电池设备，如微软 Sculpt 大馒头 `045E:07A5`）：分别装入新电池与快耗尽的旧电池，对比差异字节！
4. **官方软件 USBPcap 抓包（最高置信度）。**
   - 若官方软件（如 *Microsoft Mouse and Keyboard Center*、*Logi Options+*、厂商网页驱动等）能显示电量，引导用户用 **Wireshark + USBPcap** 在打开软件刷新电量的 5~10 秒内抓一段 USB 包。
   - 过滤到目标接收器地址（`usb.transfer_type == 0x01 || usb.transfer_type == 0x02`），提取单条只读查询与回复报文，并确认不包含任何配置写入指令。
5. **强制止损与结论上报门槛。**
   - 若描述符分析、被动监听、换电池 A/B 对比与官方软件抓包共同证实该接收器**不通过 USB 上报电量**（或仅上报开关机在线状态），请**立刻停止适配**。
   - 清理 `$env:TEMP` 临时脚本，把原始字节与分析结论清晰汇报给用户，并协助把调研结果补充到对应 GitHub Issue 中，避免后来者重复踩坑。

---

### 阶段 4：规范实现适配代码

#### 路径 A：纯声明式 TOML（优先，零 Rust 代码）

1. 在 `devices/<品牌>.toml` 中新增 `[[devices]]` 条目（可新建品牌文件，`build.rs` 编译时会自动发现并内嵌全部 `devices/*.toml`）。
2. 执行校验与真机实测：
   ```powershell
   cargo run -- --validate
   cargo run -- --once --debug
   ```

#### 路径 B：新增 Rust 协议驱动（仅当现有驱动无法表达时）

1. 新增 `src/protocols/<协议名>.rs` 实现 `ProtocolDriver`（定义见 `src/protocols/mod.rs`）：
   - `access_mode`：Feature Report 协议优先使用 `AccessMode::FeatureOnly`（零访问权限打开句柄，绝不干扰系统键鼠输入）；仅当需要 `WriteFile`/`ReadFile` 收发 Output/Input 报文时使用 `AccessMode::ReadWrite`。
   - `validate_spec`：严格校验 TOML 自定义 `params`，确保 `--validate` 能提前拦住配置笔误。
   - `read_battery`（仅多槽位一拖多接收器才覆盖 `read_devices`）：
     - 严格校验回复帧头、命令字/Report ID、数值范围（`0..=100` 或合理电压毫伏范围）以及校验和/CRC。
     - 拒绝请求回显、全零帧和截断/损坏报文。
     - 休眠、超时或离线统一返回 `BatteryReading::sleeping(...)`，并控制超时上限避免卡顿。
2. 在 `src/protocols/mod.rs` 注册新模块并加入 `ALL_DRIVERS`。
3. 在 `devices/<品牌>.toml` 添加对应设备条目。

---

### 阶段 5：补充单测与真机全项验证

1. **编写 `MockTransport` 单元测试**（使用 `crate::hid::mock::MockTransport`），至少覆盖：
   - 真实抓包得到的在线电量帧；
   - 充电中 / 已充满状态（如协议支持）；
   - 休眠 / 离线 / 超时场景（断言返回 `ReadStatus::Sleeping` 且 `percent == None`）；
   - 校验和错误、回显帧或截断报文被安全拒绝。
2. **运行全部仓库检查**（必须全部零警告通过）：
   ```powershell
   cargo fmt --all -- --check
   cargo clippy --all-targets -- -D warnings
   cargo test
   cargo run -- --validate
   ```
3. **与用户一起完成真机核验：**
   - 核对 `cargo run -- --once --debug` 输出的电量与充电状态是否与官方软件或已知电量一致。
   - 关闭/休眠设备确认显示休眠而非 `0%`，再唤醒确认自动恢复在线。
   - 若为有线/2.4G 双模设备，插上充电线确认原地切换为充电态（依靠 `group` 合并），不会多出一条重复设备。
   - 确认轮询期间鼠标移动、键盘输入无任何掉帧或卡顿。
4. **清理临时文件**：删除 `$env:TEMP` 中的探测脚本，用 `git status` 确认工作区干净。

---

### 阶段 6：同步更新支持设备文档

请同时更新中英文设备清单：

- `docs/SUPPORTED_DEVICES.md`
- `docs/SUPPORTED_DEVICES.zh-CN.md`

如实标注验证状态：
- `✅ 真机已验证` / `✅ Hardware Verified`：已在实际硬件上测通实时电量（及休眠/充电状态）。
- `🧪 协议已验证` / `🧪 Protocol Verified`：仅通过抓包单测验证，尚未在真机实测。

---

### 阶段 7：引导用户提交 Pull Request

所有检查与真机验证通过后，按以下步骤协助用户提 PR（**执行 `git push` 和 `gh pr create` 前必须先请用户确认**）。

#### 1. Fork 仓库并创建特性分支

如果用户已安装并登录 GitHub CLI（`gh`）：

```powershell
gh repo fork moeyui1/wireless-battery-monitor --remote
git checkout -b feat/device-<品牌>-<型号>
```

如果用户已在网页端 Fork 并克隆了自己的仓库：

```powershell
git checkout -b feat/device-<品牌>-<型号>
```

#### 2. 提交变更

```powershell
git status
git add devices/ src/ docs/
git commit -m "feat(devices): add <品牌 型号> battery support"
```

#### 3. 推送分支并创建 PR（经用户确认后执行）

```powershell
git push -u origin feat/device-<品牌>-<型号>
@'
## 新增设备 / Device
- **型号 / Model**: <品牌 型号>
- **类型 / Kind**: 鼠标 / 键盘 / 耳机 / 手柄
- **VID:PID**: `XXXX:XXXX`（双模有线 PID 如有：`XXXX:YYYY`）
- **HID 接口**: `UP=0xXXXX U=0xXXXX in=.. out=.. feat=..`
- **协议族 / Protocol**: `<复用协议名 或 新增驱动名>`

## 协议来源与实测说明 / Protocol & Verification
- 协议依据：<例如：开源协议资料 / 只读描述符 + USBPcap 抓包>
- 是否已完成真机实测：是 / 否
- 与官方软件或已知电量核对：<例如：`--once` 读数 78%，官方软件显示 78%>
- 休眠 / 唤醒 / 充电 / 有线切换测试：<简述结果>

## `--once --debug` 报文摘录
```text
<贴上脱敏后的 TX/RX 与解析输出>
```

## 自查清单 / Checklist
- [x] 仅使用只读电量查询（无灯效/DPI/改键/固件写入）
- [x] HID 接口匹配条件严格（`VID:PID`、`UP`、`U`、报文长度及共享 ID 的 `product_contains`）
- [x] 休眠/离线返回 `BatteryReading::sleeping(...)`（绝不伪造 `0%`）
- [x] 已补充并通过 `MockTransport` 单元测试
- [x] `cargo fmt --all -- --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test`、`cargo run -- --validate` 全部通过
- [x] 已同步更新 `docs/SUPPORTED_DEVICES.md` 与 `docs/SUPPORTED_DEVICES.zh-CN.md`

<!-- 若本 PR 解决了某个设备适配申请 Issue，取消下方注释： -->
<!-- Closes #<issue编号> -->
'@ | gh pr create --draft --title "feat(devices): add <品牌 型号> support" --body-file -
```

如果用户电脑未安装 `gh`，请直接输出精确的 `git push` 命令、GitHub 创建 PR 链接（`https://github.com/moeyui1/wireless-battery-monitor/compare`），以及填好的 PR Markdown 正文供用户一键复制粘贴。

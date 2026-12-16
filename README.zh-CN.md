# Wireless Battery Monitor — Windows 无线外设电量监控

<p align="center">
  <a href="README.md">English</a> | <strong>简体中文</strong>
</p>

<p align="center">
  <a href="https://github.com/moeyui1/wireless-battery-monitor/actions/workflows/ci.yml"><img src="https://github.com/moeyui1/wireless-battery-monitor/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="License: MIT"></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%20%2F%2011-0078D6.svg" alt="Windows 10/11">
  <img src="https://img.shields.io/badge/built%20with-Rust-orange.svg" alt="Rust">
</p>

轻量、零外部运行时的 Windows 10/11 无线外设电量监控工具，同时覆盖 **2.4G 私有 HID 外设** 与 **Windows 系统蓝牙设备**。默认采用 **任务栏叠层进度条胶囊**（也可随时切换为 **单一系统托盘图标**），搭配 **Win11 原生 Acrylic 毛玻璃弹出层 + 低电主动提醒**，既直观又不占满任务栏。

<p align="center">
  <img src="docs/assets/flyout-preview.png" alt="Wireless Battery Monitor Win11 毛玻璃弹出层预览" width="440">
</p>

## 核心特性

- **双显示模式 + Win11 原生毛玻璃弹出层**：
  - **任务栏胶囊模式（默认）**：贴合任务栏的半透明磨砂胶囊，最多同屏显示 6 台设备（1~3 台单列叠放，4~6 台双列网格，超出部分点开详情面板查看）；支持右键切换 **托盘左侧 / 任务栏最左** 预设与 **设备排序（按鼠标/键盘/耳机/手柄，或低电量优先）**，自适应不同 DPI 与任务栏高度，跟随自动隐藏任务栏并在竖排任务栏下自动回退为托盘图标。
  - **系统托盘图标模式**：右键菜单 → **「显示模式」** 可随时切换为经典单一多柱托盘图标。
  - 两种模式左键均可展开原生 DWM Acrylic（`DWMSBT_TRANSIENTWINDOW`）毛玻璃弹出卡片，实时跟随系统壳深浅色与主题色阶。
- **原生中英文双语界面**：默认自动跟随 Windows 系统显示语言，也可在托盘右键菜单实时切换 `跟随系统 / English / 简体中文`，无需重启。
- **2.4G + 蓝牙统一监控**：2.4G 接收器通过底层 Win32 HID 协议读取，蓝牙鼠标/键盘/耳机/手柄直接读取 Windows 设置同源 PnP 电量属性（零额外蓝牙发包，自动过滤未连接的残留缓存设备，可在托盘菜单一键开关）。
- **极致轻量，零外部依赖**：纯 Rust + Win32 / DWM / GDI+ / WinHTTP，单文件不足 1 MB，不依赖 `.NET` / `WebView2` / `Electron` / `Python`。关闭弹窗后后台工作集仅约 **0.1~0.2 MB**（提交内存约 2~3 MB），静默 CPU **0.00%**，后台轮询线程自动启用 Win11 能效核调度（EcoQoS）。
- **低干扰、游戏友好**：默认每 **5 分钟**轮询一次，缓存已匹配 HID 路径免全量枚举；检测到全屏游戏/视频/演示或锁屏时（`SHQueryUserNotificationState`）自动暂停定时查询，切回桌面点开托盘即自动补查。
- **安全可控的检查更新**：仅在你点开主面板时通过系统自带 WinHTTP 静默检查一次 GitHub Releases（可在右键菜单关闭），绝不静默覆盖；发现新版本后需经你手动确认，自动校验 `SHA256SUMS.txt` 并无黑窗原子替换重启。
- **极易扩展与贡献新设备**：`build.rs` 构建期自动打包 `devices/*.toml`，同时支持程序同目录 `devices.local.toml` **免编译热加载**、`--validate` 校验与右键菜单「重新加载设备配置」。
- **隐私与安全**：无任何遥测、默认不写日志、托盘静默时不产生网络请求（打开面板时检查更新可关闭）；只发送只读电量查询命令，绝不触碰灯效、DPI、键位或固件。

## 已支持设备

完整设备支持列表与验证状态请查看 **[docs/SUPPORTED_DEVICES.zh-CN.md](docs/SUPPORTED_DEVICES.zh-CN.md)**（[English](docs/SUPPORTED_DEVICES.md)）。

- **蓝牙设备**：Windows「设置 → 蓝牙和其他设备」中能够显示电量的蓝牙鼠标、键盘、耳机（HFP）与手柄均可开箱即用。
- **2.4G 外设**：已内置 **Razer 雷蛇**（`razer90`，兼容雷云后台并发）、**MCHOSE 迈从**（`mchose_qhw` 与 `generic_frame`）、**Logitech 罗技 LIGHTSPEED / Unifying / Bolt / Nano**（`logitech_hidpp`，支持多槽位自动识别）、**ROYUAN / ROYALAXE 御斧**（`rongyuan_f7`）、**Redragon 红龙 / Compx**（`compx_08`），并提供支持 `sum8`/`xor8` 校验的零代码通用帧驱动 `generic_frame`。

想为自己的外设添加支持？查看 **[docs/ADDING_DEVICES.zh-CN.md](docs/ADDING_DEVICES.zh-CN.md)**（[English](docs/ADDING_DEVICES.md)）——大多数设备**只需写十几行 TOML，零 Rust 代码**；也可以直接让你的 AI Coding Agent 按照 **[docs/AGENT_DEVICE_GUIDE.zh-CN.md](docs/AGENT_DEVICE_GUIDE.zh-CN.md)**（[English](docs/AGENT_DEVICE_GUIDE.md)）在本机安全探测并提 PR。

## 快速开始

1. 从 [Releases](https://github.com/moeyui1/wireless-battery-monitor/releases) 下载 `wireless-battery-monitor.exe`（或按下方从源码构建）。
2. 双击运行即可驻留托盘（无控制台黑窗）。
3. **左键**点击任务栏胶囊（或托盘图标）打开/收起毛玻璃弹出层；**右键**可切换 **显示模式（任务栏胶囊：托盘左侧 / 任务栏最左，或系统托盘图标）**、**设备排序（按类型 / 低电量优先）**、刷新间隔（1 / 2 / 5 / 10 分钟）、语言（跟随系统 / English / 简体中文）、重新加载设备配置、检查更新、监控蓝牙设备开关、全屏暂停轮询、打开面板时检查更新、低电量提醒（15% / 10%）与开机自启。

### 命令行与诊断模式

```powershell
# 读取一次当前所有 2.4G 与已连接蓝牙设备电量
.\wireless-battery-monitor.exe --once | Out-Host

# 输出 JSON（方便接入其他脚本或桌面组件）
.\wireless-battery-monitor.exe --once --json | Out-Host

# 只读扫描本机所有 HID 接口（适配新设备或提 Issue 时使用）
.\wireless-battery-monitor.exe --scan | Out-Host

# 校验内置及本地 devices.local.toml 配置语法与参数
.\wireless-battery-monitor.exe --validate | Out-Host

# 检查 GitHub Releases 是否有新版本
.\wireless-battery-monitor.exe --check-update | Out-Host

# 输出原始收发帧用于协议调试
.\wireless-battery-monitor.exe --once --debug | Out-Host
```

## 从源码构建

支持 `x86_64-pc-windows-msvc` 与 `x86_64-pc-windows-gnu`：

```powershell
cargo test
cargo run -- --validate
cargo build --release
# 产出位于 target\release\wireless-battery-monitor.exe
```

## 架构概览

```text
build.rs                构建期自动扫描并打包 devices/*.toml
devices/                按品牌整理的声明式 TOML 设备定义
src/
  model.rs              核心数据结构（DeviceSnapshot, BatteryReading, ChargeState）
  registry.rs           TOML 加载、本地热加载覆盖、参数校验与严格 HID 接口匹配
  bluetooth.rs          原生 Windows SetupAPI 蓝牙 PnP 电量读取
  hid/                  可单测的 HidTransport 抽象 + Win32 OVERLAPPED 异步读写与跨进程设备锁
  protocols/            协议族驱动（razer90, mchose_qhw, logitech_hidpp, generic_frame）
  monitor.rs            路径缓存轮询引擎、休眠电量记忆、低电提醒去重
  ui/                   Win32 多柱托盘图标、DWM Acrylic + 32 位预乘 Alpha GDI+ 弹出层
```

## 参与贡献

非常欢迎提交新设备配置、协议驱动或真机验证反馈：
- 添加新设备指南：**[docs/ADDING_DEVICES.zh-CN.md](docs/ADDING_DEVICES.zh-CN.md)**
- 用 AI Coding Agent（Codex / Claude Code / Cursor / Copilot 等）本机适配新设备并提 PR：**[docs/AGENT_DEVICE_GUIDE.zh-CN.md](docs/AGENT_DEVICE_GUIDE.zh-CN.md)**
- 开发与 PR 规范：**[CONTRIBUTING.md](CONTRIBUTING.md)**
- 不会抓包或想请求适配？可以直接提交 [新设备适配申请](https://github.com/moeyui1/wireless-battery-monitor/issues/new?template=device_request.yml) 并附上 `--scan` 输出。

## 常见问题（FAQ）

**Q：装在远程桌面（RDP / Parsec / Moonlight / ToDesk）或虚拟机里能读到本机的无线设备电量吗？**
不能。远程桌面只转发虚拟键鼠输入事件，不会把本地电脑的 2.4G 接收器厂商 HID 接口或蓝牙 PnP 电量属性暴露给远端系统。请将本工具安装在**物理插着 2.4G 接收器或直连蓝牙外设的那台本地主机**上使用。

**Q：下载 `.exe` 时为什么 Windows SmartScreen 或 Defender 可能会拦截提示？**
开源单文件目前尚未购买商业代码签名证书，新版本哈希缺乏微软信誉容易触发提示。所有 Release 均由本仓库 GitHub Actions（`.github/workflows/release.yml`）从公开源码透明构建并附带 `SHA256SUMS.txt`；你也可以随时使用 `cargo build --release` 自行编译。

**Q：为什么某台 2.4G 或蓝牙设备没有显示，或显示「休眠或关机」？**
- 2.4G 外设进入深度休眠或关机后接收器不会返回实时电量；连续 15 分钟无响应会自动从胶囊和主面板隐藏，唤醒后（动一下鼠标/按一下键盘，点开面板或手动刷新）自动重新出现（可在 `config.toml` 中通过 `sleep_hide_after_secs` 调整秒数，设为 `0` 关闭）。
- 蓝牙外设仅在当前已连接、且 Windows「设置 → 蓝牙和其他设备」本身能显示电量时自动出现。
- 若你的 2.4G 型号尚未内置，请运行 `.\wireless-battery-monitor.exe --scan | Out-Host` 并参考 [docs/ADDING_DEVICES.zh-CN.md](docs/ADDING_DEVICES.zh-CN.md) 适配。

## 致谢与灵感

灵感源自 [yszyszysz233/2.4G-battery-viewer](https://github.com/yszyszysz233/2.4G-battery-viewer)，并参考了 OpenRazer、HID++ 2.0 等开源外设协议资料。

## 开源协议

[MIT](LICENSE)

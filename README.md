# HidBat — Windows 2.4G / HID 无线外设电量监控

轻量、零外部运行时的 Windows 10/11 无线外设电量监控工具。采用 **单一托盘图标 + 现代 Win11 弹出卡片 + 低电主动通知**，设备增加到 2~5 台依然保持任务栏干净整洁。

## 特性

- **单托盘图标，不占任务栏**：用紧凑的多柱电量条在一个图标位同时呈现多台设备健康度，悬停 Tooltip 直接查看明细，左键打开原生圆角弹出卡片。
- **极致轻量，零外部依赖**：纯 Rust + Win32 / DWM / GDI+ 实现，不引入 WebView2 / Electron / .NET / Python。单文件 Release 仅约 **650 KB**，常驻私有内存约 **2 MB**，空闲 CPU 接近 **0%**。
- **原生 Win11 毛玻璃体验**：采用系统级 DWM Acrylic（`DWMSBT_TRANSIENTWINDOW` + 32 位预乘 Alpha 半透明 Fluent 卡片），自动跟随系统任务栏深浅色与系统强调色、支持 Per-Monitor DPI v2 高分屏、热插拔接收器自动感知（`WM_DEVICECHANGE`）与单实例保护。
- **易扩展开源架构**：
  - 内置 `devices/*.toml` 声明式设备清单（编译打包进单 exe），并支持通过同目录 `devices.local.toml` 或 `%APPDATA%\hidbat\devices.toml` **免编译热加载新设备**。
  - 协议族与 UI 完全解耦，支持按协议族复用（`razer90`、`mchose_qhw`）以及零代码配置的通用帧驱动（`generic_frame`）。
- **安全与隐私**：完全离线，无联网、无遥测、默认不写日志文件；仅对精确匹配的接口发送只读电量查询，不触碰灯效、DPI、键位或固件。

## 已支持设备

| 设备 | 类型 | VID:PID | 协议族 | 验证状态 |
|---|---|---|---|---|
| Razer Basilisk V3 Pro (2.4G) | 鼠标 | `1532:00AB` | `razer90` | 真机已验证（兼容雷云后台并发） |
| MCHOSE G87 V3 (2.4G) | 键盘 | `3837:1015` | `mchose_qhw` | 真机已验证 |
| Razer Basilisk V3 Pro (Wired) / Viper V2 Pro / DeathAdder V3 Pro | 鼠标 | `1532:00AA` / `00A6` / `00B7` | `razer90` | 同协议族 TOML 定义 |
| MCHOSE K87 V3 / G98 V3 (2.4G) | 键盘 | `3837:1015` | `mchose_qhw` | 同协议族 TOML 定义 |
| Logitech LIGHTSPEED (`C547` / `C53F` / `C539`) | 鼠标 | `046D:C547` 等 | `logitech_hidpp` | HID++ 2.0 协议族 + 模拟报文单测 |
| MCHOSE X9 (2.4G) | 耳机 | `3837:6045` | `generic_frame` | 零代码 TOML 定义 + 模拟报文单测 |

想为你的外设添加支持？查看 [docs/ADDING_DEVICES.md](docs/ADDING_DEVICES.md)。

## 使用方式

直接双击 `hidbat.exe` 即可驻留托盘（无控制台黑窗）：

- **左键点击托盘图标**：打开 / 收起电量弹出卡片（点击卡片外区域或按 `Esc` 自动收起）。
- **鼠标悬停托盘图标**：直接查看所有设备电量摘要。
- **右键点击托盘图标**：立即刷新、重新加载设备配置、切换刷新间隔（1 / 2 / 5 / 10 分钟，默认 5 分钟）、全屏时暂停轮询（默认开启）、低电量提醒开关、开机自启、退出。

### 命令行诊断模式

```powershell
# 读取一次当前已适配设备电量
.\hidbat.exe --once | Out-Host

# 输出 JSON（便于接入其他脚本/小组件）
.\hidbat.exe --once --json | Out-Host

# 只读扫描本机所有 HID 接口（适配新设备或提 Issue 时使用）
.\hidbat.exe --scan | Out-Host

# 校验内置及本地自定义 devices.local.toml 配置语法与参数
.\hidbat.exe --validate | Out-Host

# 打印原始收发帧用于协议调试
.\hidbat.exe --once --debug | Out-Host
```

## 从源码构建

支持 `x86_64-pc-windows-msvc` 与 `x86_64-pc-windows-gnu`：

```powershell
cargo test
cargo build --release
# 产出位于 target\release\hidbat.exe
```

## 架构概览

```text
devices/            内置声明式设备表（razer.toml, mchose.toml）
src/
  model.rs          核心数据结构（DeviceSnapshot, BatteryReading）
  registry.rs       TOML 设备表加载、本地热加载覆盖、严格 HID 接口匹配
  hid/              HidTransport 抽象 + Win32 OVERLAPPED 异步读写与跨进程设备锁
  protocols/        协议驱动（razer90, mchose_qhw, generic_frame）+ 模拟单测
  monitor.rs        轮询引擎、休眠上次电量缓存、低电提醒去重
  ui/               Win32 隐藏消息窗、GDI+ 渲染、多柱托盘图标、Win11 圆角弹出层
```

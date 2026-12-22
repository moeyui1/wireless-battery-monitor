# Changelog / 更新日志

All notable changes to `wireless-battery-monitor` are documented in this file.

## [v0.3.8] - 2026-12-22

### 中文
- **修复点击 Windows 开始徽标 / 任务栏时胶囊消失**：修复 Win11 跨 Z-Band（如 `band=16 ForegroundStaging`）导致 `SetWindowPos(pill, prev_wnd)` 静默失效、胶囊被永久压在 `Shell_TrayWnd` 下的问题；先校验胶囊是否仍在任务栏上方，跨 band 失效时安全回退到 `HWND_TOPMOST`（同时严格保留 `#32768` 右键菜单防遮挡），并新增 120ms 前台切换补齐与轻量级看门狗自愈。
- **开机自启静默常驻胶囊**：为启动文件夹 `.lnk` 快捷方式自动附加 `--autostart` 参数，即使存在新旧重复启动项也不会触发单实例唤醒广播弹出主界面，确保开机后静默常驻任务栏胶囊。

### English
- **Fix taskbar capsule disappearing when clicking the Windows Start button / taskbar**: Fixed a Windows 11 cross-Z-band issue where `GetWindow(Shell_TrayWnd, GW_HWNDPREV)` returned a higher-band system window (`band=16 ForegroundStaging`), causing `SetWindowPos` to leave the capsule buried behind the taskbar. Now verifies whether the capsule is actually above `Shell_TrayWnd`, safely falls back to `HWND_TOPMOST` while still keeping `#32768` popup menus unobstructed, and adds a 120ms foreground follow-up plus lightweight visibility watchdog.
- **Silent resident autostart**: Attach `--autostart` to the Startup Folder `.lnk` shortcut and suppress `WbmActivateFlyout` broadcasts on duplicate `--autostart` launches so booting always starts silently in the taskbar capsule instead of popping open the flyout panel.

## [v0.3.7] - 2026-12-17

### 中文
- **右键菜单新增「反馈不支持的设备...」一键入口**：点击后自动在后台执行只读 HID 扫描、将完整 `--scan` 输出复制到剪贴板、在默认浏览器打开 GitHub 新设备适配申请表（扫描输出较短时自动预填进表单，过长时弹出气泡提示直接 `Ctrl+V` 粘贴），零命令行门槛即可提交新设备适配请求；同时更新空状态卡片提示文案。
- **明确记录硬件限制不支持的设备**：在中英文 `docs/SUPPORTED_DEVICES*.md` 新增「已知受硬件限制不支持的设备」章节，明确标注微软 Sculpt Ergonomic 大馒头（`045E:07A5`）因接收器与官方驱动均未暴露电量百分比而暂不支持。

### English
- **Add one-click "Request Device Support..." entry in right-click menu**: Automatically runs the read-only HID scan in memory, copies the full `--scan` report to the clipboard, opens the GitHub Device Support Request form in the default browser (prefilling the `--scan` box when URL length allows, with a toast hint to press `Ctrl+V` otherwise), and updates the empty-state flyout hint accordingly.
- **Document known hardware-limited unsupported devices**: Added an explicit "Known Unsupported Devices (Hardware Limitations)" section in both `docs/SUPPORTED_DEVICES.md` and `docs/SUPPORTED_DEVICES.zh-CN.md` listing Microsoft Sculpt Ergonomic (`045E:07A5`).

## [v0.3.6] - 2026-12-16

### 中文
- **通用三模（2.4G / 有线 / 蓝牙）按硬件 VID/PID 合并去重**：`bluetooth.rs` 自动从 Windows 蓝牙 PnP 实例 ID（`VID&..._PID&...`）提取 BLE/BT 设备的真实厂商 VID 与 PID；设备表新增可选 `bluetooth_pids`（及 `bluetooth_vendor_id`）字段，可将通用蓝牙广播名（如 `BT5.0 Mouse`）与 2.4G/有线绑定到同一逻辑设备并统一显示规范型号名称，切换模式时不再多出重复设备。
- **修复 Compx `compx_08` 2.4G 接收器误报缓存旧电量**：在查询 `0x04` 电量前先发送只读 `0x03` 在线状态检测；当鼠标切到蓝牙或关机脱离接收器时准确上报休眠，不再持续返回接收器内存里残留的旧百分比。
- **红龙 Redragon G62 三模真机打通**：为 `Redragon G62` 绑定 BLE PID `25A7:FA6C`，2.4G（`25A7:FA7C`）、蓝牙（`25A7:FA6C`）与有线（`25A7:FA7B`）统一合并为单条 `Redragon G62`。

### English
- **Tri-mode (2.4G / Wired / Bluetooth) hardware VID/PID deduplication**: `bluetooth.rs` now parses vendor/product IDs (`VID&..._PID&...`) from Windows Bluetooth PnP instance IDs, and `devices/*.toml` supports optional `bluetooth_pids` (and `bluetooth_vendor_id`) to bind generic Bluetooth names (such as `BT5.0 Mouse`) to the same logical device group and canonical model name, preventing duplicate cards when switching modes.
- **Fix stale cached readings on Compx `compx_08` 2.4G receivers**: Query read-only `0x03` online status before `0x04` battery so switching the mouse to Bluetooth or turning it off accurately reports sleeping instead of repeating the dongle's cached percentage.
- **Redragon G62 tri-mode merge (Hardware Verified)**: Bound BLE PID `25A7:FA6C` to `redragon-g62` so 2.4G (`25A7:FA7C`), Bluetooth (`25A7:FA6C`), and wired (`25A7:FA7B`) seamlessly display as a single `Redragon G62` entry.

## [v0.3.5] - 2026-12-16

### 中文
- **新增红龙 Redragon G62 无线鼠标支持（真机已验证）**：新增通用只读 `compx_08` 协议驱动（支持 Compx/Areson 17 字节 `0x08/0x04` 跨集合 Feature + Input 查询与 `0x55` 字节和校验，兼容百分比与十档制两种刻度，支持双模 `group` 自动合并），内置 `Redragon G62`（2.4G `25A7:FA7C` 真机已验证 + 有线 `25A7:FA7B` 自动合并）。
- **新增中英文 AI Agent 新设备适配与提 PR 指南**：新增 `docs/AGENT_DEVICE_GUIDE.zh-CN.md` 与 `docs/AGENT_DEVICE_GUIDE.md`，提供开箱即用提示词、只读硬件安全红线、未知设备探测流程与 PowerShell 提 PR 模板，方便社区用户直接让自己的 Coding Agent 在本机适配新外设。

### English
- **Add Redragon G62 wireless mouse support (Hardware Verified)**: Added reusable read-only `compx_08` driver for 17-byte Compx/Areson `0x08/0x04` peripherals (cross-collection Feature + Input support, `0x55` sum checksum validation, `percent` & `tens` scales, dual-mode `group` deduplication) and built-in `Redragon G62` (`25A7:FA7C` hardware-verified + `25A7:FA7B` wired merge).
- **Add bilingual AI Agent device adaptation & PR playbook**: Added `docs/AGENT_DEVICE_GUIDE.md` and `docs/AGENT_DEVICE_GUIDE.zh-CN.md` with copy-paste prompts, read-only hardware safety rules, unknown-device discovery steps, and a PowerShell PR template.

## [v0.3.4] - 2026-12-15

### 中文
- **修复任务栏胶囊遮挡右键菜单（#1）**：胶囊 Z-order 改为精准插入在 `Shell_TrayWnd` 正上方（`GW_HWNDPREV`），不再无条件抢占 `HWND_TOPMOST` 盖住本应用或系统任务栏右键菜单；右键胶囊弹出的菜单也改为对齐胶囊顶部展开。
- **修复空设备提示截断并新增 `--scan` 一键复制（#1）**：为 GDI+ 新增自动换行绘制，空状态卡片完整展示 PowerShell / 终端运行指引及 `.\wireless-battery-monitor.exe --scan | Out-Host` 命令框，支持点击一键复制到剪贴板。
- **新增罗技 Unifying / Bolt / Nano 多槽位支持（#2）**：升级 `logitech_hidpp` 驱动支持 `046D:C52B`（Unifying，覆盖 M590 等）、`046D:C548`（Logi Bolt）与 `046D:C534`/`C52F`（Nano）接收器的 1~6 槽位动态探测、自动读取真实设备名称与类别（`0x0005`）、`unit_id` 去重（`0x0003`）、Short 集合快速错误识别与 HID++ 1.0 兼容。
- **新增 ROYUAN / ROYALAXE R108 协议支持（#2）**：新增只读 `rongyuan_f7` 协议驱动（65 字节 Feature Report `0xF7` 状态查询 + 有线 `0x82` 回退）并内置 `ROYALAXE R108`（`3151:4007`）配置。

### English
- **Fix taskbar capsule covering right-click menus (#1)**: Position the capsule immediately above `Shell_TrayWnd` using `GW_HWNDPREV` instead of unconditionally promoting it to `HWND_TOPMOST`, preventing it from occluding app or Windows taskbar context menus; anchor capsule right-click menus cleanly to the top edge of the capsule.
- **Fix truncated empty-state hint & add one-click `--scan` copy (#1)**: Added multi-line word-wrapped GDI+ text rendering so the empty-state card clearly explains how to run `.\wireless-battery-monitor.exe --scan | Out-Host` in PowerShell/Terminal, with a clickable command box that copies directly to the clipboard.
- **Add Logitech Unifying / Bolt / Nano multi-slot receiver support (#2)**: Extended `logitech_hidpp` with 1–6 slot probing for `046D:C52B` (Unifying, including M590), `046D:C548` (Logi Bolt), and `046D:C534`/`C52F` (Nano), including automatic `0x0005` name/kind discovery, `0x0003` unit-ID deduplication, sibling Short (`U=0x0001`) fast error handling, and HID++ 1.0 fallback.
- **Add ROYUAN / ROYALAXE R108 support (#2)**: Added read-only `rongyuan_f7` driver (65-byte Feature Report `0xF7` status query with wired `0x82` fallback) and built-in `ROYALAXE R108` (`3151:4007`) catalog entry.

## [v0.3.3] - 2026-12-14

### 中文
- **多模设备有线 / 无线自动合并去重**：在设备配置（`devices/*.toml`）新增可选 `group` 字段，将同一物理设备的多个 HID 连接方式（如 2.4G 接收器与 USB 有线充电口）合并为单条设备记录，自动优先展示在线/充电态读数，并在切换有线与无线时无缝保留历史电量记忆与低电提醒状态。
- **修复雷蛇巴塞利斯蛇 V3 专业版有线充电重复显示**：为 `Razer Basilisk V3 Pro` 的无线（`1532:00AB`）与有线（`1532:00AA`）配置绑定同一分组并统一名称，插线充电时不再出现两条鼠标记录，直接原地切换为充电状态。
- **三模 2.4G / 蓝牙同名防重**：当某台外设已切换至蓝牙在线且 2.4G 接收器仍插在电脑上休眠时，自动隐藏重复的休眠 2.4G 条目。

### English
- **Multi-mode wired / wireless device deduplication**: Added an optional `group` field in `devices/*.toml` to merge multiple HID transports of the same physical peripheral (such as a 2.4G receiver and USB-C wired charging port) into a single logical device, prioritizing active/charging readings while preserving cached last-good battery and alert state seamlessly across handoffs.
- **Fix duplicate Razer Basilisk V3 Pro while charging wired**: Grouped `Razer Basilisk V3 Pro` wireless (`1532:00AB`) and wired (`1532:00AA`) entries under one logical device so plugging in the charging cable updates the existing card in place instead of showing a second mouse.
- **Tri-mode 2.4G / Bluetooth deduplication**: Automatically suppress a sleeping 2.4G entry when a live Bluetooth device with the same category and name is currently active.

## [v0.3.2] - 2026-12-14

### 中文
- **2.4G 休眠超时自动隐藏**：连续 15 分钟无响应（且至少经历 2 次轮询，防止系统休眠刚唤醒时误隐）的 2.4G 外设将自动从任务栏胶囊与主面板隐藏；设备唤醒恢复在线后立即重新显示。可在 `config.toml` 中通过 `sleep_hide_after_secs` 自定义秒数（设为 `0` 关闭）；`--once` 命令行诊断仍显示全部已匹配接收器。
- **设备移除状态清理**：拔出 2.4G 接收器或断开蓝牙连接后，自动清理该设备的历史电量记忆、无响应状态与低电提醒记录。
- **修复热插拔与全屏恢复重扫边界**：轮询进行中或全屏暂停期间触发的设备插拔不再丢失重扫；退出全屏以及系统休眠唤醒（`WM_POWERBROADCAST`）时自动补扫。
- **打开主面板自动刷新过期状态**：点开主面板若距上次轮询超过 30 秒，会自动在后台重扫一次，减少蓝牙断开残留并让刚唤醒的 2.4G 外设及时出现。
- **文档完善**：补充中英文 FAQ（涵盖远程桌面支持边界、无签名拦截说明与休眠自动隐藏机制），并新增 `CHANGELOG.md` 与 GitHub Release 自动发布日志提取。

### English
- **Auto-hide long-sleeping 2.4G devices**: 2.4G peripherals that stay unresponsive for 15 minutes (and at least 2 consecutive polls, avoiding false hiding immediately after PC wake) are automatically hidden from both the taskbar capsule and flyout, and reappear as soon as awakened. Configurable via `sleep_hide_after_secs` in `config.toml` (`0` to disable); `--once` still reports all matched receivers for diagnostics.
- **State cleanup on device removal**: Unplugging a 2.4G receiver or disconnecting a Bluetooth device now prunes its cached last-good battery reading, unresponsive counter, and low-battery alert tier.
- **Fix hotplug & fullscreen rescan gaps**: Queue pending rescans when a poll is already in flight, preserve rescan requests across fullscreen pause, catch up immediately when leaving fullscreen, and trigger a debounced rescan on Windows sleep/resume (`WM_POWERBROADCAST`).
- **Stale refresh on flyout open**: Opening the flyout triggers a background rescan if the last poll was more than 30 seconds ago, clearing disconnected Bluetooth devices and picking up newly woken 2.4G peripherals right away.
- **Documentation & Release automation**: Add bilingual FAQ (Remote Desktop scope, unsigned binary SmartScreen/Defender notes, sleep troubleshooting) and add `CHANGELOG.md` with automated GitHub Release notes extraction.

## [v0.3.1] - 2026-12-14

### 中文
- **新应用图标与 PE 元数据内嵌**：重绘竖向无线电池 + 闪电图标，并以纯 Rust 方式在 `.exe` 中内嵌应用图标、`VS_VERSION_INFO` 与应用程序清单。
- **降低安全软件误报风险**：开机自启改用系统启动文件夹 `.lnk` 快捷方式（移除注册表写入导入），放宽 Release 符号裁剪策略。
- **低电提醒阈值调整**：默认低电量提醒及红条警示阈值由 `20%` 下调至 `15%`。
- **无设备状态展示**：无已连接设备时在胶囊和主面板标题显示「无设备 / No devices」。

### English
- **New app icon & embedded PE metadata**: Redesigned vertical three-color wireless battery + lightning bolt icon and embedded icon, `VS_VERSION_INFO`, and app manifest directly into the Windows executable.
- **Reduce antivirus false positives**: Switched autostart to a Startup Folder `.lnk` shortcut via COM (removing registry-write imports) and relaxed release binary stripping.
- **Lower low-battery threshold**: Lowered default low-battery alert and red warning bar threshold from `20%` to `15%`.
- **Empty state label**: Show localized `No devices` / `无设备` in both the capsule and flyout header when no devices are active.

## [v0.3.0] - 2026-12-14

### 中文
- **任务栏电量胶囊（默认模式）**：新增原生 Win32 分层窗口任务栏胶囊，与托盘图标模式互斥；支持「托盘左侧 / 任务栏最左」两种位置预设、自适应 1~6 台设备单/双列布局、禁用手动误拖，并增强 Win10/11 DPI、自动隐藏与竖向任务栏兼容性。
- **设备排序可配置**：支持按类别默认排序（鼠标 → 键盘 → 耳机 → 手柄 → 其他）或按低电量优先排序。
- **界面精简**：常规在线不显示冗余状态字样，仅充电时显示「充电中」并在电量条末端绘制闪电图标；移除在线计数与单卡片时间戳，仅在标题显示 `>= 1 分钟` 的数据距今时长。

### English
- **Taskbar Battery Capsule (default mode)**: Added a layered Win32 taskbar battery capsule mutually exclusive with Tray Icon mode, supporting `TrayLeft` and `TaskbarLeft` anchor presets, adaptive 1–6 device layout, locked position (no accidental drag), and hardened Win10/11 DPI, auto-hide, and vertical taskbar fallback handling.
- **Configurable device sorting**: Default category order (`Mouse → Keyboard → Headset → Gamepad → Other`) with toggleable `LowestBattery` sort mode.
- **Minimal UI polish**: Hide redundant online text, show charging label + end-of-bar lightning bolt only while charging, remove online count badge & per-card timestamps, and display stale age (`>= 1 min`) in the header.

## [v0.2.0] - 2026-12-13

### 中文
- **中英文双语界面**：支持自动跟随系统语言、English 与简体中文实时切换。
- **打开面板自动检查更新**：点开主面板时通过系统 WinHTTP 轻量检查 GitHub Releases，支持手动确认、SHA-256 校验与原地安全替换升级。

### English
- **Bilingual UI**: Added live switching between `Auto`, `English`, and `简体中文`.
- **On-open update check**: Lightweight WinHTTP GitHub Releases check when opening the flyout, with manual confirmation, SHA-256 verification, and atomic in-place `.exe` replacement.

## [v0.1.0] - 2026-12-13

### 中文
- **首个开源版本**：轻量纯 Rust Windows 2.4G HID（`razer90`、`mchose_qhw`、`logitech_hidpp`、`generic_frame`）与只读 Windows 蓝牙 PnP 电量监控。
- **原生 Win11 Acrylic 界面**：单托盘多设备电量图标 + 跟随 Windows 主题色与深浅色实时同步的毛玻璃弹出面板。
- **声明式设备目录与低占用优化**：`devices/*.toml` 自动编译内嵌与本地热重载、HID 路径缓存、工作线程 EcoQoS、全屏暂停轮询与 5 分钟默认轮询间隔。

### English
- **Initial release**: Lightweight zero-runtime-dependency Rust battery monitor for Windows 2.4G HID peripherals (`razer90`, `mchose_qhw`, `logitech_hidpp`, `generic_frame`) and read-only Windows Bluetooth PnP battery levels.
- **Native Win11 Acrylic UI**: Multi-bar tray icon and Fluent translucent flyout synced live with Windows light/dark theme and AccentPalette.
- **Declarative device registry & efficiency**: Embedded `devices/*.toml` catalog with local live reload, cached HID paths, EcoQoS worker thread, fullscreen poll pause, and 5-minute default poll interval.

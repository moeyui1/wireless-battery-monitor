# 已支持设备清单

<p>
  <a href="SUPPORTED_DEVICES.md">English</a> | <strong>简体中文</strong>
</p>

本文档列出 **Wireless Battery Monitor** 当前支持的 **Windows 蓝牙设备** 与 **2.4G 无线 HID 外设**。

### 验证状态说明

- ✅ **真机已验证**：已在实际硬件上完成电量读取、校验与休眠处理验证。
- 🧪 **协议已验证 / 欢迎真机反馈**：复用已验证协议族或已通过真实抓包模拟单测，欢迎拥有该型号的用户实测反馈后升级为 ✅。

---

## 一、蓝牙外设（免配置通用支持）

Windows 10/11 原生会读取标准 **BLE GATT Battery Service（`0x180F`）** 外设及 **蓝牙经典 HFP 耳机** 的电量，并写入系统 PnP 属性 `{104EA319-6EE2-4701-BD47-8DDBF425BBE5}, 2`。本工具直接只读获取该属性，不向蓝牙设备发额外数据包。

| 类型 | 常见示例 | 协议 | 支持能力 | 状态 |
|---|---|---|---|---|
| 蓝牙耳机（HFP） | Sony WH/WF 系列、Bose、OPPO Enco、小米耳机等 | `bluetooth_pnp` | 百分比电量、在线/断连自动过滤 | ✅ 内置通用 |
| 低功耗蓝牙鼠标 / 键盘 | Keychron、罗技 MX/Pebble（蓝牙模式）、Surface 外设等 | `bluetooth_pnp` | 百分比电量、在线/断连自动过滤 | ✅ 内置通用 |
| 蓝牙手柄 | Xbox 无线手柄、DualSense（系统已上报时） | `bluetooth_pnp` | 百分比电量、在线/断连自动过滤 | ✅ 内置通用 |

> **说明**：只要在 Windows「设置 → 蓝牙和其他设备」里能看到电量的蓝牙外设，连接后通常都会自动出现（可在托盘右键菜单开关 **「监控蓝牙设备」**）。少数私有协议（如 AirPods 左耳/右耳/充电盒分体电量）Windows 原生 PnP 未暴露，暂无法通过此通道读取。

---

## 二、2.4G 无线 HID 外设

### Razer 雷蛇（`devices/razer.toml`）

| 型号 | 类型 | VID:PID | 接口匹配条件 | 协议族 | 支持能力 | 状态 |
|---|---|---|---|---|---|---|
| Razer Basilisk V3 Pro（2.4G） | 鼠标 | `1532:00AB` | `UP=0x0001 U=0x0002 feat=91` | `razer90` | 电量、充电、休眠、兼容雷云并发 | ✅ 真机已验证 |
| Razer Basilisk V3 Pro（有线） | 鼠标 | `1532:00AA` | `UP=0x0001 U=0x0002 feat=91` | `razer90` | 电量、充电、与 2.4G 自动合并去重 | ✅ 真机已验证 |
| Razer Viper V2 Pro（2.4G） | 鼠标 | `1532:00A6` | `UP=0x0001 U=0x0002 feat=91` | `razer90` | 电量、充电、休眠 | 🧪 协议已验证 |
| Razer DeathAdder V3 Pro（2.4G） | 鼠标 | `1532:00B7` | `UP=0x0001 U=0x0002 feat=91` | `razer90` | 电量、充电、休眠 | 🧪 协议已验证 |

### MCHOSE 迈从（`devices/mchose.toml`）

| 型号 | 类型 | VID:PID | 接口匹配条件 | 协议族 | 支持能力 | 状态 |
|---|---|---|---|---|---|---|
| MCHOSE G87 V3（2.4G） | 键盘 | `3837:1015` | `UP=0xFF80 U=0x0001 in=64 out=64`, `"G87 V3"` | `mchose_qhw` | 电量、充电/充满、休眠、XOR 校验 | ✅ 真机已验证 |
| MCHOSE K87 V3（2.4G） | 键盘 | `3837:1015` | `UP=0xFF80 U=0x0001 in=64 out=64`, `"K87 V3"` | `mchose_qhw` | 电量、充电/充满、休眠、XOR 校验 | 🧪 协议已验证 |
| MCHOSE G98 V3（2.4G） | 键盘 | `3837:1015` | `UP=0xFF80 U=0x0001 in=64 out=64`, `"G98 V3"` | `mchose_qhw` | 电量、充电/充满、休眠、XOR 校验 | 🧪 协议已验证 |
| MCHOSE X9（2.4G） | 耳机 | `3837:6045` | `UP=0xFF90 U=0x0001 in=64 out=64`, `"MCHOSE X9"` | `generic_frame` | 电量、充电/充满、休眠 | 🧪 协议已验证 |

### Logitech 罗技 LIGHTSPEED / Unifying / Bolt / Nano（`devices/logitech.toml`）

| 型号 | 类型 | VID:PID | 接口匹配条件 | 协议族 | 支持能力 | 状态 |
|---|---|---|---|---|---|---|
| Logitech LIGHTSPEED（`C547`，如 GPW2 / Superlight） | 鼠标 | `046D:C547` | `UP=0xFF00 U=0x0002 in=20 out=20` | `logitech_hidpp` | HID++ 2.0（`0x1004`/`0x1000`/`0x1001`）、充电、休眠 | 🧪 协议已验证 |
| Logitech G304 / G305（`C53F`） | 鼠标 | `046D:C53F` | `UP=0xFF00 U=0x0002 in=20 out=20` | `logitech_hidpp` | HID++ 2.0 电压换算（碱性 5 号电池曲线）、休眠 | 🧪 协议已验证 |
| Logitech G Pro Wireless（`C539`） | 鼠标 | `046D:C539` | `UP=0xFF00 U=0x0002 in=20 out=20` | `logitech_hidpp` | HID++ 2.0（`0x1004`/`0x1000`/`0x1001`）、充电、休眠 | 🧪 协议已验证 |
| Logitech Unifying 优联接收器（`C52B`，如 M590 / MX 系列） | 自动识别（鼠标/键盘） | `046D:C52B` | `UP=0xFF00 U=0x0002 in=20 out=20`（配合 Short `U=0x0001`） | `logitech_hidpp` | 1~6 多槽位自动探测、真实名称/类型（`0x0005`）、HID++ 2.0 & 1.0 | 🧪 协议已验证 |
| Logi Bolt 接收器（`C548`） | 自动识别（鼠标/键盘） | `046D:C548` | `UP=0xFF00 U=0x0002 in=20 out=20`（配合 Short `U=0x0001`） | `logitech_hidpp` | 1~6 多槽位自动探测、真实名称/类型（`0x0005`）、HID++ 2.0 | 🧪 协议已验证 |
| Logitech Nano 接收器（`C534` / `C52F`） | 自动识别（鼠标/键盘） | `046D:C534`、`046D:C52F` | `UP=0xFF00 U=0x0002 in=20 out=20`（配合 Short `U=0x0001`） | `logitech_hidpp` | 多槽位自动探测、真实名称/类型（`0x0005`）、HID++ 2.0 & 1.0 | 🧪 协议已验证 |

### ROYUAN / ROYALAXE 御斧（`devices/royuan.toml`）

| 型号 | 类型 | VID:PID | 接口匹配条件 | 协议族 | 支持能力 | 状态 |
|---|---|---|---|---|---|---|
| ROYALAXE R108（2.4G / 有线） | 键盘 | `3151:4007` | `UP=0xFFFF U=0x0002 feat=65`, `"ROYALAXE R108"` | `rongyuan_f7` | 电量、休眠（`0xF7` 接收器查询 + 有线 `0x82` 回退） | 🧪 协议已验证 |

### Redragon 红龙 / Compx（`devices/redragon.toml`）

| 型号 | 类型 | VID:PID | 接口匹配条件 | 协议族 | 支持能力 | 状态 |
|---|---|---|---|---|---|---|
| Redragon G62（2.4G / 蓝牙） | 鼠标 | `25A7:FA7C`（2.4G）、`25A7:FA6C`（BLE） | `UP=0xFF02 U=0x0002 feat=17`（配合 `UP=0xFF01 in=17`） | `compx_08` + `bluetooth_pnp` | 电量、充电、`0x03` 实时在线检测、三模自动合并去重 | ✅ 真机已验证 |
| Redragon G62（有线） | 鼠标 | `25A7:FA7B` | `UP=0xFF02 U=0x0002 feat=17`（配合 `UP=0xFF01 in=17`） | `compx_08` | 电量、充电、与 2.4G 自动合并去重 | 🧪 协议已验证 |

---

## 已知受硬件限制不支持的设备

以下无线外设已经过真机排查，因接收器硬件/固件未通过 USB HID 暴露可读的电量百分比数据，**明确不支持**：

| 型号 | VID:PID | 不支持原因 |
|---|---|---|
| 微软 Sculpt Ergonomic 鼠标 / 2.4 GHz Transceiver v9.0（大馒头） | `045E:07A5` | 微软官方软件（Mouse and Keyboard Center）与 Windows 系统属性（`System.Devices.BatteryLife`）均无任何电量显示；`MI_02 COL01` 的 `0x21` / `0x28` 报文仅包含无线连接状态位（`0x10`），不提供电量百分比。 |
| 飞智八爪鱼 4（Flydigi APEX 4，2.4G XInput 模式） | `045E:028E` | XInput 模式下接收器绑定到系统标准 Xbox 360 驱动（`xusb22.sys`），不暴露厂商 HID 通道（`UP=0xFFA0`），且系统 `XInputGetBatteryInformation` 仅返回写死的 `Wired / Full` 占位值；该模式下读取电量依赖飞智私有内核过滤驱动及常驻空间站后台服务。 |

---

## 列表里没有你的设备？

1. 先运行 `.\wireless-battery-monitor.exe --scan | Out-Host` 查看设备的 `VID:PID` 和 HID 接口信息。
2. 参考 **[ADDING_DEVICES.zh-CN.md](ADDING_DEVICES.zh-CN.md)** 添加十几行 TOML 配置，用 `devices.local.toml` 免编译在本地实测验证。
3. 也可以把 **[AGENT_DEVICE_GUIDE.zh-CN.md](AGENT_DEVICE_GUIDE.zh-CN.md)** 直接交给插着该设备电脑上的 AI Coding Agent（Codex / Claude Code / Cursor / Copilot 等），让它按只读安全规范完成适配、测试并引导提 PR。
4. 或者直接提交 [新设备适配申请](https://github.com/moeyui1/wireless-battery-monitor/issues/new?template=device_request.yml) 并贴上 `--scan` 输出；如果你真机实测通过了上面带 🧪 的型号，也欢迎提 PR 把状态更新为 ✅！

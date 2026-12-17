use crate::model::{ChargeState, DeviceKind, DeviceSnapshot, ReadStatus};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LanguagePref {
    #[default]
    Auto,
    En,
    Zh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    Zh,
}

impl Lang {
    pub fn resolve(pref: LanguagePref) -> Self {
        match pref {
            LanguagePref::En => Self::En,
            LanguagePref::Zh => Self::Zh,
            LanguagePref::Auto => detect_system_lang(),
        }
    }

    pub fn flyout_title(self) -> &'static str {
        match self {
            Self::Zh => "外设电量",
            Self::En => "Wireless Battery",
        }
    }

    pub fn refreshing(self) -> &'static str {
        match self {
            Self::Zh => "刷新中…",
            Self::En => "Refreshing…",
        }
    }

    pub fn no_devices_label(self) -> &'static str {
        match self {
            Self::Zh => "无设备",
            Self::En => "No devices",
        }
    }

    pub fn empty_title(self) -> &'static str {
        match self {
            Self::Zh => "未检测到已适配的无线外设",
            Self::En => "No supported wireless devices",
        }
    }

    pub fn empty_hint(self) -> &'static str {
        match self {
            Self::Zh => "可右键菜单一键「反馈不支持的设备」，或在终端运行以下命令查看 HID 并添加到 devices.local.toml：",
            Self::En => "Use right-click → Request Device Support, or run the command below in PowerShell to add via devices.local.toml:",
        }
    }

    pub fn empty_scan_command(self) -> &'static str {
        ".\\wireless-battery-monitor.exe --scan | Out-Host"
    }

    pub fn empty_copy_hint(self, copied: bool) -> &'static str {
        match (self, copied) {
            (Self::Zh, true) => "已复制命令，可直接在终端粘贴运行",
            (Self::Zh, false) => "点击上方命令复制",
            (Self::En, true) => "Copied — paste into PowerShell / Terminal",
            (Self::En, false) => "Click command to copy",
        }
    }

    pub fn start_at_login(self) -> &'static str {
        match self {
            Self::Zh => "开机自启",
            Self::En => "Start at login",
        }
    }

    pub fn format_interval(self, secs: u64) -> String {
        match self {
            Self::Zh => {
                if secs >= 60 && secs.is_multiple_of(60) {
                    format!("每 {} 分钟刷新", secs / 60)
                } else {
                    format!("每 {secs} 秒刷新")
                }
            }
            Self::En => {
                if secs >= 60 && secs.is_multiple_of(60) {
                    format!("Every {} min", secs / 60)
                } else {
                    format!("Every {secs}s")
                }
            }
        }
    }

    pub fn format_stale_age(self, now: u64, ts: u64) -> Option<String> {
        if ts == 0 || now <= ts {
            return None;
        }
        let diff = now - ts;
        if diff < 60 {
            return None;
        }
        Some(match self {
            Self::Zh => {
                if diff < 3600 {
                    format!("{} 分钟前", diff / 60)
                } else {
                    format!("{} 小时前", diff / 3600)
                }
            }
            Self::En => {
                if diff < 3600 {
                    format!("{}m ago", diff / 60)
                } else {
                    format!("{}h ago", diff / 3600)
                }
            }
        })
    }

    pub fn device_kind_label(self, kind: DeviceKind) -> &'static str {
        match (self, kind) {
            (Self::Zh, DeviceKind::Mouse) => "鼠标",
            (Self::Zh, DeviceKind::Keyboard) => "键盘",
            (Self::Zh, DeviceKind::Headset) => "耳机",
            (Self::Zh, DeviceKind::Gamepad) => "手柄",
            (Self::Zh, DeviceKind::Other) => "外设",
            (Self::En, DeviceKind::Mouse) => "Mouse",
            (Self::En, DeviceKind::Keyboard) => "Keyboard",
            (Self::En, DeviceKind::Headset) => "Headset",
            (Self::En, DeviceKind::Gamepad) => "Gamepad",
            (Self::En, DeviceKind::Other) => "Device",
        }
    }

    pub fn charge_label(self, charge: ChargeState) -> &'static str {
        match (self, charge) {
            (Self::Zh, ChargeState::Charging) => "充电中",
            (Self::En, ChargeState::Charging) => "Charging",
            _ => "",
        }
    }

    pub fn device_status_text(self, snap: &DeviceSnapshot) -> String {
        match &snap.reading.status {
            ReadStatus::Online => self.charge_label(snap.reading.charge).to_string(),
            ReadStatus::Sleeping => match (self, snap.last_good_percent) {
                (Self::Zh, Some(pct)) => format!("休眠中 · 上次 {pct}%"),
                (Self::Zh, None) => "休眠或关机".to_string(),
                (Self::En, Some(pct)) => format!("Sleeping · Last {pct}%"),
                (Self::En, None) => "Sleeping or off".to_string(),
            },
            ReadStatus::Disconnected => match self {
                Self::Zh => "未连接".to_string(),
                Self::En => "Disconnected".to_string(),
            },
            ReadStatus::Error(err) => match self {
                Self::Zh => format!("读取失败: {err}"),
                Self::En => format!("Read failed: {err}"),
            },
        }
    }

    pub fn tooltip_empty(self) -> &'static str {
        match self {
            Self::Zh => "外设电量监控\n未检测到已连接外设",
            Self::En => "Wireless Battery Monitor\nNo connected devices",
        }
    }

    pub fn tooltip_header(self) -> &'static str {
        match self {
            Self::Zh => "外设电量监控",
            Self::En => "Wireless Battery Monitor",
        }
    }

    pub fn tooltip_device_value(self, snap: &DeviceSnapshot) -> String {
        match (&snap.reading.status, snap.reading.percent) {
            (ReadStatus::Online, Some(pct)) => match (self, snap.reading.charge) {
                (Self::Zh, ChargeState::Charging) => format!("{pct}% 充电中"),
                (Self::En, ChargeState::Charging) => format!("{pct}% Charging"),
                _ => format!("{pct}%"),
            },
            (ReadStatus::Sleeping, _) => match (self, snap.last_good_percent) {
                (Self::Zh, Some(pct)) => format!("休眠({pct}%)"),
                (Self::Zh, None) => "休眠".to_string(),
                (Self::En, Some(pct)) => format!("Sleep({pct}%)"),
                (Self::En, None) => "Sleep".to_string(),
            },
            _ => match self {
                Self::Zh => "离线".to_string(),
                Self::En => "Offline".to_string(),
            },
        }
    }

    pub fn menu_open_panel(self) -> &'static str {
        match self {
            Self::Zh => "打开电量面板",
            Self::En => "Open Battery Panel",
        }
    }

    pub fn menu_refresh(self) -> &'static str {
        match self {
            Self::Zh => "立即刷新",
            Self::En => "Refresh Now",
        }
    }

    pub fn menu_reload_config(self) -> &'static str {
        match self {
            Self::Zh => "重新加载设备配置",
            Self::En => "Reload Device Config",
        }
    }

    pub fn menu_check_updates(self, available_tag: Option<&str>) -> String {
        match (self, available_tag) {
            (Self::Zh, Some(tag)) => format!("更新到 {tag}…"),
            (Self::Zh, None) => "检查更新".to_string(),
            (Self::En, Some(tag)) => format!("Update to {tag}…"),
            (Self::En, None) => "Check for Updates".to_string(),
        }
    }

    pub fn menu_interval(self) -> &'static str {
        match self {
            Self::Zh => "刷新间隔",
            Self::En => "Poll Interval",
        }
    }

    pub fn menu_interval_mins(self, mins: u64) -> String {
        match self {
            Self::Zh => format!("{mins} 分钟"),
            Self::En => format!("{mins} min"),
        }
    }

    pub fn menu_language(self) -> &'static str {
        match self {
            Self::Zh => "语言 / Language",
            Self::En => "Language / 语言",
        }
    }

    pub fn menu_lang_auto(self) -> &'static str {
        match self {
            Self::Zh => "跟随系统 (Auto)",
            Self::En => "Follow System (Auto)",
        }
    }

    pub fn menu_bluetooth(self) -> &'static str {
        match self {
            Self::Zh => "监控蓝牙设备",
            Self::En => "Monitor Bluetooth Devices",
        }
    }

    pub fn menu_display_mode(self) -> &'static str {
        match self {
            Self::Zh => "显示模式",
            Self::En => "Display Mode",
        }
    }

    pub fn menu_mode_capsule_tray(self) -> &'static str {
        match self {
            Self::Zh => "任务栏胶囊（托盘左侧）",
            Self::En => "Taskbar Capsule (Left of Tray)",
        }
    }

    pub fn menu_mode_capsule_left(self) -> &'static str {
        match self {
            Self::Zh => "任务栏胶囊（任务栏最左）",
            Self::En => "Taskbar Capsule (Taskbar Left)",
        }
    }

    pub fn menu_mode_tray(self) -> &'static str {
        match self {
            Self::Zh => "系统托盘图标",
            Self::En => "System Tray Icon",
        }
    }

    pub fn menu_sort_order(self) -> &'static str {
        match self {
            Self::Zh => "设备排序",
            Self::En => "Sort Devices",
        }
    }

    pub fn menu_sort_category(self) -> &'static str {
        match self {
            Self::Zh => "按类型（鼠标/键盘/耳机/手柄）",
            Self::En => "By Type (Mouse / Keyboard / Headset / Gamepad)",
        }
    }

    pub fn menu_sort_lowest(self) -> &'static str {
        match self {
            Self::Zh => "低电量优先",
            Self::En => "Lowest Battery First",
        }
    }

    pub fn menu_pause_fullscreen(self) -> &'static str {
        match self {
            Self::Zh => "全屏时暂停轮询",
            Self::En => "Pause in Fullscreen",
        }
    }

    pub fn menu_auto_check_updates(self) -> &'static str {
        match self {
            Self::Zh => "打开面板时检查更新",
            Self::En => "Check Updates on Open",
        }
    }

    pub fn menu_low_notify(self, threshold: u8) -> String {
        match self {
            Self::Zh => format!("低电量提醒 ({threshold}%)"),
            Self::En => format!("Low Battery Alerts ({threshold}%)"),
        }
    }

    pub fn menu_autostart(self) -> &'static str {
        match self {
            Self::Zh => "开机自启动",
            Self::En => "Launch at Startup",
        }
    }

    pub fn menu_request_device(self) -> &'static str {
        match self {
            Self::Zh => "反馈不支持的设备...",
            Self::En => "Request Device Support...",
        }
    }

    pub fn menu_exit(self) -> &'static str {
        match self {
            Self::Zh => "退出",
            Self::En => "Exit",
        }
    }

    pub fn notify_low_title(self, critical: bool) -> &'static str {
        match (self, critical) {
            (Self::Zh, true) => "外设电量严重不足",
            (Self::Zh, false) => "外设低电量提醒",
            (Self::En, true) => "Critical Peripheral Battery",
            (Self::En, false) => "Low Peripheral Battery",
        }
    }

    pub fn notify_low_body(self, name: &str, percent: u8) -> String {
        match self {
            Self::Zh => format!("{name} 电量仅剩 {percent}%，请及时充电"),
            Self::En => format!("{name} is down to {percent}%. Please charge soon."),
        }
    }

    pub fn notify_config_error_title(self) -> &'static str {
        match self {
            Self::Zh => "设备配置存在错误",
            Self::En => "Device Config Error",
        }
    }

    pub fn flyout_update_banner(self, tag: &str) -> String {
        match self {
            Self::Zh => format!("发现新版本 {tag}"),
            Self::En => format!("Update {tag} available"),
        }
    }

    pub fn flyout_update_button(self) -> &'static str {
        match self {
            Self::Zh => "更新",
            Self::En => "Update",
        }
    }

    pub fn flyout_updating_banner(self, tag: &str) -> String {
        match self {
            Self::Zh => format!("正在下载并校验 {tag}…"),
            Self::En => format!("Downloading & verifying {tag}…"),
        }
    }

    pub fn update_confirm_title(self) -> &'static str {
        match self {
            Self::Zh => "发现新版本",
            Self::En => "Update Available",
        }
    }

    pub fn update_confirm_body(self, current: &str, new_tag: &str, notes: &str) -> String {
        let notes_block = if notes.trim().is_empty() {
            String::new()
        } else {
            format!("\n\n{}", notes.trim())
        };
        match self {
            Self::Zh => format!(
                "发现新版本 {new_tag}（当前 v{current}）。{notes_block}\n\n是否立即下载、校验并重启更新？"
            ),
            Self::En => format!(
                "A new version {new_tag} is available (current: v{current}).{notes_block}\n\nDownload, verify SHA-256, and restart now?"
            ),
        }
    }

    pub fn notify_up_to_date_title(self) -> &'static str {
        match self {
            Self::Zh => "已是最新版本",
            Self::En => "Up to Date",
        }
    }

    pub fn notify_up_to_date_body(self, current: &str) -> String {
        match self {
            Self::Zh => format!("当前版本 v{current} 已经是最新正式版。"),
            Self::En => format!("v{current} is the latest release."),
        }
    }

    pub fn notify_update_error_title(self) -> &'static str {
        match self {
            Self::Zh => "检查或更新失败",
            Self::En => "Update Failed",
        }
    }

    pub fn notify_opened_release_body(self, tag: &str) -> String {
        match self {
            Self::Zh => format!("当前目录不可直接覆写，已在浏览器打开 {tag} 发布页供手动下载。"),
            Self::En => {
                format!("Install folder is read-only. Opened {tag} release page in your browser.")
            }
        }
    }

    pub fn notify_device_request_title(self) -> &'static str {
        match self {
            Self::Zh => "已复制本机 HID 扫描结果",
            Self::En => "HID scan output copied",
        }
    }

    pub fn notify_device_request_body(self, prefilled: bool) -> &'static str {
        match (self, prefilled) {
            (Self::Zh, true) => {
                "已打开 GitHub 设备申请页并自动填充扫描信息，如有需要也可直接 Ctrl+V 粘贴。"
            }
            (Self::Zh, false) => {
                "已打开 GitHub 设备申请页，请直接在「--scan 扫描输出」输入框中按 Ctrl+V 粘贴。"
            }
            (Self::En, true) => {
                "Opened the GitHub device request form with your scan prefilled (also copied to clipboard)."
            }
            (Self::En, false) => {
                "Opened the GitHub device request form — press Ctrl+V in the --scan output box."
            }
        }
    }
}

#[cfg(windows)]
fn detect_system_lang() -> Lang {
    use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
    let lang_id = unsafe { GetUserDefaultUILanguage() };
    if (lang_id & 0x03FF) == 0x04 {
        Lang::Zh
    } else {
        Lang::En
    }
}

#[cfg(not(windows))]
fn detect_system_lang() -> Lang {
    Lang::En
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_age_hides_under_one_minute() {
        assert_eq!(Lang::Zh.format_stale_age(1000, 1000), None);
        assert_eq!(Lang::Zh.format_stale_age(1059, 1000), None);
        assert_eq!(
            Lang::Zh.format_stale_age(1060, 1000).as_deref(),
            Some("1 分钟前")
        );
        assert_eq!(
            Lang::En.format_stale_age(1300, 1000).as_deref(),
            Some("5m ago")
        );
        assert_eq!(
            Lang::En.format_stale_age(4600, 1000).as_deref(),
            Some("1h ago")
        );
    }
}

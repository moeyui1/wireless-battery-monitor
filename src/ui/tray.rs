use super::gdiplus::{render_rgba_icon, BoxRect, Canvas};
use super::theme::{is_taskbar_light_theme, Palette};
use crate::config::AppConfig;
use crate::model::{ChargeState, DeviceSnapshot, ReadStatus};
use std::ffi::OsStr;
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconGetRect, Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP,
    NIIF_INFO, NIIF_WARNING, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    NOTIFYICONIDENTIFIER,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos, SetForegroundWindow,
    TrackPopupMenuEx, HICON, MF_CHECKED, MF_POPUP, MF_SEPARATOR, MF_STRING, MF_UNCHECKED,
    SM_CXSMICON, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON,
};

pub const TRAY_ICON_ID: u32 = 1;

pub const CMD_OPEN_FLYOUT: u32 = 1001;
pub const CMD_REFRESH_NOW: u32 = 1002;
pub const CMD_RELOAD_CONFIG: u32 = 1003;
pub const CMD_INTERVAL_60: u32 = 1011;
pub const CMD_INTERVAL_120: u32 = 1012;
pub const CMD_INTERVAL_300: u32 = 1013;
pub const CMD_INTERVAL_600: u32 = 1014;
pub const CMD_TOGGLE_NOTIFY: u32 = 1020;
pub const CMD_TOGGLE_AUTOSTART: u32 = 1021;
pub const CMD_TOGGLE_PAUSE_FULLSCREEN: u32 = 1022;
pub const CMD_TOGGLE_BLUETOOTH: u32 = 1023;
pub const CMD_EXIT: u32 = 1099;

#[derive(PartialEq, Eq)]
struct TrayDeviceKey {
    id: String,
    percent: Option<u8>,
    charge: ChargeState,
    is_live: bool,
    last_good: Option<u8>,
}

#[derive(PartialEq, Eq)]
struct TrayRenderKey {
    dpi: u32,
    light_taskbar: bool,
    items: Vec<TrayDeviceKey>,
}

impl TrayRenderKey {
    fn build(snapshots: &[DeviceSnapshot], dpi: u32, light_taskbar: bool) -> Self {
        let items = snapshots
            .iter()
            .take(4)
            .map(|snap| TrayDeviceKey {
                id: snap.id.clone(),
                percent: snap.reading.percent,
                charge: snap.reading.charge,
                is_live: snap.is_live(),
                last_good: snap.last_good_percent,
            })
            .collect();
        Self {
            dpi,
            light_taskbar,
            items,
        }
    }
}

pub struct TrayIcon {
    hwnd: HWND,
    callback_msg: u32,
    hicon: HICON,
    added: bool,
    last_key: Option<TrayRenderKey>,
}

impl TrayIcon {
    pub fn new(hwnd: HWND, callback_msg: u32) -> Self {
        Self {
            hwnd,
            callback_msg,
            hicon: null_mut(),
            added: false,
            last_key: None,
        }
    }

    pub fn add_or_update(&mut self, snapshots: &[DeviceSnapshot], dpi: u32) {
        let light_taskbar = is_taskbar_light_theme();
        let key = TrayRenderKey::build(snapshots, dpi, light_taskbar);
        if self.added && self.last_key.as_ref() == Some(&key) {
            return;
        }
        let icon_size = unsafe {
            let sm = GetSystemMetricsForDpi(SM_CXSMICON, dpi);
            if sm > 0 {
                sm
            } else {
                24
            }
        };
        let new_icon = render_tray_hicon(snapshots, icon_size, light_taskbar);
        let tip = build_tooltip(snapshots);

        unsafe {
            let mut nid: NOTIFYICONDATAW = zeroed();
            nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = self.hwnd;
            nid.uID = TRAY_ICON_ID;
            nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            nid.uCallbackMessage = self.callback_msg;
            nid.hIcon = new_icon.unwrap_or(self.hicon);
            write_wide_fixed(&mut nid.szTip, &tip);

            let modified = self.added && Shell_NotifyIconW(NIM_MODIFY, &nid) != 0;
            if !modified && Shell_NotifyIconW(NIM_ADD, &nid) != 0 {
                self.added = true;
            }

            if let Some(created) = new_icon {
                if !self.hicon.is_null() {
                    DestroyIcon(self.hicon);
                }
                self.hicon = created;
            }
            if self.added {
                self.last_key = Some(key);
            }
        }
    }

    pub fn recreate(&mut self, snapshots: &[DeviceSnapshot], dpi: u32) {
        self.added = false;
        self.last_key = None;
        self.add_or_update(snapshots, dpi);
    }

    pub fn show_notification(&self, title: &str, body: &str, critical: bool) {
        if !self.added {
            return;
        }
        unsafe {
            let mut nid: NOTIFYICONDATAW = zeroed();
            nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = self.hwnd;
            nid.uID = TRAY_ICON_ID;
            nid.uFlags = NIF_INFO;
            nid.dwInfoFlags = if critical { NIIF_WARNING } else { NIIF_INFO };
            write_wide_fixed(&mut nid.szInfoTitle, title);
            write_wide_fixed(&mut nid.szInfo, body);
            Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    pub fn anchor_rect(&self) -> Option<RECT> {
        unsafe {
            let mut id: NOTIFYICONIDENTIFIER = zeroed();
            id.cbSize = size_of::<NOTIFYICONIDENTIFIER>() as u32;
            id.hWnd = self.hwnd;
            id.uID = TRAY_ICON_ID;
            let mut rect: RECT = zeroed();
            if Shell_NotifyIconGetRect(&id, &mut rect) == 0 {
                Some(rect)
            } else {
                None
            }
        }
    }

    pub fn show_context_menu(&self, config: &AppConfig, autostart_on: bool) -> u32 {
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return 0;
            }
            let interval_menu = CreatePopupMenu();
            append_item(menu, CMD_OPEN_FLYOUT, "打开电量面板", false);
            append_item(menu, CMD_REFRESH_NOW, "立即刷新", false);
            append_item(menu, CMD_RELOAD_CONFIG, "重新加载设备配置", false);
            AppendMenuW(menu, MF_SEPARATOR, 0, null());

            if !interval_menu.is_null() {
                append_item(
                    interval_menu,
                    CMD_INTERVAL_60,
                    "1 分钟",
                    config.poll_interval_secs == 60,
                );
                append_item(
                    interval_menu,
                    CMD_INTERVAL_120,
                    "2 分钟",
                    config.poll_interval_secs == 120,
                );
                append_item(
                    interval_menu,
                    CMD_INTERVAL_300,
                    "5 分钟",
                    config.poll_interval_secs == 300,
                );
                append_item(
                    interval_menu,
                    CMD_INTERVAL_600,
                    "10 分钟",
                    config.poll_interval_secs == 600,
                );
                let sub_label = to_wide("刷新间隔");
                AppendMenuW(menu, MF_POPUP, interval_menu as usize, sub_label.as_ptr());
            }

            append_item(
                menu,
                CMD_TOGGLE_BLUETOOTH,
                "监控蓝牙设备",
                config.monitor_bluetooth,
            );
            append_item(
                menu,
                CMD_TOGGLE_PAUSE_FULLSCREEN,
                "全屏时暂停轮询",
                config.pause_on_fullscreen,
            );
            let notify_label = format!("低电量提醒 ({}%)", config.low_battery_threshold);
            append_item(
                menu,
                CMD_TOGGLE_NOTIFY,
                &notify_label,
                config.low_battery_notify,
            );
            append_item(menu, CMD_TOGGLE_AUTOSTART, "开机自启动", autostart_on);
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            append_item(menu, CMD_EXIT, "退出", false);

            let mut pt: POINT = zeroed();
            GetCursorPos(&mut pt);
            SetForegroundWindow(self.hwnd);
            let cmd = TrackPopupMenuEx(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD,
                pt.x,
                pt.y,
                self.hwnd,
                null(),
            ) as u32;
            DestroyMenu(menu);
            cmd
        }
    }

    pub fn remove(&mut self) {
        unsafe {
            if self.added {
                let mut nid: NOTIFYICONDATAW = zeroed();
                nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
                nid.hWnd = self.hwnd;
                nid.uID = TRAY_ICON_ID;
                Shell_NotifyIconW(NIM_DELETE, &nid);
                self.added = false;
            }
            self.last_key = None;
            if !self.hicon.is_null() {
                DestroyIcon(self.hicon);
                self.hicon = null_mut();
            }
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        self.remove();
    }
}

fn render_tray_hicon(
    snapshots: &[DeviceSnapshot],
    icon_size: i32,
    light_taskbar: bool,
) -> Option<HICON> {
    let palette = if light_taskbar {
        Palette::light()
    } else {
        Palette::dark()
    };
    let track_bg = if light_taskbar {
        0x3018_181B
    } else {
        0x38FF_FFFF
    };
    let border_col = if light_taskbar {
        0xC827_272A
    } else {
        0xD8E4_E4E7
    };

    render_rgba_icon(icon_size, |canvas, dim| {
        if snapshots.is_empty() {
            draw_empty_battery_glyph(canvas, dim, border_col);
            return;
        }

        if snapshots.len() == 1 {
            draw_single_battery_glyph(canvas, dim, &snapshots[0], &palette, track_bg, border_col);
            return;
        }

        let count = snapshots.len().min(4);
        let margin_x = (dim * 0.08).max(1.0);
        let top_y = (dim * 0.14).max(2.0);
        let bottom_y = dim - (dim * 0.10).max(1.5);
        let bar_h = (bottom_y - top_y).max(8.0);
        let gap = (dim * 0.10).max(1.5);
        let total_w = dim - margin_x * 2.0 - gap * (count as f32 - 1.0);
        let bar_w = (total_w / count as f32).max(3.0);
        let radius = (bar_w * 0.30).min(2.6);
        let stroke = (dim * 0.055).max(1.0);

        for (idx, snap) in snapshots.iter().take(count).enumerate() {
            let x = margin_x + idx as f32 * (bar_w + gap);
            let cap_w = (bar_w * 0.46).max(2.0);
            let cap_h = (dim * 0.07).max(1.2);
            let cap_x = x + (bar_w - cap_w) * 0.5;
            canvas.fill_rounded_rect(cap_x, top_y - cap_h - 0.5, cap_w, cap_h, 0.8, border_col);
            canvas.fill_rounded_rect(x, top_y, bar_w, bar_h, radius, track_bg);

            let accent = palette.level_color(
                snap.reading.percent,
                snap.reading.charge,
                &snap.reading.status,
            );
            let inner_pad = (stroke * 0.85).max(1.0);
            if snap.is_live() {
                let pct = snap.reading.percent.unwrap_or(0) as f32 / 100.0;
                let avail_h = (bar_h - inner_pad * 2.0).max(2.0);
                let fill_h = (avail_h * pct).max(2.0);
                let fill_y = top_y + bar_h - inner_pad - fill_h;
                canvas.fill_rounded_rect(
                    x + inner_pad,
                    fill_y,
                    (bar_w - inner_pad * 2.0).max(1.5),
                    fill_h,
                    (radius * 0.6).max(0.8),
                    accent,
                );
            }

            let frame_color = if matches!(snap.reading.status, ReadStatus::Online)
                && snap.reading.percent.unwrap_or(100) <= 20
                && !matches!(snap.reading.charge, ChargeState::Charging)
            {
                palette.accent_low
            } else if matches!(snap.reading.charge, ChargeState::Charging) {
                palette.accent_charging
            } else {
                border_col
            };
            canvas.stroke_rounded_rect(
                BoxRect::new(x, top_y, bar_w, bar_h),
                radius,
                stroke,
                frame_color,
            );
        }
    })
}

fn draw_empty_battery_glyph(canvas: &Canvas, dim: f32, border_col: u32) {
    let bw = dim * 0.50;
    let bh = dim * 0.72;
    let bx = (dim - bw) * 0.5;
    let by = dim * 0.20;
    let stroke = (dim * 0.08).max(1.2);
    canvas.fill_rounded_rect(
        dim * 0.38,
        by - dim * 0.10,
        dim * 0.24,
        dim * 0.08,
        1.0,
        border_col,
    );
    canvas.stroke_rounded_rect(BoxRect::new(bx, by, bw, bh), dim * 0.12, stroke, border_col);
}

fn draw_single_battery_glyph(
    canvas: &Canvas,
    dim: f32,
    snap: &DeviceSnapshot,
    palette: &Palette,
    track_bg: u32,
    border_col: u32,
) {
    let bw = dim * 0.56;
    let bh = dim * 0.74;
    let bx = (dim - bw) * 0.5;
    let by = dim * 0.18;
    let stroke = (dim * 0.07).max(1.2);
    let radius = (dim * 0.12).max(2.0);
    canvas.fill_rounded_rect(
        dim * 0.36,
        by - dim * 0.09,
        dim * 0.28,
        dim * 0.08,
        1.0,
        border_col,
    );
    canvas.fill_rounded_rect(bx, by, bw, bh, radius, track_bg);
    if snap.is_live() {
        let pct = snap.reading.percent.unwrap_or(0) as f32 / 100.0;
        let pad = (stroke * 1.1).max(1.5);
        let avail_h = (bh - pad * 2.0).max(2.0);
        let fill_h = (avail_h * pct).max(2.0);
        let accent = palette.level_color(
            snap.reading.percent,
            snap.reading.charge,
            &snap.reading.status,
        );
        canvas.fill_rounded_rect(
            bx + pad,
            by + bh - pad - fill_h,
            bw - pad * 2.0,
            fill_h,
            radius * 0.5,
            accent,
        );
    }
    canvas.stroke_rounded_rect(BoxRect::new(bx, by, bw, bh), radius, stroke, border_col);
}

fn build_tooltip(snapshots: &[DeviceSnapshot]) -> String {
    if snapshots.is_empty() {
        return "Wireless Battery Monitor\n未检测到已连接外设".to_string();
    }
    let mut lines = Vec::with_capacity(snapshots.len() + 1);
    lines.push("外设电量监控".to_string());
    for snap in snapshots.iter().take(4) {
        let value = match (&snap.reading.status, snap.reading.percent) {
            (ReadStatus::Online, Some(pct)) => match snap.reading.charge {
                ChargeState::Charging => format!("{pct}% 充电中"),
                ChargeState::Full => format!("{pct}% 已充满"),
                _ => format!("{pct}%"),
            },
            (ReadStatus::Sleeping, _) => match snap.last_good_percent {
                Some(pct) => format!("休眠({pct}%)"),
                None => "休眠".to_string(),
            },
            _ => "离线".to_string(),
        };
        let short_name = shorten_name(&snap.name, 18);
        lines.push(format!(
            "{} {}: {}",
            snap.kind.label_zh(),
            short_name,
            value
        ));
    }
    lines.join("\n")
}

fn shorten_name(name: &str, max_chars: usize) -> String {
    let count = name.chars().count();
    if count <= max_chars {
        name.to_string()
    } else {
        let head: String = name.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{head}…")
    }
}

unsafe fn append_item(
    menu: windows_sys::Win32::UI::WindowsAndMessaging::HMENU,
    id: u32,
    text: &str,
    checked: bool,
) {
    let wide = to_wide(text);
    let flags = MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED };
    AppendMenuW(menu, flags, id as usize, wide.as_ptr());
}

fn to_wide(text: &str) -> Vec<u16> {
    OsStr::new(text)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn write_wide_fixed(dest: &mut [u16], text: &str) {
    dest.fill(0);
    if dest.is_empty() {
        return;
    }
    let max_len = dest.len() - 1;
    for (idx, code) in OsStr::new(text).encode_wide().take(max_len).enumerate() {
        dest[idx] = code;
    }
}

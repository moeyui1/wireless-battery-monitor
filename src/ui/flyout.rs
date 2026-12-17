use super::gdiplus::{render_to_pargb_surface, BoxRect, Canvas, HAlign};
use super::theme::Palette;
use crate::i18n::Lang;
use crate::model::{now_epoch_secs, ChargeState, DeviceSnapshot, ReadStatus};
use std::ffi::{c_void, OsStr};
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};
use std::time::Instant;
use windows_sys::Win32::Foundation::{GlobalFree, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW,
    DWMWA_CAPTION_COLOR, DWMWA_COLOR_NONE, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, EndPaint,
    GetMonitorInfoW, InvalidateRect, MonitorFromPoint, SelectObject, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, MONITORINFO, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT, SRCCOPY,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::UI::Controls::{MARGINS, WM_MOUSELEAVE};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetCursorPos, GetWindowLongPtrW,
    IsWindowVisible, LoadCursorW, PostMessageW, RegisterClassExW, SetCursor, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, GWLP_USERDATA, HWND_TOPMOST, IDC_ARROW, IDC_HAND,
    SWP_NOACTIVATE, SW_HIDE, SW_SHOW, WA_INACTIVE, WM_ACTIVATE, WM_ERASEBKGND, WM_KEYDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_SETCURSOR, WNDCLASSEXW, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

pub const WM_APP_FLYOUT_REFRESH: u32 = 0x8000 + 21;
pub const WM_APP_FLYOUT_CYCLE_INTERVAL: u32 = 0x8000 + 22;
pub const WM_APP_FLYOUT_TOGGLE_AUTOSTART: u32 = 0x8000 + 23;
pub const WM_APP_FLYOUT_HIDDEN: u32 = 0x8000 + 24;
pub const WM_APP_FLYOUT_APPLY_UPDATE: u32 = 0x8000 + 25;

const LOGICAL_WIDTH: f32 = 348.0;
const HEADER_H: f32 = 46.0;
const FOOTER_H: f32 = 44.0;
const CARD_H: f32 = 64.0;
const EMPTY_CARD_H: f32 = 152.0;
const CARD_GAP: f32 = 8.0;
const UPDATE_BAR_H: f32 = 38.0;
const PAD_X: f32 = 14.0;
const PAD_TOP_LIST: f32 = 2.0;
const PAD_BOT_LIST: f32 = 14.0;
const CF_UNICODETEXT_FMT: u32 = 13;

#[derive(Clone, Copy, PartialEq, Eq)]
enum HoverTarget {
    None,
    Refresh,
    Interval,
    Autostart,
    Update,
    CopyScanCmd,
}

#[derive(Clone, Copy, Default)]
struct HitRect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl HitRect {
    fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

pub struct FlyoutViewModel {
    pub snapshots: Vec<DeviceSnapshot>,
    pub is_refreshing: bool,
    pub poll_interval_secs: u64,
    pub autostart_enabled: bool,
    pub lang: Lang,
    pub update_available_tag: Option<String>,
    pub is_updating: bool,
}

struct FlyoutState {
    owner_hwnd: HWND,
    view: FlyoutViewModel,
    palette: Palette,
    acrylic_active: bool,
    hover: HoverTarget,
    tracking_mouse: bool,
    refresh_rect: HitRect,
    interval_rect: HitRect,
    autostart_rect: HitRect,
    update_rect: HitRect,
    scan_cmd_rect: HitRect,
    copied_scan_cmd: bool,
    last_hidden_at: Option<Instant>,
}

pub struct FlyoutWindow {
    hwnd: HWND,
    state: Box<FlyoutState>,
}

impl FlyoutWindow {
    pub fn create(owner_hwnd: HWND, initial: FlyoutViewModel) -> Result<Self, String> {
        let class_name = to_wide("WbmFlyoutWindow");
        unsafe {
            let hinstance = GetModuleHandleW(null());
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(flyout_wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: null_mut(),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: null_mut(),
            };
            RegisterClassExW(&wc);

            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                class_name.as_ptr(),
                to_wide("Wireless Battery Monitor").as_ptr(),
                WS_POPUP,
                0,
                0,
                348,
                250,
                owner_hwnd,
                null_mut(),
                hinstance,
                null(),
            );
            if hwnd.is_null() {
                return Err("CreateWindowExW(flyout) failed".to_string());
            }

            let palette = Palette::for_system_shell();
            let acrylic_active = apply_dwm_style(hwnd, &palette);

            let mut state = Box::new(FlyoutState {
                owner_hwnd,
                view: initial,
                palette,
                acrylic_active,
                hover: HoverTarget::None,
                tracking_mouse: false,
                refresh_rect: HitRect::default(),
                interval_rect: HitRect::default(),
                autostart_rect: HitRect::default(),
                update_rect: HitRect::default(),
                scan_cmd_rect: HitRect::default(),
                copied_scan_cmd: false,
                last_hidden_at: None,
            });
            SetWindowLongPtrW(
                hwnd,
                GWLP_USERDATA,
                (&mut *state as *mut FlyoutState) as isize,
            );
            Ok(Self { hwnd, state })
        }
    }

    pub fn is_visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd) != 0 }
    }

    pub fn recently_hidden(&self) -> bool {
        self.state
            .last_hidden_at
            .map(|ts| ts.elapsed().as_millis() < 260)
            .unwrap_or(false)
    }

    pub fn update(&mut self, view: FlyoutViewModel) {
        let prev_len = self.state.view.snapshots.len();
        let prev_has_update = self.state.view.update_available_tag.is_some();
        let next_has_update = view.update_available_tag.is_some();
        self.state.view = view;
        if self.is_visible() {
            if prev_len != self.state.view.snapshots.len() || prev_has_update != next_has_update {
                self.resize_only();
            }
            unsafe {
                InvalidateRect(self.hwnd, null(), 0);
            }
        }
    }

    pub fn refresh_theme(&mut self) {
        self.state.palette = Palette::for_system_shell();
        unsafe {
            self.state.acrylic_active = apply_dwm_style(self.hwnd, &self.state.palette);
            if self.is_visible() {
                InvalidateRect(self.hwnd, null(), 0);
            }
        }
    }

    pub fn show_near(&mut self, anchor: Option<RECT>) {
        self.state.palette = Palette::for_system_shell();
        self.state.hover = HoverTarget::None;
        unsafe {
            self.state.acrylic_active = apply_dwm_style(self.hwnd, &self.state.palette);
            let dpi_before = GetDpiForWindow(self.hwnd);
            let (w_px, h_px, x, y) = self.compute_geometry(anchor);
            SetWindowPos(self.hwnd, HWND_TOPMOST, x, y, w_px, h_px, SWP_NOACTIVATE);
            if GetDpiForWindow(self.hwnd) != dpi_before {
                let (w2, h2, x2, y2) = self.compute_geometry(anchor);
                SetWindowPos(self.hwnd, HWND_TOPMOST, x2, y2, w2, h2, SWP_NOACTIVATE);
            }
            ShowWindow(self.hwnd, SW_SHOW);
            SetForegroundWindow(self.hwnd);
            InvalidateRect(self.hwnd, null(), 0);
        }
    }

    pub fn hide(&mut self) {
        unsafe {
            ShowWindow(self.hwnd, SW_HIDE);
        }
        self.state.last_hidden_at = Some(Instant::now());
        self.state.hover = HoverTarget::None;
        self.state.copied_scan_cmd = false;
    }

    fn resize_only(&self) {
        unsafe {
            let (w_px, h_px, x, y) = self.compute_geometry(None);
            SetWindowPos(self.hwnd, HWND_TOPMOST, x, y, w_px, h_px, SWP_NOACTIVATE);
        }
    }

    unsafe fn compute_geometry(&self, anchor: Option<RECT>) -> (i32, i32, i32, i32) {
        let dpi = {
            let val = GetDpiForWindow(self.hwnd);
            if val > 0 {
                val as f32
            } else {
                96.0
            }
        };
        let scale = dpi / 96.0;
        let logical_h = compute_logical_height(
            self.state.view.snapshots.len(),
            self.state.view.update_available_tag.is_some(),
        );
        let w_px = (LOGICAL_WIDTH * scale).round() as i32;
        let h_px = (logical_h * scale).round() as i32;
        let margin = (12.0 * scale).round() as i32;

        let mut cursor = POINT { x: 0, y: 0 };
        GetCursorPos(&mut cursor);
        let ref_pt = match anchor {
            Some(rect) => POINT {
                x: (rect.left + rect.right) / 2,
                y: (rect.top + rect.bottom) / 2,
            },
            None => cursor,
        };
        let monitor = MonitorFromPoint(ref_pt, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        let work = if GetMonitorInfoW(monitor, &mut mi) != 0 {
            mi.rcWork
        } else {
            RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1040,
            }
        };

        let mut x = ref_pt.x - w_px / 2;
        if x + w_px + margin > work.right {
            x = work.right - w_px - margin;
        }
        if x < work.left + margin {
            x = work.left + margin;
        }

        let mut y = work.bottom - h_px - margin;
        if ref_pt.y < (work.top + work.bottom) / 2 {
            y = work.top + margin;
        }
        if y < work.top + margin {
            y = work.top + margin;
        }

        (w_px, h_px, x, y)
    }

    pub fn destroy(&mut self) {
        unsafe {
            if !self.hwnd.is_null() {
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                DestroyWindow(self.hwnd);
                self.hwnd = null_mut();
            }
        }
    }
}

impl Drop for FlyoutWindow {
    fn drop(&mut self) {
        self.destroy();
    }
}

fn compute_logical_height(device_count: usize, has_update: bool) -> f32 {
    let list_h = if device_count == 0 {
        EMPTY_CARD_H
    } else {
        let visible = device_count.min(10);
        visible as f32 * CARD_H + (visible.saturating_sub(1)) as f32 * CARD_GAP
    };
    let update_h = if has_update {
        CARD_GAP + UPDATE_BAR_H
    } else {
        0.0
    };
    HEADER_H + PAD_TOP_LIST + list_h + update_h + PAD_BOT_LIST + FOOTER_H
}

unsafe fn apply_dwm_style(hwnd: HWND, palette: &Palette) -> bool {
    let no_caption = DWMWA_COLOR_NONE;
    DwmSetWindowAttribute(
        hwnd,
        DWMWA_CAPTION_COLOR as u32,
        (&no_caption as *const u32) as *const _,
        size_of::<u32>() as u32,
    );
    let corner = DWMWCP_ROUND as u32;
    DwmSetWindowAttribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE as u32,
        (&corner as *const u32) as *const _,
        size_of::<u32>() as u32,
    );
    let dark_val: i32 = if palette.dark { 1 } else { 0 };
    DwmSetWindowAttribute(
        hwnd,
        DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
        (&dark_val as *const i32) as *const _,
        size_of::<i32>() as u32,
    );
    let backdrop: i32 = if palette.transparency {
        DWMSBT_TRANSIENTWINDOW
    } else {
        DWMSBT_NONE
    };
    let hr = DwmSetWindowAttribute(
        hwnd,
        DWMWA_SYSTEMBACKDROP_TYPE as u32,
        (&backdrop as *const i32) as *const _,
        size_of::<i32>() as u32,
    );
    let acrylic_ok = palette.transparency && hr == 0;
    let margins = if acrylic_ok {
        MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        }
    } else {
        MARGINS {
            cxLeftWidth: 0,
            cxRightWidth: 0,
            cyTopHeight: 0,
            cyBottomHeight: 0,
        }
    };
    let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
    acrylic_ok
}

unsafe extern "system" fn flyout_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut FlyoutState;
    if state_ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *state_ptr;

    match msg {
        WM_ERASEBKGND => 1,
        WM_ACTIVATE => {
            let active = (wparam & 0xFFFF) as u32;
            if active == WA_INACTIVE {
                ShowWindow(hwnd, SW_HIDE);
                state.last_hidden_at = Some(Instant::now());
                state.hover = HoverTarget::None;
                state.tracking_mouse = false;
                state.copied_scan_cmd = false;
                PostMessageW(state.owner_hwnd, WM_APP_FLYOUT_HIDDEN, 0, 0);
            }
            0
        }
        WM_KEYDOWN => {
            if wparam as u16 == VK_ESCAPE {
                ShowWindow(hwnd, SW_HIDE);
                state.last_hidden_at = Some(Instant::now());
                state.hover = HoverTarget::None;
                state.copied_scan_cmd = false;
                PostMessageW(state.owner_hwnd, WM_APP_FLYOUT_HIDDEN, 0, 0);
            }
            0
        }
        WM_MOUSEMOVE => {
            if !state.tracking_mouse {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut tme);
                state.tracking_mouse = true;
            }
            let (px, py) = unpack_lparam_point(lparam);
            let next = hit_test(state, px, py);
            if next != state.hover {
                state.hover = next;
                InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_MOUSELEAVE => {
            state.tracking_mouse = false;
            if state.hover != HoverTarget::None {
                state.hover = HoverTarget::None;
                InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_SETCURSOR => {
            let cursor_id = if state.hover != HoverTarget::None {
                IDC_HAND
            } else {
                IDC_ARROW
            };
            SetCursor(LoadCursorW(null_mut(), cursor_id));
            1
        }
        WM_LBUTTONUP => {
            let (px, py) = unpack_lparam_point(lparam);
            match hit_test(state, px, py) {
                HoverTarget::Refresh => {
                    PostMessageW(state.owner_hwnd, WM_APP_FLYOUT_REFRESH, 0, 0);
                }
                HoverTarget::Interval => {
                    PostMessageW(state.owner_hwnd, WM_APP_FLYOUT_CYCLE_INTERVAL, 0, 0);
                }
                HoverTarget::Autostart => {
                    PostMessageW(state.owner_hwnd, WM_APP_FLYOUT_TOGGLE_AUTOSTART, 0, 0);
                }
                HoverTarget::Update => {
                    PostMessageW(state.owner_hwnd, WM_APP_FLYOUT_APPLY_UPDATE, 0, 0);
                }
                HoverTarget::CopyScanCmd => {
                    let cmd_text = state.view.lang.empty_scan_command();
                    if copy_text_to_clipboard(hwnd, cmd_text) {
                        state.copied_scan_cmd = true;
                        InvalidateRect(hwnd, null(), 0);
                    }
                }
                HoverTarget::None => {}
            }
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc: RECT = zeroed();
            GetClientRect(hwnd, &mut rc);
            let width = (rc.right - rc.left).max(1);
            let height = (rc.bottom - rc.top).max(1);
            let dpi = {
                let val = GetDpiForWindow(hwnd);
                if val > 0 {
                    val as f32
                } else {
                    96.0
                }
            };
            let scale = dpi / 96.0;

            let mem_dc = CreateCompatibleDC(hdc);
            let mut bmi: BITMAPINFO = zeroed();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..zeroed()
            };
            let mut bits: *mut c_void = null_mut();
            let mem_bmp = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if !mem_bmp.is_null() && !bits.is_null() {
                std::ptr::write_bytes(bits as *mut u8, 0, (width * height * 4) as usize);
                let old_bmp = SelectObject(mem_dc, mem_bmp);
                render_to_pargb_surface(width, height, bits as *mut u8, |canvas| {
                    paint_flyout(canvas, state, width as f32, height as f32, scale);
                });
                BitBlt(hdc, 0, 0, width, height, mem_dc, 0, 0, SRCCOPY);
                SelectObject(mem_dc, old_bmp);
                DeleteObject(mem_bmp);
            }
            DeleteDC(mem_dc);
            EndPaint(hwnd, &ps);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn unpack_lparam_point(lparam: LPARAM) -> (f32, f32) {
    let x = (lparam & 0xFFFF) as i16 as f32;
    let y = ((lparam >> 16) & 0xFFFF) as i16 as f32;
    (x, y)
}

fn hit_test(state: &FlyoutState, px: f32, py: f32) -> HoverTarget {
    if state.refresh_rect.contains(px, py) {
        HoverTarget::Refresh
    } else if state.interval_rect.contains(px, py) {
        HoverTarget::Interval
    } else if state.autostart_rect.contains(px, py) {
        HoverTarget::Autostart
    } else if !state.view.is_updating
        && state.view.update_available_tag.is_some()
        && state.update_rect.contains(px, py)
    {
        HoverTarget::Update
    } else if state.view.snapshots.is_empty() && state.scan_cmd_rect.contains(px, py) {
        HoverTarget::CopyScanCmd
    } else {
        HoverTarget::None
    }
}

fn paint_flyout(canvas: &Canvas, state: &mut FlyoutState, width: f32, height: f32, s: f32) {
    let p = state.palette;
    let lang = state.view.lang;
    if state.acrylic_active {
        canvas.clear(p.acrylic_tint);
    } else {
        canvas.clear(p.opaque_fallback_bg);
    }

    let pad_x = PAD_X * s;
    let header_h = HEADER_H * s;
    let footer_h = FOOTER_H * s;

    // Header: Title + Online count + Refresh button
    let title_w = match lang {
        Lang::Zh => 76.0 * s,
        Lang::En => 130.0 * s,
    };
    canvas.draw_text(
        lang.flyout_title(),
        BoxRect::new(pad_x, 12.0 * s, title_w, 24.0 * s),
        14.5 * s,
        true,
        HAlign::Left,
        p.text_primary,
    );

    let now = now_epoch_secs();
    let latest_ts = state
        .view
        .snapshots
        .iter()
        .map(|d| d.updated_at)
        .max()
        .unwrap_or(0);
    let badge_text = if state.view.is_refreshing {
        Some(lang.refreshing().to_string())
    } else if state.view.snapshots.is_empty() {
        Some(lang.no_devices_label().to_string())
    } else {
        lang.format_stale_age(now, latest_ts)
    };
    if let Some(badge) = badge_text {
        canvas.draw_text(
            &badge,
            BoxRect::new(pad_x + title_w + 4.0 * s, 13.0 * s, 116.0 * s, 22.0 * s),
            11.5 * s,
            false,
            HAlign::Left,
            p.text_secondary,
        );
    }

    let ref_btn_w = 30.0 * s;
    let ref_btn_h = 30.0 * s;
    let ref_btn_x = width - pad_x - ref_btn_w;
    let ref_btn_y = (header_h - ref_btn_h) * 0.5;
    state.refresh_rect = HitRect {
        x: ref_btn_x,
        y: ref_btn_y,
        w: ref_btn_w,
        h: ref_btn_h,
    };
    if state.hover == HoverTarget::Refresh {
        canvas.fill_rounded_rect(
            ref_btn_x,
            ref_btn_y,
            ref_btn_w,
            ref_btn_h,
            5.0 * s,
            p.hover_bg,
        );
    }
    canvas.draw_refresh_icon(
        ref_btn_x + 6.0 * s,
        ref_btn_y + 6.0 * s,
        18.0 * s,
        if state.view.is_refreshing {
            p.accent_charging
        } else {
            p.text_secondary
        },
    );

    // Device cards
    let mut cursor_y = header_h + PAD_TOP_LIST * s;
    let card_w = width - pad_x * 2.0;
    if state.view.snapshots.is_empty() {
        let empty_h = EMPTY_CARD_H * s;
        canvas.fill_rounded_rect(pad_x, cursor_y, card_w, empty_h, 8.0 * s, p.card_bg);
        canvas.stroke_rounded_rect(
            BoxRect::new(pad_x, cursor_y, card_w, empty_h),
            8.0 * s,
            1.0 * s,
            p.card_border,
        );
        canvas.draw_text(
            lang.empty_title(),
            BoxRect::new(
                pad_x + 14.0 * s,
                cursor_y + 12.0 * s,
                card_w - 28.0 * s,
                22.0 * s,
            ),
            13.0 * s,
            true,
            HAlign::Center,
            p.text_primary,
        );
        canvas.draw_text_wrapped(
            lang.empty_hint(),
            BoxRect::new(
                pad_x + 14.0 * s,
                cursor_y + 38.0 * s,
                card_w - 28.0 * s,
                46.0 * s,
            ),
            11.0 * s,
            false,
            HAlign::Center,
            p.text_muted,
        );
        let cmd_x = pad_x + 14.0 * s;
        let cmd_y = cursor_y + 88.0 * s;
        let cmd_w = card_w - 28.0 * s;
        let cmd_h = 28.0 * s;
        state.scan_cmd_rect = HitRect {
            x: cmd_x,
            y: cmd_y,
            w: cmd_w,
            h: cmd_h,
        };
        let cmd_bg = if state.hover == HoverTarget::CopyScanCmd {
            p.hover_bg
        } else {
            p.bar_track
        };
        canvas.fill_rounded_rect(cmd_x, cmd_y, cmd_w, cmd_h, 6.0 * s, cmd_bg);
        canvas.stroke_rounded_rect(
            BoxRect::new(cmd_x, cmd_y, cmd_w, cmd_h),
            6.0 * s,
            1.0 * s,
            p.card_border,
        );
        canvas.draw_text(
            lang.empty_scan_command(),
            BoxRect::new(cmd_x + 6.0 * s, cmd_y, cmd_w - 12.0 * s, cmd_h),
            10.0 * s,
            false,
            HAlign::Center,
            p.text_primary,
        );
        let copy_color = if state.copied_scan_cmd {
            p.toggle_on_bg
        } else {
            p.text_muted
        };
        canvas.draw_text(
            lang.empty_copy_hint(state.copied_scan_cmd),
            BoxRect::new(
                pad_x + 14.0 * s,
                cursor_y + 120.0 * s,
                card_w - 28.0 * s,
                20.0 * s,
            ),
            10.0 * s,
            state.copied_scan_cmd,
            HAlign::Center,
            copy_color,
        );
        cursor_y += empty_h + CARD_GAP * s;
    } else {
        state.scan_cmd_rect = HitRect::default();
        state.copied_scan_cmd = false;
        for snap in state.view.snapshots.iter().take(10) {
            draw_device_card(
                canvas,
                snap,
                BoxRect::new(pad_x, cursor_y, card_w, CARD_H * s),
                s,
                &p,
                lang,
            );
            cursor_y += (CARD_H + CARD_GAP) * s;
        }
    }

    if let Some(tag) = state.view.update_available_tag.clone() {
        let bar_h = UPDATE_BAR_H * s;
        canvas.fill_rounded_rect(pad_x, cursor_y, card_w, bar_h, 8.0 * s, p.card_bg);
        canvas.stroke_rounded_rect(
            BoxRect::new(pad_x, cursor_y, card_w, bar_h),
            8.0 * s,
            1.0 * s,
            p.card_border,
        );
        if state.view.is_updating {
            state.update_rect = HitRect::default();
            canvas.draw_text(
                &lang.flyout_updating_banner(&tag),
                BoxRect::new(pad_x + 12.0 * s, cursor_y, card_w - 24.0 * s, bar_h),
                11.5 * s,
                false,
                HAlign::Left,
                p.accent_charging,
            );
        } else {
            let btn_w = 58.0 * s;
            let btn_h = 24.0 * s;
            let btn_x = pad_x + card_w - btn_w - 8.0 * s;
            let btn_y = cursor_y + (bar_h - btn_h) * 0.5;
            state.update_rect = HitRect {
                x: btn_x,
                y: btn_y,
                w: btn_w,
                h: btn_h,
            };
            canvas.draw_text(
                &lang.flyout_update_banner(&tag),
                BoxRect::new(pad_x + 12.0 * s, cursor_y, card_w - btn_w - 28.0 * s, bar_h),
                11.8 * s,
                true,
                HAlign::Left,
                p.text_primary,
            );
            let btn_bg = if state.hover == HoverTarget::Update {
                p.accent_charging
            } else {
                p.toggle_on_bg
            };
            canvas.fill_rounded_rect(btn_x, btn_y, btn_w, btn_h, 5.0 * s, btn_bg);
            canvas.draw_text(
                lang.flyout_update_button(),
                BoxRect::new(btn_x, btn_y, btn_w, btn_h),
                11.2 * s,
                true,
                HAlign::Center,
                p.toggle_on_knob,
            );
        }
    } else {
        state.update_rect = HitRect::default();
    }

    // Footer bar
    let footer_y = height - footer_h;
    canvas.fill_rect(0.0, footer_y, width, footer_h, p.footer_bg);
    canvas.draw_line(0.0, footer_y, width, footer_y, 1.0 * s, p.divider);

    let interval_label = lang.format_interval(state.view.poll_interval_secs);
    let interval_w = 112.0 * s;
    let btn_h = 28.0 * s;
    let btn_y = footer_y + (footer_h - btn_h) * 0.5;
    state.interval_rect = HitRect {
        x: pad_x - 6.0 * s,
        y: btn_y,
        w: interval_w,
        h: btn_h,
    };
    if state.hover == HoverTarget::Interval {
        canvas.fill_rounded_rect(
            state.interval_rect.x,
            state.interval_rect.y,
            state.interval_rect.w,
            state.interval_rect.h,
            5.0 * s,
            p.hover_bg,
        );
    }
    canvas.draw_text(
        &interval_label,
        BoxRect::new(pad_x + 2.0 * s, btn_y, interval_w - 8.0 * s, btn_h),
        11.5 * s,
        false,
        HAlign::Left,
        p.text_secondary,
    );

    let (auto_w, auto_text_w) = match lang {
        Lang::Zh => (104.0 * s, 56.0 * s),
        Lang::En => (128.0 * s, 80.0 * s),
    };
    let auto_x = width - pad_x - auto_w + 4.0 * s;
    state.autostart_rect = HitRect {
        x: auto_x,
        y: btn_y,
        w: auto_w,
        h: btn_h,
    };
    if state.hover == HoverTarget::Autostart {
        canvas.fill_rounded_rect(auto_x, btn_y, auto_w, btn_h, 5.0 * s, p.hover_bg);
    }
    canvas.draw_text(
        lang.start_at_login(),
        BoxRect::new(auto_x + 6.0 * s, btn_y, auto_text_w, btn_h),
        11.5 * s,
        false,
        HAlign::Left,
        if state.view.autostart_enabled {
            p.text_primary
        } else {
            p.text_secondary
        },
    );
    let sw_w = 30.0 * s;
    let sw_h = 16.0 * s;
    let sw_x = auto_x + auto_w - sw_w - 6.0 * s;
    let sw_y = btn_y + (btn_h - sw_h) * 0.5;
    let knob_d = 10.0 * s;
    let knob_y = sw_y + (sw_h - knob_d) * 0.5;
    if state.view.autostart_enabled {
        canvas.fill_rounded_rect(sw_x, sw_y, sw_w, sw_h, sw_h * 0.5, p.toggle_on_bg);
        canvas.fill_ellipse(
            sw_x + sw_w - knob_d - 3.0 * s,
            knob_y,
            knob_d,
            knob_d,
            p.toggle_on_knob,
        );
    } else {
        canvas.stroke_rounded_rect(
            BoxRect::new(sw_x, sw_y, sw_w, sw_h),
            sw_h * 0.5,
            1.2 * s,
            p.toggle_off_border,
        );
        canvas.fill_ellipse(sw_x + 3.0 * s, knob_y, knob_d, knob_d, p.toggle_off_knob);
    }
}

fn draw_device_card(
    canvas: &Canvas,
    snap: &DeviceSnapshot,
    rect: BoxRect,
    s: f32,
    p: &Palette,
    lang: Lang,
) {
    let (x, y, w, h) = (rect.x, rect.y, rect.w, rect.h);
    canvas.fill_rounded_rect(x, y, w, h, 8.0 * s, p.card_bg);
    canvas.stroke_rounded_rect(BoxRect::new(x, y, w, h), 8.0 * s, 1.0 * s, p.card_border);

    let accent = p.level_color(
        snap.reading.percent,
        snap.reading.charge,
        &snap.reading.status,
    );

    // Left icon badge
    let badge_sz = 36.0 * s;
    let badge_x = x + 12.0 * s;
    let badge_y = y + (h - badge_sz) * 0.5;
    canvas.fill_rounded_rect(
        badge_x,
        badge_y,
        badge_sz,
        badge_sz,
        7.0 * s,
        p.icon_badge_bg,
    );
    canvas.draw_device_icon(
        snap.kind,
        badge_x + 7.5 * s,
        badge_y + 7.5 * s,
        21.0 * s,
        if snap.is_live() {
            p.text_primary
        } else {
            p.text_muted
        },
    );

    // Content area right of badge
    let content_x = badge_x + badge_sz + 12.0 * s;
    let content_w = w - (content_x - x) - 14.0 * s;

    let status_text = lang.device_status_text(snap);
    let has_status = !status_text.is_empty();
    let (name_y, pct_y, bar_y) = if has_status {
        (y + 7.0 * s, y + 6.0 * s, y + 32.0 * s)
    } else {
        (y + 13.0 * s, y + 12.0 * s, y + 41.0 * s)
    };

    // Row 1: Device name + right-aligned percentage
    let pct_w = 56.0 * s;
    canvas.draw_text(
        &snap.name,
        BoxRect::new(content_x, name_y, content_w - pct_w - 4.0 * s, 21.0 * s),
        13.2 * s,
        true,
        HAlign::Left,
        p.text_primary,
    );

    let pct_str = match (&snap.reading.status, snap.reading.percent) {
        (ReadStatus::Online, Some(val)) => format!("{val}%"),
        _ => "--".to_string(),
    };
    canvas.draw_text(
        &pct_str,
        BoxRect::new(content_x + content_w - pct_w, pct_y, pct_w, 22.0 * s),
        15.0 * s,
        true,
        HAlign::Right,
        accent,
    );

    // Row 2: Pill progress bar
    let bar_h = 4.5 * s;
    let is_charging = matches!(snap.reading.charge, ChargeState::Charging);
    let bolt_sz = 12.0 * s;
    let bar_w = if is_charging {
        (content_w - bolt_sz - 4.0 * s).max(24.0 * s)
    } else {
        content_w
    };
    canvas.fill_rounded_rect(content_x, bar_y, bar_w, bar_h, bar_h * 0.5, p.bar_track);
    if let Some(pct) = snap.display_percent() {
        let frac = (pct as f32 / 100.0).clamp(0.0, 1.0);
        let fill_w = (bar_w * frac).max(bar_h);
        let fill_color = if snap.is_live() {
            accent
        } else {
            p.accent_sleep
        };
        canvas.fill_rounded_rect(content_x, bar_y, fill_w, bar_h, bar_h * 0.5, fill_color);
    }
    if is_charging {
        let bolt_x = content_x + bar_w + 4.0 * s;
        let bolt_y = bar_y + (bar_h - bolt_sz) * 0.5;
        canvas.draw_bolt_icon(bolt_x, bolt_y, bolt_sz, p.accent_charging);
    }

    // Row 3: Status caption (charging / sleeping / offline only)
    if has_status {
        let status_color = if is_charging {
            p.accent_charging
        } else {
            p.text_secondary
        };
        canvas.draw_text(
            &status_text,
            BoxRect::new(content_x, y + 41.0 * s, content_w, 16.0 * s),
            11.0 * s,
            false,
            HAlign::Left,
            status_color,
        );
    }
}

fn to_wide(text: &str) -> Vec<u16> {
    OsStr::new(text)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

pub(super) unsafe fn copy_text_to_clipboard(hwnd: HWND, text: &str) -> bool {
    let wide = to_wide(text);
    let byte_len = wide.len() * size_of::<u16>();
    if OpenClipboard(hwnd) == 0 {
        return false;
    }
    EmptyClipboard();
    let handle = GlobalAlloc(GMEM_MOVEABLE, byte_len);
    if handle.is_null() {
        CloseClipboard();
        return false;
    }
    let dest = GlobalLock(handle) as *mut u16;
    if dest.is_null() {
        let _ = GlobalFree(handle);
        CloseClipboard();
        return false;
    }
    std::ptr::copy_nonoverlapping(wide.as_ptr(), dest, wide.len());
    GlobalUnlock(handle);
    let ok = !SetClipboardData(CF_UNICODETEXT_FMT, handle).is_null();
    if !ok {
        let _ = GlobalFree(handle);
    }
    CloseClipboard();
    ok
}

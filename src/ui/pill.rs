use super::gdiplus::{render_to_pargb_surface, BoxRect, Canvas, HAlign};
use super::theme::{is_taskbar_light_theme, Palette};
use crate::config::CapsuleAnchor;
use crate::i18n::Lang;
use crate::model::{ChargeState, DeviceSnapshot};
use std::ffi::{c_void, OsStr};
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::{
    ERROR_SUCCESS, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW,
    MonitorFromWindow, ReleaseDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
    KEY_QUERY_VALUE, REG_DWORD, REG_SZ,
};
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows_sys::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_BUSY, QUNS_NOT_PRESENT, QUNS_PRESENTATION_MODE,
    QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, FindWindowExW, FindWindowW, GetWindow,
    GetWindowLongPtrW, GetWindowRect, IsWindowVisible, LoadCursorW, PostMessageW, RegisterClassExW,
    SetCursor, SetWindowLongPtrW, SetWindowPos, ShowWindow, UpdateLayeredWindow, GWLP_USERDATA,
    GW_HWNDPREV, HWND_TOPMOST, IDC_ARROW, IDC_HAND, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA, WM_LBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONUP, WM_SETCURSOR,
    WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

pub const WM_APP_PILL_CLICK: u32 = 0x8000 + 31;
pub const WM_APP_PILL_RCLICK: u32 = 0x8000 + 32;

const LOGICAL_WIDTH_SINGLE_COL: f32 = 88.0;
const LOGICAL_WIDTH_TWO_COL: f32 = 140.0;
const LOGICAL_HEIGHT: f32 = 34.0;
const MAX_CAPSULE_DEVICES: usize = 6;
const LOGICAL_GAP_FROM_TRAY: f32 = 8.0;
const LOGICAL_LEFT_EDGE_PAD: f32 = 12.0;
const LOGICAL_WIDGETS_SAFE_PAD: f32 = 164.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PillStatus {
    Visible,
    HiddenTemporarily,
    UnsupportedTaskbar,
}

struct PillState {
    owner_hwnd: HWND,
    snapshots: Vec<DeviceSnapshot>,
    enabled: bool,
    anchor: CapsuleAnchor,
    lang: Lang,
    hover: bool,
    tracking_mouse: bool,
    last_rect: RECT,
    last_scale: f32,
    last_light_taskbar: bool,
    last_lang: Lang,
}

pub struct TaskbarPillWindow {
    hwnd: HWND,
    state: Box<PillState>,
}

impl TaskbarPillWindow {
    pub fn create(
        owner_hwnd: HWND,
        enabled: bool,
        anchor: CapsuleAnchor,
        lang: Lang,
    ) -> Result<Self, String> {
        let class_name = to_wide("WbmTaskbarPillWindow");
        unsafe {
            let hinstance = GetModuleHandleW(null());
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(pill_wndproc),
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
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                class_name.as_ptr(),
                to_wide("WbmTaskbarPill").as_ptr(),
                WS_POPUP,
                0,
                0,
                88,
                34,
                owner_hwnd,
                null_mut(),
                hinstance,
                null(),
            );
            if hwnd.is_null() {
                return Err("CreateWindowExW(pill) failed".to_string());
            }

            let mut state = Box::new(PillState {
                owner_hwnd,
                snapshots: Vec::new(),
                enabled,
                anchor,
                lang,
                hover: false,
                tracking_mouse: false,
                last_rect: zeroed(),
                last_scale: 1.0,
                last_light_taskbar: is_taskbar_light_theme(),
                last_lang: lang,
            });
            SetWindowLongPtrW(
                hwnd,
                GWLP_USERDATA,
                (&mut *state as *mut PillState) as isize,
            );
            let mut pill = Self { hwnd, state };
            let _ = pill.sync(true);
            Ok(pill)
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) -> PillStatus {
        self.state.enabled = enabled;
        self.sync(true)
    }

    pub fn set_anchor(&mut self, anchor: CapsuleAnchor) -> PillStatus {
        self.state.anchor = anchor;
        self.sync(true)
    }

    pub fn set_lang(&mut self, lang: Lang) -> PillStatus {
        self.state.lang = lang;
        self.sync(true)
    }

    pub fn update_snapshots(&mut self, snapshots: Vec<DeviceSnapshot>) -> PillStatus {
        self.state.snapshots = snapshots;
        self.sync(true)
    }

    pub fn anchor_rect(&self) -> Option<RECT> {
        unsafe {
            if !self.state.enabled || IsWindowVisible(self.hwnd) == 0 {
                return None;
            }
            let mut rc: RECT = zeroed();
            if GetWindowRect(self.hwnd, &mut rc) != 0 {
                Some(rc)
            } else {
                None
            }
        }
    }

    pub fn sync(&mut self, force_redraw: bool) -> PillStatus {
        unsafe { sync_pill_inner(self.hwnd, &mut self.state, force_redraw) }
    }

    pub fn ensure_above_taskbar(&mut self) -> PillStatus {
        unsafe {
            if !self.state.enabled {
                return PillStatus::HiddenTemporarily;
            }
            if is_fullscreen_or_locked() {
                if IsWindowVisible(self.hwnd) != 0 {
                    ShowWindow(self.hwnd, SW_HIDE);
                }
                return PillStatus::HiddenTemporarily;
            }
            if IsWindowVisible(self.hwnd) != 0 {
                let tray_wnd = FindWindowW(to_wide("Shell_TrayWnd").as_ptr(), null());
                if !tray_wnd.is_null() && is_window_above(self.hwnd, tray_wnd) {
                    return PillStatus::Visible;
                }
            }
            sync_pill_inner(self.hwnd, &mut self.state, false)
        }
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

impl Drop for TaskbarPillWindow {
    fn drop(&mut self) {
        self.destroy();
    }
}

unsafe fn sync_pill_inner(hwnd: HWND, state: &mut PillState, force_redraw: bool) -> PillStatus {
    if !state.enabled || is_fullscreen_or_locked() {
        if IsWindowVisible(hwnd) != 0 {
            ShowWindow(hwnd, SW_HIDE);
        }
        return PillStatus::HiddenTemporarily;
    }

    let (rect, scale, tray_wnd) =
        match compute_taskbar_pill_rect(state.anchor, state.snapshots.len()) {
            TaskbarPlacement::Ready(rect, scale, tray_wnd) => (rect, scale, tray_wnd),
            TaskbarPlacement::TemporarilyHidden => {
                if IsWindowVisible(hwnd) != 0 {
                    ShowWindow(hwnd, SW_HIDE);
                }
                return PillStatus::HiddenTemporarily;
            }
            TaskbarPlacement::Unsupported => {
                if IsWindowVisible(hwnd) != 0 {
                    ShowWindow(hwnd, SW_HIDE);
                }
                return PillStatus::UnsupportedTaskbar;
            }
        };

    let light_taskbar = is_taskbar_light_theme();
    let rect_changed = rect.left != state.last_rect.left
        || rect.top != state.last_rect.top
        || rect.right != state.last_rect.right
        || rect.bottom != state.last_rect.bottom;
    let theme_changed = light_taskbar != state.last_light_taskbar;
    let scale_changed = (scale - state.last_scale).abs() > 0.01;
    let lang_changed = state.lang != state.last_lang;
    let was_hidden = IsWindowVisible(hwnd) == 0;

    state.last_rect = rect;
    state.last_scale = scale;
    state.last_light_taskbar = light_taskbar;
    state.last_lang = state.lang;

    if force_redraw || rect_changed || theme_changed || scale_changed || lang_changed || was_hidden
    {
        render_layered_pill(hwnd, state, rect, scale, light_taskbar);
    }

    if was_hidden {
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    place_pill_above_taskbar(hwnd, tray_wnd);
    PillStatus::Visible
}

unsafe fn is_window_above(target: HWND, reference: HWND) -> bool {
    let mut cursor = GetWindow(reference, GW_HWNDPREV);
    let mut steps = 0u32;
    while !cursor.is_null() && steps < 64 {
        if cursor == target {
            return true;
        }
        cursor = GetWindow(cursor, GW_HWNDPREV);
        steps += 1;
    }
    false
}

unsafe fn find_visible_popup_menu() -> HWND {
    let menu = FindWindowW(to_wide("#32768").as_ptr(), null());
    if !menu.is_null() && IsWindowVisible(menu) != 0 {
        menu
    } else {
        null_mut()
    }
}

unsafe fn place_pill_above_taskbar(pill_hwnd: HWND, tray_wnd: HWND) {
    if is_window_above(pill_hwnd, tray_wnd) {
        return;
    }

    let menu_wnd = find_visible_popup_menu();
    if !menu_wnd.is_null() {
        SetWindowPos(
            pill_hwnd,
            menu_wnd,
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
        );
        if is_window_above(pill_hwnd, tray_wnd) {
            return;
        }
    }

    let prev_wnd = GetWindow(tray_wnd, GW_HWNDPREV);
    if !prev_wnd.is_null() {
        SetWindowPos(
            pill_hwnd,
            prev_wnd,
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
        );
        if is_window_above(pill_hwnd, tray_wnd) {
            return;
        }
    }

    if menu_wnd.is_null() {
        SetWindowPos(
            pill_hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
        );
    }
}

enum TaskbarPlacement {
    Ready(RECT, f32, HWND),
    TemporarilyHidden,
    Unsupported,
}

unsafe fn is_fullscreen_or_locked() -> bool {
    let mut state = 0i32;
    if SHQueryUserNotificationState(&mut state) != 0 {
        return false;
    }
    matches!(
        state,
        QUNS_NOT_PRESENT | QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE
    )
}

unsafe fn compute_taskbar_pill_rect(
    anchor: CapsuleAnchor,
    device_count: usize,
) -> TaskbarPlacement {
    let tray_wnd = FindWindowW(to_wide("Shell_TrayWnd").as_ptr(), null());
    if tray_wnd.is_null() || IsWindowVisible(tray_wnd) == 0 {
        return TaskbarPlacement::TemporarilyHidden;
    }
    let mut tray_rc: RECT = zeroed();
    if GetWindowRect(tray_wnd, &mut tray_rc) == 0 {
        return TaskbarPlacement::TemporarilyHidden;
    }
    let tray_w = tray_rc.right - tray_rc.left;
    let tray_h = tray_rc.bottom - tray_rc.top;
    if tray_h > tray_w || tray_w < 200 {
        return TaskbarPlacement::Unsupported;
    }
    if tray_h < 22 {
        return TaskbarPlacement::TemporarilyHidden;
    }

    let monitor = MonitorFromWindow(tray_wnd, MONITOR_DEFAULTTOPRIMARY);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(monitor, &mut mi) != 0 {
        let mon = mi.rcMonitor;
        if tray_rc.top >= mon.bottom - 4 || tray_rc.bottom <= mon.top + 4 {
            return TaskbarPlacement::TemporarilyHidden;
        }
    }

    let dpi = {
        let w_dpi = GetDpiForWindow(tray_wnd);
        if w_dpi > 0 {
            w_dpi as f32
        } else {
            GetDpiForSystem().max(96) as f32
        }
    };
    let scale = dpi / 96.0;

    let tray_h_logical = tray_h as f32 / scale;
    let pill_h_logical = compute_pill_logical_height(tray_h_logical);
    let pill_w_logical = compute_pill_logical_width(device_count);
    let w_px = (pill_w_logical * scale).round() as i32;
    let h_px = (pill_h_logical * scale).round() as i32;
    let gap_px = (LOGICAL_GAP_FROM_TRAY * scale).round() as i32;

    let notify_wnd = FindWindowExW(
        tray_wnd,
        null_mut(),
        to_wide("TrayNotifyWnd").as_ptr(),
        null(),
    );
    let right_anchor = if !notify_wnd.is_null() {
        let mut nrc: RECT = zeroed();
        if GetWindowRect(notify_wnd, &mut nrc) != 0 && nrc.left > tray_rc.left + w_px {
            nrc.left - gap_px
        } else {
            tray_rc.right - gap_px
        }
    } else {
        tray_rc.right - gap_px
    };

    let effective_anchor = resolve_effective_anchor(anchor);
    let max_x = (right_anchor - w_px).max(tray_rc.left + gap_px);
    let x = match effective_anchor {
        CapsuleAnchor::TrayLeft => {
            let min_x = tray_rc.left + gap_px;
            (right_anchor - w_px).clamp(min_x, max_x)
        }
        CapsuleAnchor::TaskbarLeft => {
            let left_pad = if is_win11_widgets_enabled() {
                LOGICAL_WIDGETS_SAFE_PAD
            } else {
                LOGICAL_LEFT_EDGE_PAD
            };
            let base_left = tray_rc.left + (left_pad * scale).round() as i32;
            base_left.min(max_x)
        }
    };
    let y = tray_rc.top + (tray_h - h_px) / 2;

    TaskbarPlacement::Ready(
        RECT {
            left: x,
            top: y,
            right: x + w_px,
            bottom: y + h_px,
        },
        scale,
        tray_wnd,
    )
}

fn compute_pill_logical_height(tray_h_logical: f32) -> f32 {
    (tray_h_logical * 0.72).clamp(20.0, LOGICAL_HEIGHT)
}

pub(crate) fn compute_pill_logical_width(device_count: usize) -> f32 {
    if device_count >= 4 {
        LOGICAL_WIDTH_TWO_COL
    } else {
        LOGICAL_WIDTH_SINGLE_COL
    }
}

fn resolve_effective_anchor(requested: CapsuleAnchor) -> CapsuleAnchor {
    if requested == CapsuleAnchor::TaskbarLeft && is_taskbar_left_aligned() {
        CapsuleAnchor::TrayLeft
    } else {
        requested
    }
}

fn is_taskbar_left_aligned() -> bool {
    if windows_build_number() < 22000 {
        return true;
    }
    read_explorer_advanced_dword("TaskbarAl") == Some(0)
}

fn is_win11_widgets_enabled() -> bool {
    if windows_build_number() < 22000 {
        return false;
    }
    read_explorer_advanced_dword("TaskbarDa").unwrap_or(1) != 0
}

fn windows_build_number() -> u32 {
    static BUILD: OnceLock<u32> = OnceLock::new();
    *BUILD.get_or_init(|| {
        let subkey = to_wide("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
        let name = to_wide("CurrentBuildNumber");
        unsafe {
            let mut key = null_mut();
            if RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                subkey.as_ptr(),
                0,
                KEY_QUERY_VALUE,
                &mut key,
            ) != ERROR_SUCCESS
            {
                return 22000;
            }
            let mut value_type = 0u32;
            let mut buf = [0u16; 32];
            let mut byte_len = (buf.len() * 2) as u32;
            let status = RegQueryValueExW(
                key,
                name.as_ptr(),
                null_mut(),
                &mut value_type,
                buf.as_mut_ptr() as *mut u8,
                &mut byte_len,
            );
            RegCloseKey(key);
            if status == ERROR_SUCCESS && value_type == REG_SZ {
                let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                String::from_utf16_lossy(&buf[..len])
                    .trim()
                    .parse::<u32>()
                    .unwrap_or(22000)
            } else {
                22000
            }
        }
    })
}

fn read_explorer_advanced_dword(value_name: &str) -> Option<u32> {
    let subkey = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced");
    let name = to_wide(value_name);
    unsafe {
        let mut key = null_mut();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut key,
        ) != ERROR_SUCCESS
        {
            return None;
        }
        let mut value_type = 0u32;
        let mut data = 0u32;
        let mut data_len = size_of::<u32>() as u32;
        let status = RegQueryValueExW(
            key,
            name.as_ptr(),
            null_mut(),
            &mut value_type,
            (&mut data as *mut u32) as *mut u8,
            &mut data_len,
        );
        RegCloseKey(key);
        if status == ERROR_SUCCESS && value_type == REG_DWORD {
            Some(data)
        } else {
            None
        }
    }
}

unsafe fn render_layered_pill(
    hwnd: HWND,
    state: &PillState,
    rect: RECT,
    scale: f32,
    light_taskbar: bool,
) {
    let width = (rect.right - rect.left).max(1);
    let height = (rect.bottom - rect.top).max(1);
    let screen_dc = GetDC(null_mut());
    if screen_dc.is_null() {
        return;
    }
    let mem_dc = CreateCompatibleDC(screen_dc);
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
    let bmp = CreateDIBSection(screen_dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if !bmp.is_null() && !bits.is_null() {
        std::ptr::write_bytes(bits as *mut u8, 0, (width * height * 4) as usize);
        let old_bmp = SelectObject(mem_dc, bmp);
        render_to_pargb_surface(width, height, bits as *mut u8, |canvas| {
            paint_pill(
                canvas,
                &state.snapshots,
                width as f32,
                height as f32,
                scale,
                state.hover,
                light_taskbar,
                state.lang,
            );
        });

        let dst = POINT {
            x: rect.left,
            y: rect.top,
        };
        let sz = SIZE {
            cx: width,
            cy: height,
        };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        UpdateLayeredWindow(
            hwnd, screen_dc, &dst, &sz, mem_dc, &src, 0, &blend, ULW_ALPHA,
        );

        SelectObject(mem_dc, old_bmp);
        DeleteObject(bmp);
    }
    DeleteDC(mem_dc);
    ReleaseDC(null_mut(), screen_dc);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_pill(
    canvas: &Canvas,
    snapshots: &[DeviceSnapshot],
    width: f32,
    height: f32,
    s: f32,
    hover: bool,
    light_taskbar: bool,
    lang: Lang,
) {
    canvas.clear(0x0000_0000);

    let palette = if light_taskbar {
        Palette::light()
    } else {
        Palette::dark()
    };
    let any_low = snapshots.iter().any(|snap| {
        snap.is_live()
            && snap.reading.percent.unwrap_or(100) <= 15
            && !matches!(snap.reading.charge, ChargeState::Charging)
    });

    let (bg_col, border_col, icon_col, track_col) = if light_taskbar {
        (
            if hover { 0xD8FF_FFFF } else { 0xA8FF_FFFF },
            if any_low {
                0xB0DC_2626
            } else if hover {
                0x3400_0000
            } else {
                0x1E00_0000
            },
            0xD018_181B,
            0x2000_0000,
        )
    } else {
        (
            if hover { 0x28FF_FFFF } else { 0x16FF_FFFF },
            if any_low {
                0xB8F8_7171
            } else if hover {
                0x3EFF_FFFF
            } else {
                0x24FF_FFFF
            },
            0xE6FF_FFFF,
            0x2BFF_FFFF,
        )
    };

    let inset = 1.0 * s;
    let pill_w = width - inset * 2.0;
    let pill_h = height - inset * 2.0;
    let radius = pill_h * 0.5;

    canvas.fill_rounded_rect(inset, inset, pill_w, pill_h, radius, bg_col);
    canvas.stroke_rounded_rect(
        BoxRect::new(inset, inset, pill_w, pill_h),
        radius,
        1.0 * s,
        border_col,
    );

    let count = snapshots.len().min(MAX_CAPSULE_DEVICES);
    if count == 0 {
        let text_col = if light_taskbar {
            0x9E00_0000
        } else {
            0xB8FF_FFFF
        };
        let font_px = (10.5 * ((height / s) / LOGICAL_HEIGHT).clamp(0.72, 1.0) * s).max(9.0);
        canvas.draw_text(
            lang.no_devices_label(),
            BoxRect::new(8.0 * s, 0.0, width - 16.0 * s, height),
            font_px,
            false,
            HAlign::Center,
            text_col,
        );
        return;
    }

    let cols = if count >= 4 { 2 } else { 1 };
    let rows = count.div_ceil(cols);

    let h_ratio = ((height / s) / LOGICAL_HEIGHT).clamp(0.58, 1.0);
    let (raw_bar_h, raw_gap, raw_icon_sz, pad_x) = match rows {
        1 => (6.5 * h_ratio * s, 0.0, 13.0 * h_ratio * s, 12.0 * s),
        2 => (
            5.0 * h_ratio * s,
            6.2 * h_ratio * s,
            10.2 * h_ratio * s,
            12.0 * s,
        ),
        _ => (
            4.0 * h_ratio * s,
            3.3 * h_ratio * s,
            8.2 * h_ratio * s,
            13.0 * s,
        ),
    };
    let bar_h = raw_bar_h.max(2.6);
    let row_gap = raw_gap.max(if rows > 1 { 2.0 } else { 0.0 });
    let icon_sz = if raw_icon_sz >= 12.0 {
        raw_icon_sz
    } else {
        0.0
    };

    let total_stack_h = rows as f32 * bar_h + (rows.saturating_sub(1)) as f32 * row_gap;
    let start_y = (height - total_stack_h) * 0.5;
    let col_gap = 8.0 * s;
    let inner_w = (width - pad_x * 2.0).max(20.0 * s);
    let col_w = if cols == 2 {
        (inner_w - col_gap) * 0.5
    } else {
        inner_w
    };
    let muted_icon = if light_taskbar {
        0x6000_0000
    } else {
        0x66FF_FFFF
    };

    for (slot, snap) in snapshots.iter().take(count).enumerate() {
        let col = if cols == 2 { slot % 2 } else { 0 };
        let row = if cols == 2 { slot / 2 } else { slot };
        let cell_x = pad_x + col as f32 * (col_w + col_gap);
        let bar_y = start_y + row as f32 * (bar_h + row_gap);
        let accent = palette.level_color(
            snap.reading.percent,
            snap.reading.charge,
            &snap.reading.status,
        );

        let bar_x = if icon_sz > 0.0 {
            let icon_x = cell_x;
            let icon_y = bar_y + (bar_h - icon_sz) * 0.5;
            canvas.draw_device_icon(
                snap.kind,
                icon_x,
                icon_y,
                icon_sz,
                if snap.is_live() { icon_col } else { muted_icon },
            );
            icon_x + icon_sz + 4.0 * s
        } else {
            let dot = bar_h;
            canvas.fill_ellipse(
                cell_x,
                bar_y,
                dot,
                dot,
                if snap.is_live() { accent } else { muted_icon },
            );
            cell_x + dot + 3.5 * s
        };

        let is_charging = matches!(snap.reading.charge, ChargeState::Charging);
        let bolt_sz = (bar_h * 1.85).clamp(6.5 * s, 10.5 * s);
        let bolt_gap = 2.0 * s;
        let bar_w = if is_charging {
            (cell_x + col_w - bar_x - bolt_sz - bolt_gap).max(10.0 * s)
        } else {
            (cell_x + col_w - bar_x).max(12.0 * s)
        };
        canvas.fill_rounded_rect(bar_x, bar_y, bar_w, bar_h, bar_h * 0.5, track_col);

        if let Some(pct) = snap.display_percent() {
            let frac = (pct as f32 / 100.0).clamp(0.0, 1.0);
            let fill_w = (bar_w * frac).max(bar_h);
            let fill_col = if snap.is_live() {
                accent
            } else if light_taskbar {
                0x4500_0000
            } else {
                0x48FF_FFFF
            };
            canvas.fill_rounded_rect(bar_x, bar_y, fill_w, bar_h, bar_h * 0.5, fill_col);
        }

        if is_charging {
            let bolt_x = bar_x + bar_w + bolt_gap;
            let bolt_y = bar_y + (bar_h - bolt_sz) * 0.5;
            canvas.draw_bolt_icon(bolt_x, bolt_y, bolt_sz, palette.accent_charging);
        }
    }
}

unsafe extern "system" fn pill_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PillState;
    if state_ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *state_ptr;

    match msg {
        WM_SETCURSOR => {
            SetCursor(LoadCursorW(null_mut(), IDC_HAND));
            1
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
            if !state.hover {
                state.hover = true;
                let _ = sync_pill_inner(hwnd, state, true);
            }
            0
        }
        WM_MOUSELEAVE => {
            state.tracking_mouse = false;
            if state.hover {
                state.hover = false;
                let _ = sync_pill_inner(hwnd, state, true);
            }
            0
        }
        WM_LBUTTONUP => {
            PostMessageW(state.owner_hwnd, WM_APP_PILL_CLICK, 0, 0);
            0
        }
        WM_RBUTTONUP => {
            PostMessageW(state.owner_hwnd, WM_APP_PILL_RCLICK, 0, 0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn to_wide(text: &str) -> Vec<u16> {
    OsStr::new(text)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pill_height_scales_cleanly_across_taskbar_heights() {
        assert!((compute_pill_logical_height(48.0) - 34.0).abs() < 0.01);
        assert!((compute_pill_logical_height(40.0) - 28.8).abs() < 0.05);
        assert!((compute_pill_logical_height(30.0) - 21.6).abs() < 0.05);
        assert!((compute_pill_logical_height(24.0) - 20.0).abs() < 0.01);
    }

    #[test]
    fn pill_width_switches_to_two_columns_at_four_devices() {
        assert!((compute_pill_logical_width(1) - 88.0).abs() < 0.01);
        assert!((compute_pill_logical_width(3) - 88.0).abs() < 0.01);
        assert!((compute_pill_logical_width(4) - 140.0).abs() < 0.01);
        assert!((compute_pill_logical_width(6) - 140.0).abs() < 0.01);
    }
}

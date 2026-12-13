use super::gdiplus::{render_to_pargb_surface, BoxRect, Canvas};
use super::theme::{is_taskbar_light_theme, Palette};
use crate::model::{ChargeState, DeviceSnapshot};
use std::ffi::{c_void, OsStr};
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW,
    MonitorFromWindow, ReleaseDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows_sys::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_BUSY, QUNS_NOT_PRESENT, QUNS_PRESENTATION_MODE,
    QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, FindWindowExW, FindWindowW, GetCursorPos,
    GetWindowLongPtrW, GetWindowRect, IsWindowVisible, LoadCursorW, PostMessageW, RegisterClassExW,
    SetCursor, SetWindowLongPtrW, SetWindowPos, ShowWindow, UpdateLayeredWindow, GWLP_USERDATA,
    HWND_TOPMOST, IDC_ARROW, IDC_HAND, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE,
    SW_SHOWNOACTIVATE, ULW_ALPHA, WM_CAPTURECHANGED, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_RBUTTONUP, WM_SETCURSOR, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

pub const WM_APP_PILL_CLICK: u32 = 0x8000 + 31;
pub const WM_APP_PILL_RCLICK: u32 = 0x8000 + 32;
pub const WM_APP_PILL_OFFSET_CHANGED: u32 = 0x8000 + 33;

const LOGICAL_WIDTH: f32 = 88.0;
const LOGICAL_HEIGHT: f32 = 34.0;
const LOGICAL_GAP_FROM_TRAY: f32 = 8.0;

struct PillState {
    owner_hwnd: HWND,
    snapshots: Vec<DeviceSnapshot>,
    enabled: bool,
    hover: bool,
    tracking_mouse: bool,
    offset_x: i32,
    dragging: bool,
    did_drag: bool,
    drag_start_cursor_x: i32,
    drag_start_offset_x: i32,
    last_rect: RECT,
    last_scale: f32,
    last_light_taskbar: bool,
}

pub struct TaskbarPillWindow {
    hwnd: HWND,
    state: Box<PillState>,
}

impl TaskbarPillWindow {
    pub fn create(owner_hwnd: HWND, enabled: bool, offset_x: i32) -> Result<Self, String> {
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
                hover: false,
                tracking_mouse: false,
                offset_x,
                dragging: false,
                did_drag: false,
                drag_start_cursor_x: 0,
                drag_start_offset_x: offset_x,
                last_rect: zeroed(),
                last_scale: 1.0,
                last_light_taskbar: is_taskbar_light_theme(),
            });
            SetWindowLongPtrW(
                hwnd,
                GWLP_USERDATA,
                (&mut *state as *mut PillState) as isize,
            );
            let mut pill = Self { hwnd, state };
            pill.sync(true);
            Ok(pill)
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.state.enabled = enabled;
        self.sync(true);
    }

    pub fn update_snapshots(&mut self, snapshots: Vec<DeviceSnapshot>) {
        self.state.snapshots = snapshots;
        self.sync(true);
    }

    pub fn offset_x(&self) -> i32 {
        self.state.offset_x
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

    pub fn sync(&mut self, force_redraw: bool) {
        unsafe {
            sync_pill_inner(self.hwnd, &mut self.state, force_redraw);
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

unsafe fn sync_pill_inner(hwnd: HWND, state: &mut PillState, force_redraw: bool) {
    if !state.enabled || is_fullscreen_or_locked() {
        if IsWindowVisible(hwnd) != 0 {
            ShowWindow(hwnd, SW_HIDE);
        }
        return;
    }

    let Some((rect, scale)) = compute_taskbar_pill_rect(state.offset_x) else {
        if IsWindowVisible(hwnd) != 0 {
            ShowWindow(hwnd, SW_HIDE);
        }
        return;
    };

    let light_taskbar = is_taskbar_light_theme();
    let rect_changed = rect.left != state.last_rect.left
        || rect.top != state.last_rect.top
        || rect.right != state.last_rect.right
        || rect.bottom != state.last_rect.bottom;
    let theme_changed = light_taskbar != state.last_light_taskbar;
    let scale_changed = (scale - state.last_scale).abs() > 0.01;
    let was_hidden = IsWindowVisible(hwnd) == 0;

    state.last_rect = rect;
    state.last_scale = scale;
    state.last_light_taskbar = light_taskbar;

    if force_redraw || rect_changed || theme_changed || scale_changed || was_hidden {
        render_layered_pill(hwnd, state, rect, scale, light_taskbar);
    }

    if was_hidden {
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    SetWindowPos(
        hwnd,
        HWND_TOPMOST,
        0,
        0,
        0,
        0,
        SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
    );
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

unsafe fn compute_taskbar_pill_rect(offset_x: i32) -> Option<(RECT, f32)> {
    let tray_wnd = FindWindowW(to_wide("Shell_TrayWnd").as_ptr(), null());
    if tray_wnd.is_null() || IsWindowVisible(tray_wnd) == 0 {
        return None;
    }
    let mut tray_rc: RECT = zeroed();
    if GetWindowRect(tray_wnd, &mut tray_rc) == 0 {
        return None;
    }
    let tray_w = tray_rc.right - tray_rc.left;
    let tray_h = tray_rc.bottom - tray_rc.top;
    if tray_w < 200 || tray_h < 24 {
        return None;
    }

    let monitor = MonitorFromWindow(tray_wnd, MONITOR_DEFAULTTOPRIMARY);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(monitor, &mut mi) != 0 {
        let mon = mi.rcMonitor;
        if tray_rc.top >= mon.bottom - 4 || tray_rc.bottom <= mon.top + 4 {
            return None;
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
    let pill_h_logical = LOGICAL_HEIGHT.min((tray_h_logical - 10.0).max(24.0));
    let w_px = (LOGICAL_WIDTH * scale).round() as i32;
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

    let offset_px = (offset_x as f32 * scale).round() as i32;
    let min_x = tray_rc.left + gap_px;
    let max_x = (right_anchor - w_px).max(min_x);
    let x = (right_anchor - w_px - offset_px).clamp(min_x, max_x);
    let y = tray_rc.top + (tray_h - h_px) / 2;

    Some((
        RECT {
            left: x,
            top: y,
            right: x + w_px,
            bottom: y + h_px,
        },
        scale,
    ))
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

fn paint_pill(
    canvas: &Canvas,
    snapshots: &[DeviceSnapshot],
    width: f32,
    height: f32,
    s: f32,
    hover: bool,
    light_taskbar: bool,
) {
    canvas.clear(0x0000_0000);

    let palette = if light_taskbar {
        Palette::light()
    } else {
        Palette::dark()
    };
    let any_low = snapshots.iter().any(|snap| {
        snap.is_live()
            && snap.reading.percent.unwrap_or(100) <= 20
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

    let count = snapshots.len().min(4);
    if count == 0 {
        let bar_w = pill_w * 0.54;
        let bar_h = 5.0 * s;
        let bx = (width - bar_w) * 0.5;
        let by = (height - bar_h) * 0.5;
        canvas.fill_rounded_rect(bx, by, bar_w, bar_h, bar_h * 0.5, track_col);
        return;
    }

    let (bar_h, row_gap, icon_sz, left_pad, right_pad) = match count {
        1 => (6.5 * s, 0.0, 13.0 * s, 12.0 * s, 12.0 * s),
        2 => (5.0 * s, 6.2 * s, 10.2 * s, 11.5 * s, 11.5 * s),
        3 => (4.0 * s, 3.3 * s, 8.2 * s, 11.0 * s, 11.0 * s),
        _ => (3.2 * s, 2.5 * s, 0.0, 12.0 * s, 12.0 * s),
    };

    let total_stack_h = count as f32 * bar_h + (count.saturating_sub(1)) as f32 * row_gap;
    let start_y = (height - total_stack_h) * 0.5;

    for (idx, snap) in snapshots.iter().take(count).enumerate() {
        let bar_y = start_y + idx as f32 * (bar_h + row_gap);
        let accent = palette.level_color(
            snap.reading.percent,
            snap.reading.charge,
            &snap.reading.status,
        );
        let muted_icon = if light_taskbar {
            0x6000_0000
        } else {
            0x66FF_FFFF
        };

        let bar_x = if icon_sz > 0.0 {
            let icon_x = left_pad;
            let icon_y = bar_y + (bar_h - icon_sz) * 0.5;
            canvas.draw_device_icon(
                snap.kind,
                icon_x,
                icon_y,
                icon_sz,
                if snap.is_live() { icon_col } else { muted_icon },
            );
            icon_x + icon_sz + 4.5 * s
        } else {
            let dot = bar_h;
            canvas.fill_ellipse(
                left_pad,
                bar_y,
                dot,
                dot,
                if snap.is_live() { accent } else { muted_icon },
            );
            left_pad + dot + 4.0 * s
        };

        let bar_w = (width - bar_x - right_pad).max(12.0 * s);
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

        if matches!(snap.reading.charge, ChargeState::Charging) {
            let dot = (bar_h * 0.85).max(3.0 * s);
            canvas.fill_ellipse(
                bar_x + bar_w - dot,
                bar_y + (bar_h - dot) * 0.5,
                dot,
                dot,
                0xFFFF_FFFF,
            );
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
                sync_pill_inner(hwnd, state, true);
            }
            if state.dragging {
                let mut pt: POINT = zeroed();
                if GetCursorPos(&mut pt) != 0 {
                    let delta_px = state.drag_start_cursor_x - pt.x;
                    if delta_px.abs() >= (6.0 * state.last_scale) as i32 {
                        state.did_drag = true;
                    }
                    if state.did_drag {
                        let delta_logical = (delta_px as f32 / state.last_scale).round() as i32;
                        state.offset_x = (state.drag_start_offset_x + delta_logical).clamp(0, 1200);
                        sync_pill_inner(hwnd, state, false);
                    }
                }
            }
            0
        }
        WM_MOUSELEAVE => {
            state.tracking_mouse = false;
            if state.hover && !state.dragging {
                state.hover = false;
                sync_pill_inner(hwnd, state, true);
            }
            0
        }
        WM_LBUTTONDOWN => {
            let mut pt: POINT = zeroed();
            if GetCursorPos(&mut pt) != 0 {
                state.dragging = true;
                state.did_drag = false;
                state.drag_start_cursor_x = pt.x;
                state.drag_start_offset_x = state.offset_x;
                SetCapture(hwnd);
            }
            0
        }
        WM_LBUTTONUP => {
            let was_drag = state.did_drag;
            if state.dragging {
                state.dragging = false;
                state.did_drag = false;
                ReleaseCapture();
            }
            if was_drag {
                PostMessageW(
                    state.owner_hwnd,
                    WM_APP_PILL_OFFSET_CHANGED,
                    state.offset_x as usize,
                    0,
                );
            } else {
                PostMessageW(state.owner_hwnd, WM_APP_PILL_CLICK, 0, 0);
            }
            0
        }
        WM_CAPTURECHANGED => {
            state.dragging = false;
            state.did_drag = false;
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

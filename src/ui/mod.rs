mod flyout;
mod gdiplus;
mod pill;
mod theme;
mod tray;

use crate::autostart;
use crate::config::{AppConfig, CapsuleAnchor, DeviceSortOrder, DisplayMode};
use crate::hid::format_hid_scan_report;
use crate::hid::win32::enumerate_hid;
use crate::i18n::{Lang, LanguagePref};
use crate::model::{sort_snapshots, DeviceSnapshot};
use crate::monitor::{AlertEvent, MonitorEngine};
use crate::registry::DeviceRegistry;
use crate::updater::{self, ApplyOutcome, ReleaseInfo};
use flyout::{
    FlyoutViewModel, FlyoutWindow, WM_APP_FLYOUT_APPLY_UPDATE, WM_APP_FLYOUT_CYCLE_INTERVAL,
    WM_APP_FLYOUT_HIDDEN, WM_APP_FLYOUT_REFRESH, WM_APP_FLYOUT_TOGGLE_AUTOSTART,
};
use gdiplus::GdiPlusSession;
use pill::{PillStatus, TaskbarPillWindow, WM_APP_PILL_CLICK, WM_APP_PILL_RCLICK};
use std::ffi::OsStr;
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Instant;
use tray::{
    TrayIcon, CMD_CHECK_OR_APPLY_UPDATE, CMD_EXIT, CMD_INTERVAL_120, CMD_INTERVAL_300,
    CMD_INTERVAL_60, CMD_INTERVAL_600, CMD_LANG_AUTO, CMD_LANG_EN, CMD_LANG_ZH,
    CMD_MODE_CAPSULE_LEFT, CMD_MODE_CAPSULE_TRAY, CMD_MODE_TRAY, CMD_OPEN_FLYOUT, CMD_REFRESH_NOW,
    CMD_RELOAD_CONFIG, CMD_REQUEST_DEVICE, CMD_SORT_CATEGORY, CMD_SORT_LOWEST,
    CMD_TOGGLE_AUTOSTART, CMD_TOGGLE_AUTO_UPDATE, CMD_TOGGLE_BLUETOOTH, CMD_TOGGLE_NOTIFY,
    CMD_TOGGLE_PAUSE_FULLSCREEN,
};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, GetCurrentThread, SetProcessWorkingSetSize,
    SetThreadInformation, ThreadPowerThrottling, THREAD_POWER_THROTTLING_CURRENT_VERSION,
    THREAD_POWER_THROTTLING_EXECUTION_SPEED, THREAD_POWER_THROTTLING_STATE,
};
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows_sys::Win32::UI::HiDpi::{
    GetDpiForSystem, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_BUSY, QUNS_NOT_PRESENT, QUNS_PRESENTATION_MODE,
    QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowW, GetMessageW,
    GetWindowLongPtrW, GetWindowThreadProcessId, KillTimer, MessageBoxW, PostMessageW,
    PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SetTimer, SetWindowLongPtrW,
    TranslateMessage, EVENT_OBJECT_LOCATIONCHANGE, EVENT_SYSTEM_FOREGROUND, GWLP_USERDATA,
    HWND_BROADCAST, IDYES, MB_ICONINFORMATION, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, MSG,
    OBJID_WINDOW, WINEVENT_OUTOFCONTEXT, WM_CONTEXTMENU, WM_DESTROY, WM_DEVICECHANGE,
    WM_DISPLAYCHANGE, WM_LBUTTONUP, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSEXW,
    WS_OVERLAPPED,
};

const WM_APP_TRAY: u32 = 0x8000 + 1;
const WM_APP_POLL_DONE: u32 = 0x8000 + 2;
const WM_APP_UPDATE_CHECK_DONE: u32 = 0x8000 + 3;
const WM_APP_UPDATE_APPLY_DONE: u32 = 0x8000 + 4;
const WM_APP_FOREGROUND_CHANGED: u32 = 0x8000 + 5;
const WM_APP_TASKBAR_MOVED: u32 = 0x8000 + 6;

static CONTROLLER_HWND_GLOBAL: AtomicUsize = AtomicUsize::new(0);

const TIMER_POLL_ID: usize = 1;
const TIMER_DEVICE_DEBOUNCE_ID: usize = 2;
const TIMER_TEMP_TRAY_ID: usize = 3;
const TIMER_PILL_SYNC_ID: usize = 4;
const TIMER_PILL_WATCHDOG_ID: usize = 5;
const DBT_DEVNODES_CHANGED: usize = 0x0007;
const DBT_DEVICEARRIVAL: usize = 0x8000;
const DBT_DEVICEREMOVECOMPLETE: usize = 0x8004;
const WM_POWERBROADCAST: u32 = 0x0218;
const PBT_APMRESUMESUSPEND: usize = 0x0007;
const PBT_APMRESUMEAUTOMATIC: usize = 0x0012;
const WM_DWMCOLORIZATIONCOLORCHANGED: u32 = 0x0320;
const FLYOUT_STALE_REFRESH_SECS: u64 = 30;
const DEVICE_REQUEST_BASE_URL: &str =
    "https://github.com/moeyui1/wireless-battery-monitor/issues/new?template=device_request.yml";
const MAX_PREFILL_URL_LEN: usize = 2000;

enum WorkerCmd {
    Poll {
        low_threshold: u8,
        critical_threshold: u8,
        rescan_devices: bool,
        include_bluetooth: bool,
        sleep_hide_after_secs: u64,
    },
    ReloadRegistry(DeviceRegistry),
    Shutdown,
}

#[derive(Default)]
struct SharedPollResult {
    snapshots: Vec<DeviceSnapshot>,
    alerts: Vec<AlertEvent>,
    update_check: Option<(bool, Result<Option<ReleaseInfo>, String>)>,
    update_apply: Option<Result<ApplyOutcome, String>>,
}

struct AppController {
    hwnd: HWND,
    tray: TrayIcon,
    flyout: FlyoutWindow,
    pill: TaskbarPillWindow,
    taskbar_loc_hook: HWINEVENTHOOK,
    tray_fallback_active: bool,
    context_menu_open: bool,
    config: AppConfig,
    shared: Arc<Mutex<SharedPollResult>>,
    worker_tx: mpsc::Sender<WorkerCmd>,
    is_refreshing: bool,
    pending_poll: bool,
    pending_rescan: bool,
    snapshots: Vec<DeviceSnapshot>,
    msg_taskbar_created: u32,
    msg_activate: u32,
    initial_trim_done: bool,
    missed_poll_while_paused: bool,
    missed_rescan_while_paused: bool,
    last_poll_completed_at: Option<Instant>,
    available_update: Option<ReleaseInfo>,
    update_check_in_flight: bool,
    update_apply_in_flight: bool,
    last_update_check: Option<Instant>,
}

impl AppController {
    fn lang(&self) -> Lang {
        Lang::resolve(self.config.language)
    }

    fn show_notification(&mut self, title: &str, body: &str, critical: bool) {
        if self.tray.show_notification(title, body, critical) {
            unsafe {
                SetTimer(self.hwnd, TIMER_TEMP_TRAY_ID, 10_000, None);
            }
        }
    }

    fn wants_tray_icon(&self) -> bool {
        self.config.display_mode == DisplayMode::TrayIcon || self.tray_fallback_active
    }

    fn reconcile_pill_status(&mut self, status: PillStatus) {
        if self.config.display_mode != DisplayMode::Capsule {
            self.tray_fallback_active = false;
            return;
        }
        let need_fallback = status == PillStatus::UnsupportedTaskbar;
        if need_fallback != self.tray_fallback_active {
            self.tray_fallback_active = need_fallback;
            if need_fallback {
                let dpi = unsafe { GetDpiForSystem().max(96) };
                self.tray.add_or_update(&self.snapshots, dpi, self.lang());
            } else {
                self.tray.remove();
            }
        }
    }

    fn set_capsule_mode(&mut self, anchor: CapsuleAnchor) {
        self.config.display_mode = DisplayMode::Capsule;
        self.config.capsule_anchor = anchor;
        let _ = self.config.save();
        self.tray_fallback_active = false;
        self.tray.remove();
        let _ = self.pill.set_anchor(anchor);
        let status = self.pill.set_enabled(true);
        self.reconcile_pill_status(status);
    }

    fn set_tray_mode(&mut self) {
        self.config.display_mode = DisplayMode::TrayIcon;
        self.tray_fallback_active = false;
        let _ = self.config.save();
        let _ = self.pill.set_enabled(false);
        let dpi = unsafe { GetDpiForSystem().max(96) };
        self.tray.add_or_update(&self.snapshots, dpi, self.lang());
    }

    fn reattach_taskbar_hook(&mut self) {
        unsafe {
            if !self.taskbar_loc_hook.is_null() {
                UnhookWinEvent(self.taskbar_loc_hook);
                self.taskbar_loc_hook = null_mut();
            }
            self.taskbar_loc_hook = install_taskbar_location_hook();
        }
    }

    fn build_view_model(&self) -> FlyoutViewModel {
        FlyoutViewModel {
            snapshots: self.snapshots.clone(),
            is_refreshing: self.is_refreshing,
            poll_interval_secs: self.config.poll_interval_secs,
            autostart_enabled: autostart::is_enabled(),
            lang: self.lang(),
            update_available_tag: self
                .available_update
                .as_ref()
                .map(|info| info.tag_name.clone()),
            is_updating: self.update_apply_in_flight,
        }
    }

    fn trigger_poll(&mut self, rescan_devices: bool) {
        if self.is_refreshing {
            self.pending_poll = true;
            self.pending_rescan |= rescan_devices;
            return;
        }
        self.is_refreshing = true;
        self.flyout.update(self.build_view_model());
        let _ = self.worker_tx.send(WorkerCmd::Poll {
            low_threshold: self.config.low_battery_threshold,
            critical_threshold: self.config.critical_battery_threshold,
            rescan_devices,
            include_bluetooth: self.config.monitor_bluetooth,
            sleep_hide_after_secs: self.config.sleep_hide_after_secs,
        });
    }

    fn refresh_on_flyout_open(&mut self) {
        if self.missed_poll_while_paused {
            let rescan = self.missed_rescan_while_paused;
            self.missed_poll_while_paused = false;
            self.missed_rescan_while_paused = false;
            self.trigger_poll(rescan);
            return;
        }
        if self.is_refreshing {
            return;
        }
        let is_stale = self
            .last_poll_completed_at
            .is_none_or(|ts| ts.elapsed().as_secs() >= FLYOUT_STALE_REFRESH_SECS);
        if is_stale {
            self.trigger_poll(true);
        }
    }

    fn set_poll_interval(&mut self, secs: u64) {
        self.config.poll_interval_secs = secs;
        let _ = self.config.save();
        unsafe {
            SetTimer(self.hwnd, TIMER_POLL_ID, (secs * 1000) as u32, None);
        }
        self.flyout.update(self.build_view_model());
    }

    fn cycle_poll_interval(&mut self) {
        let next = match self.config.poll_interval_secs {
            0..=60 => 120,
            61..=120 => 300,
            121..=300 => 600,
            _ => 60,
        };
        self.set_poll_interval(next);
    }

    fn toggle_autostart(&mut self) {
        let next = !autostart::is_enabled();
        let _ = autostart::set_enabled(next);
        self.flyout.update(self.build_view_model());
    }

    fn open_device_support_request(&mut self) {
        let scan_text = format_hid_scan_report(&enumerate_hid());
        let copied = unsafe { flyout::copy_text_to_clipboard(self.hwnd, &scan_text) };
        let (url, prefilled) = build_device_request_url(&scan_text);
        updater::open_url(&url);
        if copied {
            let lang = self.lang();
            self.show_notification(
                lang.notify_device_request_title(),
                lang.notify_device_request_body(prefilled),
                false,
            );
        }
    }

    fn reload_device_registry(&mut self) {
        let (registry, report) = DeviceRegistry::load_with_diagnostics();
        let _ = self.worker_tx.send(WorkerCmd::ReloadRegistry(registry));
        if !report.errors.is_empty() {
            let first = &report.errors[0];
            let lang = self.lang();
            self.show_notification(lang.notify_config_error_title(), first, true);
        }
        self.trigger_poll(true);
    }

    fn set_language(&mut self, pref: LanguagePref) {
        self.config.language = pref;
        let _ = self.config.save();
        let lang = self.lang();
        let status = self.pill.set_lang(lang);
        self.reconcile_pill_status(status);
        if self.wants_tray_icon() {
            let dpi = unsafe { GetDpiForSystem().max(96) };
            self.tray.add_or_update(&self.snapshots, dpi, lang);
        }
        self.flyout.update(self.build_view_model());
    }

    fn set_sort_order(&mut self, order: DeviceSortOrder) {
        if self.config.sort_order == order {
            return;
        }
        self.config.sort_order = order;
        let _ = self.config.save();
        sort_snapshots(&mut self.snapshots, order);
        let pill_status = self.pill.update_snapshots(self.snapshots.clone());
        self.reconcile_pill_status(pill_status);
        if self.wants_tray_icon() {
            let dpi = unsafe { GetDpiForSystem().max(96) };
            self.tray.add_or_update(&self.snapshots, dpi, self.lang());
        }
        self.flyout.update(self.build_view_model());
    }

    fn trigger_update_check(&mut self, manual: bool) {
        if self.update_check_in_flight || self.update_apply_in_flight {
            return;
        }
        if !manual {
            if !self.config.auto_check_updates {
                return;
            }
            if self
                .last_update_check
                .is_some_and(|ts| ts.elapsed().as_secs() < 600)
            {
                return;
            }
        }
        self.update_check_in_flight = true;
        self.last_update_check = Some(Instant::now());
        let shared = Arc::clone(&self.shared);
        let hwnd_raw = self.hwnd as usize;
        let _ = thread::Builder::new()
            .name("wbm-update-check".to_string())
            .stack_size(128 * 1024)
            .spawn(move || {
                enable_thread_efficiency_mode();
                let result = updater::check_latest_release();
                {
                    let mut guard = shared.lock().unwrap_or_else(|e| e.into_inner());
                    guard.update_check = Some((manual, result));
                }
                unsafe {
                    PostMessageW(hwnd_raw as HWND, WM_APP_UPDATE_CHECK_DONE, 0, 0);
                }
            });
    }

    fn on_update_check_done(&mut self) {
        self.update_check_in_flight = false;
        let outcome = {
            let mut guard = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            guard.update_check.take()
        };
        let Some((manual, result)) = outcome else {
            return;
        };
        let lang = self.lang();
        match result {
            Ok(Some(info)) => {
                self.available_update = Some(info);
                self.flyout.update(self.build_view_model());
                if manual {
                    self.prompt_and_apply_update();
                }
            }
            Ok(None) => {
                self.available_update = None;
                self.flyout.update(self.build_view_model());
                if manual {
                    self.show_notification(
                        lang.notify_up_to_date_title(),
                        &lang.notify_up_to_date_body(env!("CARGO_PKG_VERSION")),
                        false,
                    );
                }
            }
            Err(err) => {
                if manual {
                    self.show_notification(lang.notify_update_error_title(), &err, true);
                }
            }
        }
    }

    fn prompt_and_apply_update(&mut self) {
        if self.update_apply_in_flight {
            return;
        }
        let Some(release) = self.available_update.clone() else {
            return;
        };
        self.flyout.hide();
        let lang = self.lang();
        let title = to_wide(lang.update_confirm_title());
        let body = to_wide(&lang.update_confirm_body(
            env!("CARGO_PKG_VERSION"),
            &release.tag_name,
            &release.notes_preview,
        ));
        let answer = unsafe {
            MessageBoxW(
                null_mut(),
                body.as_ptr(),
                title.as_ptr(),
                MB_YESNO | MB_ICONINFORMATION | MB_SETFOREGROUND | MB_TOPMOST,
            )
        };
        if answer != IDYES {
            return;
        }

        self.update_apply_in_flight = true;
        self.flyout.update(self.build_view_model());
        self.flyout.show_near(self.tray.anchor_rect());

        let shared = Arc::clone(&self.shared);
        let hwnd_raw = self.hwnd as usize;
        let _ = thread::Builder::new()
            .name("wbm-update-apply".to_string())
            .stack_size(256 * 1024)
            .spawn(move || {
                let result = updater::apply_update(&release);
                {
                    let mut guard = shared.lock().unwrap_or_else(|e| e.into_inner());
                    guard.update_apply = Some(result);
                }
                unsafe {
                    PostMessageW(hwnd_raw as HWND, WM_APP_UPDATE_APPLY_DONE, 0, 0);
                }
            });
    }

    fn on_update_apply_done(&mut self) {
        self.update_apply_in_flight = false;
        let outcome = {
            let mut guard = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            guard.update_apply.take()
        };
        let Some(result) = outcome else {
            return;
        };
        let lang = self.lang();
        match result {
            Ok(ApplyOutcome::Restarting) => unsafe {
                self.tray.remove();
                self.pill.destroy();
                self.flyout.destroy();
                DestroyWindow(self.hwnd);
            },
            Ok(ApplyOutcome::OpenedReleasePage) => {
                self.flyout.update(self.build_view_model());
                let tag = self
                    .available_update
                    .as_ref()
                    .map(|r| r.tag_name.as_str())
                    .unwrap_or("");
                self.show_notification(
                    lang.update_confirm_title(),
                    &lang.notify_opened_release_body(tag),
                    false,
                );
            }
            Err(err) => {
                self.flyout.update(self.build_view_model());
                self.show_notification(lang.notify_update_error_title(), &err, true);
            }
        }
    }

    fn toggle_flyout(&mut self, anchor: Option<RECT>) {
        if self.flyout.is_visible() {
            self.flyout.hide();
            trim_working_set();
        } else if !self.flyout.recently_hidden() {
            self.flyout.update(self.build_view_model());
            self.flyout
                .show_near(anchor.or_else(|| self.tray.anchor_rect()));
            self.refresh_on_flyout_open();
            self.trigger_update_check(false);
        }
    }

    fn open_flyout(&mut self) {
        self.flyout.update(self.build_view_model());
        let anchor = self.pill.anchor_rect().or_else(|| self.tray.anchor_rect());
        self.flyout.show_near(anchor);
        self.refresh_on_flyout_open();
        self.trigger_update_check(false);
    }

    fn show_context_menu(&mut self, anchor_top_y: Option<i32>) {
        self.flyout.hide();
        let avail_tag = self
            .available_update
            .as_ref()
            .map(|info| info.tag_name.as_str());
        self.context_menu_open = true;
        let cmd = self.tray.show_context_menu(
            &self.config,
            autostart::is_enabled(),
            self.lang(),
            avail_tag,
            anchor_top_y,
        );
        self.context_menu_open = false;
        match cmd {
            CMD_OPEN_FLYOUT => self.open_flyout(),
            CMD_REFRESH_NOW => self.trigger_poll(true),
            CMD_RELOAD_CONFIG => self.reload_device_registry(),
            CMD_CHECK_OR_APPLY_UPDATE => {
                if self.available_update.is_some() {
                    self.prompt_and_apply_update();
                } else {
                    self.trigger_update_check(true);
                }
            }
            CMD_INTERVAL_60 => self.set_poll_interval(60),
            CMD_INTERVAL_120 => self.set_poll_interval(120),
            CMD_INTERVAL_300 => self.set_poll_interval(300),
            CMD_INTERVAL_600 => self.set_poll_interval(600),
            CMD_LANG_AUTO => self.set_language(LanguagePref::Auto),
            CMD_LANG_EN => self.set_language(LanguagePref::En),
            CMD_LANG_ZH => self.set_language(LanguagePref::Zh),
            CMD_MODE_CAPSULE_TRAY => self.set_capsule_mode(CapsuleAnchor::TrayLeft),
            CMD_MODE_CAPSULE_LEFT => self.set_capsule_mode(CapsuleAnchor::TaskbarLeft),
            CMD_MODE_TRAY => self.set_tray_mode(),
            CMD_SORT_CATEGORY => self.set_sort_order(DeviceSortOrder::Category),
            CMD_SORT_LOWEST => self.set_sort_order(DeviceSortOrder::LowestBattery),
            CMD_TOGGLE_BLUETOOTH => {
                self.config.monitor_bluetooth = !self.config.monitor_bluetooth;
                let _ = self.config.save();
                self.trigger_poll(false);
            }
            CMD_TOGGLE_PAUSE_FULLSCREEN => {
                self.config.pause_on_fullscreen = !self.config.pause_on_fullscreen;
                let _ = self.config.save();
            }
            CMD_TOGGLE_AUTO_UPDATE => {
                self.config.auto_check_updates = !self.config.auto_check_updates;
                let _ = self.config.save();
            }
            CMD_TOGGLE_NOTIFY => {
                self.config.low_battery_notify = !self.config.low_battery_notify;
                let _ = self.config.save();
            }
            CMD_TOGGLE_AUTOSTART => self.toggle_autostart(),
            CMD_REQUEST_DEVICE => self.open_device_support_request(),
            CMD_EXIT => unsafe {
                self.tray.remove();
                self.pill.destroy();
                self.flyout.destroy();
                DestroyWindow(self.hwnd);
            },
            _ => {}
        }
    }

    fn on_poll_done(&mut self) {
        self.is_refreshing = false;
        self.last_poll_completed_at = Some(Instant::now());
        let (mut snapshots, alerts) = {
            let mut guard = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            (guard.snapshots.clone(), std::mem::take(&mut guard.alerts))
        };
        sort_snapshots(&mut snapshots, self.config.sort_order);
        self.snapshots = snapshots;

        let dpi = unsafe { GetDpiForSystem().max(96) };
        let lang = self.lang();
        let pill_status = self.pill.update_snapshots(self.snapshots.clone());
        self.reconcile_pill_status(pill_status);
        if self.wants_tray_icon() {
            self.tray.add_or_update(&self.snapshots, dpi, lang);
        }
        self.flyout.update(self.build_view_model());

        if self.config.low_battery_notify {
            for alert in alerts {
                let title = lang.notify_low_title(alert.critical);
                let body = lang.notify_low_body(&alert.device_name, alert.percent);
                self.show_notification(title, &body, alert.critical);
            }
        }
        if self.pending_poll {
            let rescan = self.pending_rescan;
            self.pending_poll = false;
            self.pending_rescan = false;
            self.trigger_poll(rescan);
            return;
        }
        if !self.initial_trim_done && !self.flyout.is_visible() {
            self.initial_trim_done = true;
            trim_working_set();
        }
    }
}

struct SingleInstanceGuard {
    handle: HANDLE,
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        unsafe {
            if !self.handle.is_null() {
                CloseHandle(self.handle);
            }
        }
    }
}

pub fn run_tray_app(debug: bool, autostart_launch: bool) -> Result<(), String> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let msg_activate = unsafe { RegisterWindowMessageW(to_wide("WbmActivateFlyout").as_ptr()) };
    let msg_taskbar_created = unsafe { RegisterWindowMessageW(to_wide("TaskbarCreated").as_ptr()) };

    let _instance_guard = unsafe {
        let name = to_wide("Local\\wbm_single_instance");
        let handle = CreateMutexW(null(), 0, name.as_ptr());
        if handle.is_null() {
            return Err("CreateMutexW(single_instance) failed".to_string());
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if !autostart_launch {
                PostMessageW(HWND_BROADCAST, msg_activate, 0, 0);
            }
            CloseHandle(handle);
            return Ok(());
        }
        SingleInstanceGuard { handle }
    };

    let _gdip = GdiPlusSession::start()?;
    let registry = DeviceRegistry::load_default()?;
    let config = AppConfig::load();

    let class_name = to_wide("WbmControllerWindow");
    let hwnd = unsafe {
        let hinstance = GetModuleHandleW(null());
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(controller_wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: null_mut(),
            hCursor: null_mut(),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: null_mut(),
        };
        RegisterClassExW(&wc);
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            to_wide("WbmController").as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            hinstance,
            null(),
        );
        if hwnd.is_null() {
            return Err("CreateWindowExW(controller) failed".to_string());
        }
        hwnd
    };

    let shared = Arc::new(Mutex::new(SharedPollResult::default()));
    let (worker_tx, worker_rx) = mpsc::channel::<WorkerCmd>();
    let worker_shared = Arc::clone(&shared);
    let hwnd_raw = hwnd as usize;
    let worker = thread::Builder::new()
        .name("wbm-poll".to_string())
        .stack_size(128 * 1024)
        .spawn(move || {
            enable_thread_efficiency_mode();
            let mut engine = MonitorEngine::new(registry);
            while let Ok(cmd) = worker_rx.recv() {
                match cmd {
                    WorkerCmd::Poll {
                        low_threshold,
                        critical_threshold,
                        rescan_devices,
                        include_bluetooth,
                        sleep_hide_after_secs,
                    } => {
                        let snapshots = engine.poll_with_options(
                            debug,
                            rescan_devices,
                            include_bluetooth,
                            sleep_hide_after_secs,
                        );
                        let alerts =
                            engine.evaluate_alerts(&snapshots, low_threshold, critical_threshold);
                        {
                            let mut guard = worker_shared.lock().unwrap_or_else(|e| e.into_inner());
                            guard.snapshots = snapshots;
                            guard.alerts.extend(alerts);
                        }
                        unsafe {
                            PostMessageW(hwnd_raw as HWND, WM_APP_POLL_DONE, 0, 0);
                        }
                    }
                    WorkerCmd::ReloadRegistry(next_registry) => {
                        engine.set_registry(next_registry);
                    }
                    WorkerCmd::Shutdown => break,
                }
            }
        })
        .map_err(|err| format!("spawn worker thread failed: {err}"))?;

    let initial_vm = FlyoutViewModel {
        snapshots: Vec::new(),
        is_refreshing: true,
        poll_interval_secs: config.poll_interval_secs,
        autostart_enabled: autostart::is_enabled(),
        lang: Lang::resolve(config.language),
        update_available_tag: None,
        is_updating: false,
    };
    let flyout = FlyoutWindow::create(hwnd, initial_vm)?;
    let pill = TaskbarPillWindow::create(
        hwnd,
        config.display_mode == DisplayMode::Capsule,
        config.capsule_anchor,
        Lang::resolve(config.language),
    )?;
    let mut tray = TrayIcon::new(hwnd, WM_APP_TRAY);
    if config.display_mode == DisplayMode::TrayIcon {
        let dpi = unsafe { GetDpiForSystem().max(96) };
        tray.add_or_update(&[], dpi, Lang::resolve(config.language));
    }

    let poll_ms = (config.poll_interval_secs * 1000) as u32;
    let mut controller = Box::new(AppController {
        hwnd,
        tray,
        flyout,
        pill,
        taskbar_loc_hook: null_mut(),
        tray_fallback_active: false,
        context_menu_open: false,
        config,
        shared,
        worker_tx: worker_tx.clone(),
        is_refreshing: false,
        pending_poll: false,
        pending_rescan: false,
        snapshots: Vec::new(),
        msg_taskbar_created,
        msg_activate,
        initial_trim_done: false,
        missed_poll_while_paused: false,
        missed_rescan_while_paused: false,
        last_poll_completed_at: None,
        available_update: None,
        update_check_in_flight: false,
        update_apply_in_flight: false,
        last_update_check: None,
    });

    unsafe {
        SetWindowLongPtrW(
            hwnd,
            GWLP_USERDATA,
            (&mut *controller as *mut AppController) as isize,
        );
    }
    CONTROLLER_HWND_GLOBAL.store(hwnd as usize, Ordering::Relaxed);
    let fg_hook: HWINEVENTHOOK = unsafe {
        SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            null_mut(),
            Some(foreground_event_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        )
    };
    controller.reattach_taskbar_hook();

    controller.trigger_poll(true);
    unsafe {
        SetTimer(hwnd, TIMER_POLL_ID, poll_ms, None);
        SetTimer(hwnd, TIMER_PILL_WATCHDOG_ID, 1500, None);
    }

    unsafe {
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if !fg_hook.is_null() {
            UnhookWinEvent(fg_hook);
        }
        if !controller.taskbar_loc_hook.is_null() {
            UnhookWinEvent(controller.taskbar_loc_hook);
            controller.taskbar_loc_hook = null_mut();
        }
        CONTROLLER_HWND_GLOBAL.store(0, Ordering::Relaxed);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
    }

    controller.tray.remove();
    controller.pill.destroy();
    controller.flyout.destroy();
    let _ = worker_tx.send(WorkerCmd::Shutdown);
    let _ = worker.join();
    Ok(())
}

unsafe extern "system" fn foreground_event_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _time: u32,
) {
    let target = CONTROLLER_HWND_GLOBAL.load(Ordering::Relaxed);
    if target != 0 {
        PostMessageW(target as HWND, WM_APP_FOREGROUND_CHANGED, 0, 0);
    }
}

unsafe fn install_taskbar_location_hook() -> HWINEVENTHOOK {
    let tray_wnd = FindWindowW(to_wide("Shell_TrayWnd").as_ptr(), null());
    if tray_wnd.is_null() {
        return null_mut();
    }
    let mut pid = 0u32;
    let tid = GetWindowThreadProcessId(tray_wnd, &mut pid);
    if pid == 0 || tid == 0 {
        return null_mut();
    }
    SetWinEventHook(
        EVENT_OBJECT_LOCATIONCHANGE,
        EVENT_OBJECT_LOCATIONCHANGE,
        null_mut(),
        Some(taskbar_location_event_proc),
        pid,
        tid,
        WINEVENT_OUTOFCONTEXT,
    )
}

unsafe extern "system" fn taskbar_location_event_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _time: u32,
) {
    if id_object != OBJID_WINDOW {
        return;
    }
    let target = CONTROLLER_HWND_GLOBAL.load(Ordering::Relaxed);
    if target != 0 {
        PostMessageW(target as HWND, WM_APP_TASKBAR_MOVED, 0, 0);
    }
}

unsafe extern "system" fn controller_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_DESTROY {
        KillTimer(hwnd, TIMER_POLL_ID);
        KillTimer(hwnd, TIMER_DEVICE_DEBOUNCE_ID);
        KillTimer(hwnd, TIMER_TEMP_TRAY_ID);
        KillTimer(hwnd, TIMER_PILL_SYNC_ID);
        KillTimer(hwnd, TIMER_PILL_WATCHDOG_ID);
        PostQuitMessage(0);
        return 0;
    }

    let ctrl_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppController;
    if ctrl_ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let ctrl = &mut *ctrl_ptr;

    if msg == ctrl.msg_taskbar_created {
        ctrl.reattach_taskbar_hook();
        let status = ctrl.pill.sync(true);
        ctrl.reconcile_pill_status(status);
        if ctrl.wants_tray_icon() {
            let dpi = GetDpiForSystem().max(96);
            ctrl.tray.recreate(&ctrl.snapshots, dpi, ctrl.lang());
        }
        return 0;
    }
    if msg == ctrl.msg_activate {
        ctrl.open_flyout();
        return 0;
    }

    match msg {
        WM_APP_TRAY => {
            let event = (lparam & 0xFFFF) as u32;
            match event {
                WM_LBUTTONUP => ctrl.toggle_flyout(None),
                WM_RBUTTONUP | WM_CONTEXTMENU => ctrl.show_context_menu(None),
                _ => {}
            }
            0
        }
        WM_APP_PILL_CLICK => {
            let anchor = ctrl.pill.anchor_rect();
            ctrl.toggle_flyout(anchor);
            0
        }
        WM_APP_PILL_RCLICK => {
            let anchor_top = ctrl.pill.anchor_rect().map(|rect| rect.top);
            ctrl.show_context_menu(anchor_top);
            0
        }
        WM_APP_FOREGROUND_CHANGED => {
            if !ctrl.context_menu_open {
                let status = ctrl.pill.sync(false);
                ctrl.reconcile_pill_status(status);
                SetTimer(hwnd, TIMER_PILL_SYNC_ID, 120, None);
            }
            if ctrl.missed_poll_while_paused
                && !should_pause_scheduled_poll(ctrl.config.pause_on_fullscreen)
            {
                let rescan = ctrl.missed_rescan_while_paused;
                ctrl.missed_poll_while_paused = false;
                ctrl.missed_rescan_while_paused = false;
                ctrl.trigger_poll(rescan);
            }
            0
        }
        WM_APP_TASKBAR_MOVED => {
            SetTimer(hwnd, TIMER_PILL_SYNC_ID, 80, None);
            0
        }
        WM_APP_POLL_DONE => {
            ctrl.on_poll_done();
            0
        }
        WM_APP_UPDATE_CHECK_DONE => {
            ctrl.on_update_check_done();
            0
        }
        WM_APP_UPDATE_APPLY_DONE => {
            ctrl.on_update_apply_done();
            0
        }
        WM_APP_FLYOUT_REFRESH => {
            ctrl.trigger_poll(true);
            0
        }
        WM_APP_FLYOUT_CYCLE_INTERVAL => {
            ctrl.cycle_poll_interval();
            0
        }
        WM_APP_FLYOUT_TOGGLE_AUTOSTART => {
            ctrl.toggle_autostart();
            0
        }
        WM_APP_FLYOUT_APPLY_UPDATE => {
            ctrl.prompt_and_apply_update();
            0
        }
        WM_APP_FLYOUT_HIDDEN => {
            trim_working_set();
            0
        }
        WM_TIMER => {
            if wparam == TIMER_POLL_ID {
                if !ctrl.context_menu_open {
                    let status = ctrl.pill.sync(false);
                    ctrl.reconcile_pill_status(status);
                }
                if should_pause_scheduled_poll(ctrl.config.pause_on_fullscreen) {
                    ctrl.missed_poll_while_paused = true;
                } else {
                    let rescan = ctrl.missed_rescan_while_paused;
                    ctrl.missed_poll_while_paused = false;
                    ctrl.missed_rescan_while_paused = false;
                    ctrl.trigger_poll(rescan);
                }
            } else if wparam == TIMER_DEVICE_DEBOUNCE_ID {
                KillTimer(hwnd, TIMER_DEVICE_DEBOUNCE_ID);
                if should_pause_scheduled_poll(ctrl.config.pause_on_fullscreen) {
                    ctrl.missed_poll_while_paused = true;
                    ctrl.missed_rescan_while_paused = true;
                } else {
                    ctrl.missed_poll_while_paused = false;
                    ctrl.missed_rescan_while_paused = false;
                    ctrl.trigger_poll(true);
                }
            } else if wparam == TIMER_TEMP_TRAY_ID {
                KillTimer(hwnd, TIMER_TEMP_TRAY_ID);
                ctrl.tray.cleanup_ephemeral();
            } else if wparam == TIMER_PILL_SYNC_ID {
                KillTimer(hwnd, TIMER_PILL_SYNC_ID);
                if !ctrl.context_menu_open {
                    let status = ctrl.pill.sync(false);
                    ctrl.reconcile_pill_status(status);
                }
            } else if wparam == TIMER_PILL_WATCHDOG_ID
                && !ctrl.context_menu_open
                && ctrl.config.display_mode == DisplayMode::Capsule
            {
                let status = ctrl.pill.ensure_above_taskbar();
                ctrl.reconcile_pill_status(status);
            }
            0
        }
        WM_DEVICECHANGE => {
            if matches!(
                wparam,
                DBT_DEVNODES_CHANGED | DBT_DEVICEARRIVAL | DBT_DEVICEREMOVECOMPLETE
            ) {
                SetTimer(hwnd, TIMER_DEVICE_DEBOUNCE_ID, 1200, None);
            }
            0
        }
        WM_POWERBROADCAST => {
            if matches!(wparam, PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND) {
                SetTimer(hwnd, TIMER_DEVICE_DEBOUNCE_ID, 2500, None);
            }
            1
        }
        WM_SETTINGCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED | WM_DISPLAYCHANGE => {
            let status = ctrl.pill.sync(true);
            ctrl.reconcile_pill_status(status);
            if ctrl.wants_tray_icon() {
                let dpi = GetDpiForSystem().max(96);
                ctrl.tray.add_or_update(&ctrl.snapshots, dpi, ctrl.lang());
            }
            ctrl.flyout.refresh_theme();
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

fn trim_working_set() {
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

fn enable_thread_efficiency_mode() {
    unsafe {
        let state = THREAD_POWER_THROTTLING_STATE {
            Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
        };
        let _ = SetThreadInformation(
            GetCurrentThread(),
            ThreadPowerThrottling,
            (&state as *const THREAD_POWER_THROTTLING_STATE) as *const _,
            size_of::<THREAD_POWER_THROTTLING_STATE>() as u32,
        );
    }
}

fn should_pause_scheduled_poll(pause_on_fullscreen: bool) -> bool {
    unsafe {
        let mut state = 0i32;
        if SHQueryUserNotificationState(&mut state) != 0 {
            return false;
        }
        if state == QUNS_NOT_PRESENT {
            return true;
        }
        pause_on_fullscreen
            && matches!(
                state,
                QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE
            )
    }
}

fn build_device_request_url(scan_text: &str) -> (String, bool) {
    let trimmed = scan_text.trim();
    if trimmed.is_empty() {
        return (DEVICE_REQUEST_BASE_URL.to_string(), false);
    }
    let encoded = percent_encode_query(trimmed);
    let candidate = format!("{DEVICE_REQUEST_BASE_URL}&scan={encoded}");
    if candidate.len() <= MAX_PREFILL_URL_LEN {
        (candidate, true)
    } else {
        (DEVICE_REQUEST_BASE_URL.to_string(), false)
    }
}

fn percent_encode_query(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 32);
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => {
                let _ = std::fmt::Write::write_fmt(&mut out, format_args!("%{byte:02X}"));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_prefilled_device_request_url_when_short_and_falls_back_when_large() {
        let short = "VID=0x045E PID=0x07A5 | MFG=\"\" | PROD=\"\"\n  UP=0x000C U=0x0001";
        let (url, prefilled) = build_device_request_url(short);
        assert!(prefilled);
        assert!(url.starts_with(DEVICE_REQUEST_BASE_URL));
        assert!(url.contains("&scan=VID%3D0x045E"));

        let huge = "VID=0x1234 PID=0x5678\n".repeat(200);
        let (fallback_url, fallback_prefilled) = build_device_request_url(&huge);
        assert!(!fallback_prefilled);
        assert_eq!(fallback_url, DEVICE_REQUEST_BASE_URL);
    }
}

use crate::model::{ChargeState, ReadStatus};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY_CURRENT_USER, KEY_QUERY_VALUE, REG_DWORD,
};

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub window_bg: u32,
    pub window_border_colorref: u32,
    pub card_bg: u32,
    pub card_border: u32,
    pub icon_badge_bg: u32,
    pub hover_bg: u32,
    pub divider: u32,
    pub text_primary: u32,
    pub text_secondary: u32,
    pub text_muted: u32,
    pub bar_track: u32,
    pub accent_ok: u32,
    pub accent_warn: u32,
    pub accent_low: u32,
    pub accent_charging: u32,
    pub accent_sleep: u32,
    pub pill_on_bg: u32,
    pub pill_on_text: u32,
}

impl Palette {
    pub fn for_system_apps() -> Self {
        if is_apps_light_theme() {
            Self::light()
        } else {
            Self::dark()
        }
    }

    pub fn dark() -> Self {
        Self {
            dark: true,
            window_bg: 0xFF202020,
            window_border_colorref: 0x003D3D3D,
            card_bg: 0xFF2B2B2B,
            card_border: 0xFF3A3A3A,
            icon_badge_bg: 0xFF363636,
            hover_bg: 0xFF363636,
            divider: 0xFF333333,
            text_primary: 0xFFF3F4F6,
            text_secondary: 0xFFA1A1AA,
            text_muted: 0xFF71717A,
            bar_track: 0xFF3F3F46,
            accent_ok: 0xFF22C55E,
            accent_warn: 0xFFF59E0B,
            accent_low: 0xFFEF4444,
            accent_charging: 0xFF38BDF8,
            accent_sleep: 0xFF71717A,
            pill_on_bg: 0xFF1D4ED8,
            pill_on_text: 0xFFFFFFFF,
        }
    }

    pub fn light() -> Self {
        Self {
            dark: false,
            window_bg: 0xFFF3F4F6,
            window_border_colorref: 0x00D4D4D8,
            card_bg: 0xFFFFFFFF,
            card_border: 0xFFE4E4E7,
            icon_badge_bg: 0xFFF4F4F5,
            hover_bg: 0xFFE4E4E7,
            divider: 0xFFE4E4E7,
            text_primary: 0xFF18181B,
            text_secondary: 0xFF52525B,
            text_muted: 0xFF71717A,
            bar_track: 0xFFE4E4E7,
            accent_ok: 0xFF16A34A,
            accent_warn: 0xFFD97706,
            accent_low: 0xFFDC2626,
            accent_charging: 0xFF0284C7,
            accent_sleep: 0xFF9CA3AF,
            pill_on_bg: 0xFF2563EB,
            pill_on_text: 0xFFFFFFFF,
        }
    }

    pub fn level_color(
        &self,
        percent: Option<u8>,
        charge: ChargeState,
        status: &ReadStatus,
    ) -> u32 {
        if !matches!(status, ReadStatus::Online) {
            return self.accent_sleep;
        }
        if matches!(charge, ChargeState::Charging) {
            return self.accent_charging;
        }
        match percent {
            Some(val) if val <= 20 => self.accent_low,
            Some(val) if val < 50 => self.accent_warn,
            Some(_) => self.accent_ok,
            None => self.accent_sleep,
        }
    }
}

pub fn is_taskbar_light_theme() -> bool {
    read_personalize_dword("SystemUsesLightTheme").unwrap_or(0) != 0
}

pub fn is_apps_light_theme() -> bool {
    read_personalize_dword("AppsUseLightTheme").unwrap_or(0) != 0
}

fn read_personalize_dword(value_name: &str) -> Option<u32> {
    let subkey: Vec<u16> =
        OsStr::new("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
    let name: Vec<u16> = OsStr::new(value_name)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let mut key = std::ptr::null_mut();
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
        let mut data_len = std::mem::size_of::<u32>() as u32;
        let status = RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null_mut(),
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

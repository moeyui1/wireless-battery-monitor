use crate::model::{ChargeState, ReadStatus};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY_CURRENT_USER, KEY_QUERY_VALUE, REG_BINARY,
    REG_DWORD,
};

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub transparency: bool,
    pub acrylic_tint: u32,
    pub opaque_fallback_bg: u32,
    pub card_bg: u32,
    pub card_border: u32,
    pub icon_badge_bg: u32,
    pub hover_bg: u32,
    pub footer_bg: u32,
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
    pub toggle_on_bg: u32,
    pub toggle_on_knob: u32,
    pub toggle_off_border: u32,
    pub toggle_off_knob: u32,
}

impl Palette {
    pub fn for_system_shell() -> Self {
        let transparency = is_transparency_enabled();
        let light_shell = is_taskbar_light_theme();
        let accent_on_shell = !light_shell && is_shell_color_prevalence_enabled();
        let accent_palette = read_explorer_accent_palette();

        let mut palette = if light_shell {
            Self::light()
        } else {
            Self::dark()
        };
        palette.transparency = transparency;

        if let Some(tones) = accent_palette {
            // Explorer\Accent\AccentPalette layout:
            // [0]=Light3, [1]=Light2, [2]=Light1, [3]=Base, [4]=Dark1, [5]=Dark2, [6]=Dark3
            if light_shell {
                palette.toggle_on_bg = tones[4].to_argb(0xFF);
            } else {
                palette.toggle_on_bg = tones[1].to_argb(0xFF);
                palette.toggle_on_knob = tones[6].to_argb(0xFF);
            }

            if accent_on_shell {
                palette.acrylic_tint = tones[5].to_argb(0xAD);
                palette.opaque_fallback_bg = tones[5].to_argb(0xFF);
                palette.card_bg = 0x17FF_FFFF;
                palette.card_border = 0x20FF_FFFF;
                palette.icon_badge_bg = 0x18FF_FFFF;
                palette.hover_bg = 0x22FF_FFFF;
                palette.footer_bg = tones[6].to_argb(0x70);
                palette.divider = 0x1BFF_FFFF;
            }
        } else if let Some(accent) = read_system_accent_argb(palette.dark) {
            palette.toggle_on_bg = accent;
        }
        palette
    }

    pub fn dark() -> Self {
        Self {
            dark: true,
            transparency: true,
            acrylic_tint: 0x981E_1E20,
            opaque_fallback_bg: 0xFF242424,
            card_bg: 0x11FF_FFFF,
            card_border: 0x16FF_FFFF,
            icon_badge_bg: 0x14FF_FFFF,
            hover_bg: 0x18FF_FFFF,
            footer_bg: 0x3800_0000,
            divider: 0x14FF_FFFF,
            text_primary: 0xF8FF_FFFF,
            text_secondary: 0xC4FF_FFFF,
            text_muted: 0x94FF_FFFF,
            bar_track: 0x26FF_FFFF,
            accent_ok: 0xFF4ADE80,
            accent_warn: 0xFFFBBF24,
            accent_low: 0xFFF87171,
            accent_charging: 0xFF60C8FF,
            accent_sleep: 0x80FF_FFFF,
            toggle_on_bg: 0xFF60CDFF,
            toggle_on_knob: 0xFF141414,
            toggle_off_border: 0x99FF_FFFF,
            toggle_off_knob: 0xCCFF_FFFF,
        }
    }

    pub fn light() -> Self {
        Self {
            dark: false,
            transparency: true,
            acrylic_tint: 0x8CF3_F3F3,
            opaque_fallback_bg: 0xFFF3F3F3,
            card_bg: 0xA8FF_FFFF,
            card_border: 0x1200_0000,
            icon_badge_bg: 0x0D00_0000,
            hover_bg: 0x0E00_0000,
            footer_bg: 0x0B00_0000,
            divider: 0x1200_0000,
            text_primary: 0xE600_0000,
            text_secondary: 0x9E00_0000,
            text_muted: 0x7300_0000,
            bar_track: 0x1A00_0000,
            accent_ok: 0xFF16A34A,
            accent_warn: 0xFFD97706,
            accent_low: 0xFFDC2626,
            accent_charging: 0xFF0284C7,
            accent_sleep: 0x7000_0000,
            toggle_on_bg: 0xFF0067C0,
            toggle_on_knob: 0xFFFFFFFF,
            toggle_off_border: 0x8A00_0000,
            toggle_off_knob: 0x9E00_0000,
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

pub fn is_transparency_enabled() -> bool {
    read_personalize_dword("EnableTransparency").unwrap_or(1) != 0
}

pub fn is_shell_color_prevalence_enabled() -> bool {
    read_personalize_dword("ColorPrevalence").unwrap_or(0) != 0
}

fn read_personalize_dword(value_name: &str) -> Option<u32> {
    read_hkcu_dword(
        "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize",
        value_name,
    )
}

#[derive(Clone, Copy)]
struct Rgb {
    r: u8,
    g: u8,
    b: u8,
}

impl Rgb {
    fn to_argb(self, alpha: u8) -> u32 {
        ((alpha as u32) << 24) | ((self.r as u32) << 16) | ((self.g as u32) << 8) | (self.b as u32)
    }
}

fn read_explorer_accent_palette() -> Option<[Rgb; 7]> {
    let subkey: Vec<u16> =
        OsStr::new("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Accent")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
    let name: Vec<u16> = OsStr::new("AccentPalette")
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
        let mut data = [0u8; 32];
        let mut data_len = data.len() as u32;
        let status = RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null_mut(),
            &mut value_type,
            data.as_mut_ptr(),
            &mut data_len,
        );
        RegCloseKey(key);
        if status != ERROR_SUCCESS || value_type != REG_BINARY || data_len < 28 {
            return None;
        }
        let mut tones = [Rgb { r: 0, g: 0, b: 0 }; 7];
        for (idx, tone) in tones.iter_mut().enumerate() {
            let off = idx * 4;
            *tone = Rgb {
                r: data[off],
                g: data[off + 1],
                b: data[off + 2],
            };
        }
        Some(tones)
    }
}

fn read_system_accent_argb(dark_surface: bool) -> Option<u32> {
    let abgr = read_hkcu_dword("Software\\Microsoft\\Windows\\DWM", "AccentColor")?;
    let r = (abgr & 0xFF) as f32;
    let g = ((abgr >> 8) & 0xFF) as f32;
    let b = ((abgr >> 16) & 0xFF) as f32;
    let luma = 0.299 * r + 0.587 * g + 0.114 * b;
    let (nr, ng, nb) = if dark_surface && luma < 145.0 {
        let boost = ((165.0 - luma) / 255.0).clamp(0.20, 0.55);
        (
            (r + (255.0 - r) * boost).min(255.0) as u32,
            (g + (255.0 - g) * boost).min(255.0) as u32,
            (b + (255.0 - b) * boost).min(255.0) as u32,
        )
    } else if !dark_surface && luma > 180.0 {
        ((r * 0.72) as u32, (g * 0.72) as u32, (b * 0.72) as u32)
    } else {
        (r as u32, g as u32, b as u32)
    };
    Some(0xFF00_0000 | (nr << 16) | (ng << 8) | nb)
}

fn read_hkcu_dword(subkey_str: &str, value_name: &str) -> Option<u32> {
    let subkey: Vec<u16> = OsStr::new(subkey_str)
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

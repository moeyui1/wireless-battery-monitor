#[cfg(windows)]
mod imp {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
        HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ,
    };

    const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const VALUE_NAME: &str = "WirelessBatteryMonitor";

    fn to_wide(value: &str) -> Vec<u16> {
        OsStr::new(value)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    pub fn is_enabled() -> bool {
        unsafe {
            let subkey = to_wide(RUN_SUBKEY);
            let name = to_wide(VALUE_NAME);
            let mut key = std::ptr::null_mut();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                KEY_QUERY_VALUE,
                &mut key,
            ) != ERROR_SUCCESS
            {
                return false;
            }
            let mut value_type = 0u32;
            let mut data_len = 0u32;
            let status = RegQueryValueExW(
                key,
                name.as_ptr(),
                std::ptr::null_mut(),
                &mut value_type,
                std::ptr::null_mut(),
                &mut data_len,
            );
            RegCloseKey(key);
            status == ERROR_SUCCESS && value_type == REG_SZ && data_len > 2
        }
    }

    pub fn set_enabled(enabled: bool) -> Result<(), String> {
        unsafe {
            let subkey = to_wide(RUN_SUBKEY);
            let name = to_wide(VALUE_NAME);
            let mut key = std::ptr::null_mut();
            let status = RegOpenKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                KEY_SET_VALUE,
                &mut key,
            );
            if status != ERROR_SUCCESS {
                return Err(format!("RegOpenKeyExW failed ({status})"));
            }

            let result = if enabled {
                let exe = std::env::current_exe().map_err(|err| err.to_string())?;
                let command = format!("\"{}\"", exe.display());
                let wide = to_wide(&command);
                let byte_len = (wide.len() * std::mem::size_of::<u16>()) as u32;
                let set_status = RegSetValueExW(
                    key,
                    name.as_ptr(),
                    0,
                    REG_SZ,
                    wide.as_ptr() as *const u8,
                    byte_len,
                );
                if set_status == ERROR_SUCCESS {
                    Ok(())
                } else {
                    Err(format!("RegSetValueExW failed ({set_status})"))
                }
            } else {
                let del_status = RegDeleteValueW(key, name.as_ptr());
                if del_status == ERROR_SUCCESS || del_status == 2 {
                    Ok(())
                } else {
                    Err(format!("RegDeleteValueW failed ({del_status})"))
                }
            };

            RegCloseKey(key);
            result
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn is_enabled() -> bool {
        false
    }
    pub fn set_enabled(_enabled: bool) -> Result<(), String> {
        Ok(())
    }
}

pub use imp::{is_enabled, set_enabled};

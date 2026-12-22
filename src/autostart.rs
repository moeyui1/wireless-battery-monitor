#[cfg(windows)]
mod imp {
    use std::ffi::{c_void, OsStr};
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use std::ptr::null_mut;
    use windows_sys::core::{GUID, HRESULT, PCWSTR};
    use windows_sys::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows_sys::Win32::UI::Shell::{FOLDERID_Startup, SHGetKnownFolderPath};

    const SHORTCUT_FILENAME: &str = "Wireless Battery Monitor.lnk";

    const CLSID_SHELL_LINK: GUID = GUID::from_u128(0x0002_1401_0000_0000_C000_0000_0000_0046);
    const IID_ISHELL_LINK_W: GUID = GUID::from_u128(0x0002_14F9_0000_0000_C000_0000_0000_0046);
    const IID_IPERSIST_FILE: GUID = GUID::from_u128(0x0000_010B_0000_0000_C000_0000_0000_0046);

    fn to_wide(value: &str) -> Vec<u16> {
        OsStr::new(value)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn startup_shortcut_path() -> Option<PathBuf> {
        unsafe {
            let mut ptr = null_mut();
            if SHGetKnownFolderPath(&FOLDERID_Startup, 0, null_mut(), &mut ptr) == 0
                && !ptr.is_null()
            {
                let mut len = 0usize;
                while *ptr.add(len) != 0 {
                    len += 1;
                }
                let folder = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
                CoTaskMemFree(ptr as *const c_void);
                return Some(PathBuf::from(folder).join(SHORTCUT_FILENAME));
            }
        }
        let appdata = std::env::var("APPDATA").ok()?;
        Some(
            PathBuf::from(appdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
                .join("Startup")
                .join(SHORTCUT_FILENAME),
        )
    }

    pub fn is_enabled() -> bool {
        startup_shortcut_path()
            .map(|path| path.is_file())
            .unwrap_or(false)
    }

    pub fn set_enabled(enabled: bool) -> Result<(), String> {
        let path = startup_shortcut_path()
            .ok_or_else(|| "cannot resolve Windows Startup folder".to_string())?;
        if !enabled {
            if path.exists() {
                std::fs::remove_file(&path).map_err(|err| err.to_string())?;
            }
            return Ok(());
        }
        let exe = std::env::current_exe().map_err(|err| err.to_string())?;
        create_shortcut(&path, &exe)
    }

    pub(super) fn create_shortcut(lnk_path: &Path, target_exe: &Path) -> Result<(), String> {
        unsafe {
            let hr_init = CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED as u32);
            let need_uninit = hr_init >= 0;
            let res = create_shortcut_com(lnk_path, target_exe);
            if need_uninit {
                CoUninitialize();
            }
            res
        }
    }

    unsafe fn create_shortcut_com(lnk_path: &Path, target_exe: &Path) -> Result<(), String> {
        let mut shell_link: *mut c_void = null_mut();
        let hr = CoCreateInstance(
            &CLSID_SHELL_LINK,
            null_mut(),
            CLSCTX_INPROC_SERVER,
            &IID_ISHELL_LINK_W,
            &mut shell_link,
        );
        if hr < 0 || shell_link.is_null() {
            return Err(format!("CoCreateInstance(IShellLinkW) failed (0x{hr:08X})"));
        }

        let sl_vtable = *(shell_link as *const *const *const c_void);
        let query_interface: extern "system" fn(
            *mut c_void,
            *const GUID,
            *mut *mut c_void,
        ) -> HRESULT = std::mem::transmute(*sl_vtable.add(0));
        let release_sl: extern "system" fn(*mut c_void) -> u32 =
            std::mem::transmute(*sl_vtable.add(2));
        let set_description: extern "system" fn(*mut c_void, PCWSTR) -> HRESULT =
            std::mem::transmute(*sl_vtable.add(7));
        let set_working_dir: extern "system" fn(*mut c_void, PCWSTR) -> HRESULT =
            std::mem::transmute(*sl_vtable.add(9));
        let set_arguments: extern "system" fn(*mut c_void, PCWSTR) -> HRESULT =
            std::mem::transmute(*sl_vtable.add(11));
        let set_icon_loc: extern "system" fn(*mut c_void, PCWSTR, i32) -> HRESULT =
            std::mem::transmute(*sl_vtable.add(17));
        let set_path: extern "system" fn(*mut c_void, PCWSTR) -> HRESULT =
            std::mem::transmute(*sl_vtable.add(20));

        let exe_str = target_exe.to_string_lossy();
        let exe_w = to_wide(&exe_str);
        let desc_w = to_wide("Wireless Battery Monitor");
        let args_w = to_wide("--autostart");
        let hr_path = set_path(shell_link, exe_w.as_ptr());
        let _ = set_description(shell_link, desc_w.as_ptr());
        let _ = set_arguments(shell_link, args_w.as_ptr());
        let _ = set_icon_loc(shell_link, exe_w.as_ptr(), 0);
        if let Some(dir) = target_exe.parent() {
            let dir_w = to_wide(&dir.to_string_lossy());
            let _ = set_working_dir(shell_link, dir_w.as_ptr());
        }

        let result = if hr_path < 0 {
            Err(format!("IShellLinkW::SetPath failed (0x{hr_path:08X})"))
        } else {
            let mut persist_file: *mut c_void = null_mut();
            let hr_qi = query_interface(shell_link, &IID_IPERSIST_FILE, &mut persist_file);
            if hr_qi < 0 || persist_file.is_null() {
                Err(format!(
                    "QueryInterface(IPersistFile) failed (0x{hr_qi:08X})"
                ))
            } else {
                let pf_vtable = *(persist_file as *const *const *const c_void);
                let release_pf: extern "system" fn(*mut c_void) -> u32 =
                    std::mem::transmute(*pf_vtable.add(2));
                let save: extern "system" fn(*mut c_void, PCWSTR, i32) -> HRESULT =
                    std::mem::transmute(*pf_vtable.add(6));
                let lnk_w = to_wide(&lnk_path.to_string_lossy());
                let hr_save = save(persist_file, lnk_w.as_ptr(), 1);
                release_pf(persist_file);
                if hr_save < 0 {
                    Err(format!("IPersistFile::Save failed (0x{hr_save:08X})"))
                } else {
                    Ok(())
                }
            }
        };

        release_sl(shell_link);
        result
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::imp::create_shortcut;

    #[test]
    fn creates_valid_windows_lnk_shortcut() {
        let tmp =
            std::env::temp_dir().join(format!("wbm-test-shortcut-{}.lnk", std::process::id()));
        let exe = std::env::current_exe().expect("current_exe");
        create_shortcut(&tmp, &exe).expect("create_shortcut");
        let meta = std::fs::metadata(&tmp).expect("shortcut exists");
        assert!(meta.len() > 64);
        let raw = std::fs::read(&tmp).expect("read lnk");
        let needle_u16: Vec<u8> = "--autostart"
            .encode_utf16()
            .flat_map(|unit| unit.to_le_bytes())
            .collect();
        assert!(
            raw.windows(needle_u16.len()).any(|win| win == needle_u16),
            "shortcut should contain --autostart argument"
        );
        let _ = std::fs::remove_file(&tmp);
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

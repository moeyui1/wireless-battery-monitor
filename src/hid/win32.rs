use super::{AccessMode, HidInterfaceInfo, HidTransport};
use std::ffi::{c_void, OsStr};
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::ptr::{null, null_mut};
use std::time::Duration;
use windows_sys::core::GUID;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
    SetupDiGetDeviceInterfaceDetailW, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT,
    SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
};
use windows_sys::Win32::Devices::HumanInterfaceDevice::{
    HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetFeature, HidD_GetHidGuid,
    HidD_GetManufacturerString, HidD_GetPreparsedData, HidD_GetProductString, HidD_SetFeature,
    HidP_GetCaps, HIDD_ATTRIBUTES, HIDP_CAPS, HIDP_STATUS_SUCCESS,
};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, HANDLE,
    INVALID_HANDLE_VALUE, WAIT_ABANDONED, WAIT_OBJECT_0,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_EXISTING,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, ReleaseMutex, WaitForSingleObject,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

fn to_wide(value: &str) -> Vec<u16> {
    OsStr::new(value)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn from_wide_buf(buf: &[u16]) -> String {
    let len = buf.iter().position(|&ch| ch == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len]).trim().to_string()
}

pub fn enumerate_hid() -> Vec<HidInterfaceInfo> {
    let mut result = Vec::new();
    unsafe {
        let mut hid_guid: GUID = zeroed();
        HidD_GetHidGuid(&mut hid_guid);

        let dev_info = SetupDiGetClassDevsW(
            &hid_guid,
            null(),
            null_mut(),
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        );
        if dev_info == INVALID_HANDLE_VALUE as isize || dev_info == 0 {
            return result;
        }

        let mut index = 0u32;
        loop {
            let mut iface_data: SP_DEVICE_INTERFACE_DATA = zeroed();
            iface_data.cbSize = size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
            if SetupDiEnumDeviceInterfaces(dev_info, null(), &hid_guid, index, &mut iface_data) == 0
            {
                break;
            }
            index += 1;

            let mut required_size = 0u32;
            SetupDiGetDeviceInterfaceDetailW(
                dev_info,
                &iface_data,
                null_mut(),
                0,
                &mut required_size,
                null_mut(),
            );
            if required_size == 0 {
                continue;
            }

            let mut detail_buf = vec![0u8; required_size as usize];
            let detail_ptr = detail_buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*detail_ptr).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;

            if SetupDiGetDeviceInterfaceDetailW(
                dev_info,
                &iface_data,
                detail_ptr,
                required_size,
                null_mut(),
                null_mut(),
            ) == 0
            {
                continue;
            }

            let path_offset = 4usize;
            if detail_buf.len() <= path_offset {
                continue;
            }
            let wide_slice = std::slice::from_raw_parts(
                detail_buf.as_ptr().add(path_offset) as *const u16,
                (detail_buf.len() - path_offset) / 2,
            );
            let path = from_wide_buf(wide_slice);
            if path.is_empty() {
                continue;
            }

            let wide_path = to_wide(&path);
            let handle = CreateFileW(
                wide_path.as_ptr(),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                null(),
                OPEN_EXISTING,
                0,
                null_mut(),
            );
            if handle == INVALID_HANDLE_VALUE || handle.is_null() {
                continue;
            }

            let mut attrs: HIDD_ATTRIBUTES = zeroed();
            attrs.Size = size_of::<HIDD_ATTRIBUTES>() as u32;
            if HidD_GetAttributes(handle, &mut attrs) != 0 {
                let mut mfg_buf = [0u16; 256];
                let manufacturer = if HidD_GetManufacturerString(
                    handle,
                    mfg_buf.as_mut_ptr() as *mut c_void,
                    (mfg_buf.len() * 2) as u32,
                ) != 0
                {
                    from_wide_buf(&mfg_buf)
                } else {
                    String::new()
                };

                let mut prod_buf = [0u16; 256];
                let product = if HidD_GetProductString(
                    handle,
                    prod_buf.as_mut_ptr() as *mut c_void,
                    (prod_buf.len() * 2) as u32,
                ) != 0
                {
                    from_wide_buf(&prod_buf)
                } else {
                    String::new()
                };

                let mut preparsed = 0isize;
                let mut caps: HIDP_CAPS = zeroed();
                if HidD_GetPreparsedData(handle, &mut preparsed) != 0 {
                    let _ = HidP_GetCaps(preparsed, &mut caps) == HIDP_STATUS_SUCCESS;
                    HidD_FreePreparsedData(preparsed);
                }

                result.push(HidInterfaceInfo {
                    path,
                    vendor_id: attrs.VendorID,
                    product_id: attrs.ProductID,
                    version: attrs.VersionNumber,
                    manufacturer,
                    product,
                    usage_page: caps.UsagePage,
                    usage: caps.Usage,
                    input_len: caps.InputReportByteLength,
                    output_len: caps.OutputReportByteLength,
                    feature_len: caps.FeatureReportByteLength,
                });
            }

            CloseHandle(handle);
        }

        SetupDiDestroyDeviceInfoList(dev_info);
    }
    result
}

pub struct DeviceMutexGuard {
    handle: HANDLE,
    acquired: bool,
}

impl DeviceMutexGuard {
    pub fn acquire(vendor_id: u16, product_id: u16, timeout_ms: u32) -> Result<Self, String> {
        unsafe {
            let name = to_wide(&format!(
                "Local\\hidbat_dev_{vendor_id:04X}_{product_id:04X}"
            ));
            let handle = CreateMutexW(null(), 0, name.as_ptr());
            if handle.is_null() {
                return Err(format!("CreateMutexW failed ({})", GetLastError()));
            }
            let wait = WaitForSingleObject(handle, timeout_ms);
            if wait == WAIT_OBJECT_0 || wait == WAIT_ABANDONED {
                Ok(Self {
                    handle,
                    acquired: true,
                })
            } else {
                CloseHandle(handle);
                Err("device lock timed out".to_string())
            }
        }
    }
}

impl Drop for DeviceMutexGuard {
    fn drop(&mut self) {
        unsafe {
            if self.acquired {
                ReleaseMutex(self.handle);
            }
            CloseHandle(self.handle);
        }
    }
}

pub struct Win32HidTransport {
    feature_handle: Option<HANDLE>,
    read_handle: Option<HANDLE>,
    write_handle: Option<HANDLE>,
}

impl Win32HidTransport {
    pub fn open(path: &str, mode: AccessMode) -> Result<Self, String> {
        let wide = to_wide(path);
        unsafe {
            match mode {
                AccessMode::FeatureOnly => {
                    let handle = CreateFileW(
                        wide.as_ptr(),
                        0,
                        FILE_SHARE_READ | FILE_SHARE_WRITE,
                        null(),
                        OPEN_EXISTING,
                        0,
                        null_mut(),
                    );
                    if handle == INVALID_HANDLE_VALUE || handle.is_null() {
                        return Err(format!("CreateFileW(feature) failed ({})", GetLastError()));
                    }
                    Ok(Self {
                        feature_handle: Some(handle),
                        read_handle: None,
                        write_handle: None,
                    })
                }
                AccessMode::ReadWrite => {
                    let read_handle = CreateFileW(
                        wide.as_ptr(),
                        GENERIC_READ,
                        FILE_SHARE_READ | FILE_SHARE_WRITE,
                        null(),
                        OPEN_EXISTING,
                        FILE_FLAG_OVERLAPPED,
                        null_mut(),
                    );
                    if read_handle == INVALID_HANDLE_VALUE || read_handle.is_null() {
                        return Err(format!("CreateFileW(read) failed ({})", GetLastError()));
                    }
                    let write_handle = CreateFileW(
                        wide.as_ptr(),
                        GENERIC_WRITE,
                        FILE_SHARE_READ | FILE_SHARE_WRITE,
                        null(),
                        OPEN_EXISTING,
                        FILE_FLAG_OVERLAPPED,
                        null_mut(),
                    );
                    if write_handle == INVALID_HANDLE_VALUE || write_handle.is_null() {
                        let err = GetLastError();
                        CloseHandle(read_handle);
                        return Err(format!("CreateFileW(write) failed ({err})"));
                    }
                    Ok(Self {
                        feature_handle: None,
                        read_handle: Some(read_handle),
                        write_handle: Some(write_handle),
                    })
                }
            }
        }
    }
}

impl Drop for Win32HidTransport {
    fn drop(&mut self) {
        unsafe {
            if let Some(handle) = self.feature_handle {
                CloseHandle(handle);
            }
            if let Some(handle) = self.read_handle {
                CloseHandle(handle);
            }
            if let Some(handle) = self.write_handle {
                CloseHandle(handle);
            }
        }
    }
}

impl HidTransport for Win32HidTransport {
    fn set_feature(&mut self, report: &[u8]) -> Result<(), String> {
        let handle = self
            .feature_handle
            .or(self.write_handle)
            .ok_or_else(|| "no handle for SetFeature".to_string())?;
        let mut buf = report.to_vec();
        unsafe {
            if HidD_SetFeature(handle, buf.as_mut_ptr() as *const c_void, buf.len() as u32) == 0 {
                return Err(format!("HidD_SetFeature failed ({})", GetLastError()));
            }
        }
        Ok(())
    }

    fn get_feature(&mut self, report_id: u8, len: usize) -> Result<Vec<u8>, String> {
        let handle = self
            .feature_handle
            .or(self.read_handle)
            .ok_or_else(|| "no handle for GetFeature".to_string())?;
        let mut buf = vec![0u8; len];
        if !buf.is_empty() {
            buf[0] = report_id;
        }
        unsafe {
            if HidD_GetFeature(handle, buf.as_mut_ptr() as *mut c_void, buf.len() as u32) == 0 {
                return Err(format!("HidD_GetFeature failed ({})", GetLastError()));
            }
        }
        Ok(buf)
    }

    fn write_output(&mut self, report: &[u8]) -> Result<(), String> {
        let handle = self
            .write_handle
            .ok_or_else(|| "no write handle for WriteFile".to_string())?;
        unsafe {
            let event = CreateEventW(null(), 1, 0, null());
            if event.is_null() {
                return Err(format!("CreateEventW failed ({})", GetLastError()));
            }
            let mut ov: OVERLAPPED = zeroed();
            ov.hEvent = event;
            let mut written = 0u32;
            let ok = WriteFile(
                handle,
                report.as_ptr(),
                report.len() as u32,
                &mut written,
                &mut ov,
            );
            let result = if ok != 0 {
                Ok(())
            } else {
                let err = GetLastError();
                if err == ERROR_IO_PENDING {
                    let wait = WaitForSingleObject(event, 1000);
                    if wait == WAIT_OBJECT_0 {
                        let mut done = 0u32;
                        if GetOverlappedResult(handle, &ov, &mut done, 0) != 0 {
                            Ok(())
                        } else {
                            Err(format!("WriteFile overlapped failed ({})", GetLastError()))
                        }
                    } else {
                        CancelIoEx(handle, &ov);
                        let mut done = 0u32;
                        GetOverlappedResult(handle, &ov, &mut done, 1);
                        Err("WriteFile timed out".to_string())
                    }
                } else {
                    Err(format!("WriteFile failed ({err})"))
                }
            };
            CloseHandle(event);
            result
        }
    }

    fn read_input(&mut self, len: usize, timeout: Duration) -> Result<Option<Vec<u8>>, String> {
        let handle = self
            .read_handle
            .ok_or_else(|| "no read handle for ReadFile".to_string())?;
        let mut buf = vec![0u8; len];
        let timeout_ms = timeout.as_millis().min(u32::MAX as u128) as u32;
        unsafe {
            let event = CreateEventW(null(), 1, 0, null());
            if event.is_null() {
                return Err(format!("CreateEventW failed ({})", GetLastError()));
            }
            let mut ov: OVERLAPPED = zeroed();
            ov.hEvent = event;
            let mut read_bytes = 0u32;
            let ok = ReadFile(
                handle,
                buf.as_mut_ptr(),
                buf.len() as u32,
                &mut read_bytes,
                &mut ov,
            );
            let result = if ok != 0 {
                buf.truncate(read_bytes as usize);
                Ok(Some(buf))
            } else {
                let err = GetLastError();
                if err == ERROR_IO_PENDING {
                    let wait = WaitForSingleObject(event, timeout_ms);
                    if wait == WAIT_OBJECT_0 {
                        let mut done = 0u32;
                        if GetOverlappedResult(handle, &ov, &mut done, 0) != 0 {
                            buf.truncate(done as usize);
                            Ok(Some(buf))
                        } else {
                            Err(format!("ReadFile overlapped failed ({})", GetLastError()))
                        }
                    } else {
                        CancelIoEx(handle, &ov);
                        let mut done = 0u32;
                        GetOverlappedResult(handle, &ov, &mut done, 1);
                        Ok(None)
                    }
                } else {
                    Err(format!("ReadFile failed ({err})"))
                }
            };
            CloseHandle(event);
            result
        }
    }
}

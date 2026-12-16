use crate::model::{now_epoch_secs, BatteryReading, ChargeState, DeviceKind, DeviceSnapshot};
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
struct BtDevNode {
    container_id: String,
    instance_id: String,
    name: String,
    service: String,
    battery: Option<u8>,
    connected: bool,
}

pub fn read_connected_bluetooth_devices(debug: bool) -> Vec<DeviceSnapshot> {
    let nodes = imp::enumerate_bluetooth_nodes();
    if debug {
        for node in &nodes {
            if node.battery.is_some() || node.connected {
                eprintln!(
                    "[bluetooth] cid={} conn={} bat={:?} svc='{}' name='{}'",
                    &node.container_id[..node.container_id.len().min(8)],
                    node.connected,
                    node.battery,
                    node.service,
                    node.name
                );
            }
        }
    }
    aggregate_nodes(nodes, now_epoch_secs())
}

fn aggregate_nodes(nodes: Vec<BtDevNode>, now: u64) -> Vec<DeviceSnapshot> {
    #[derive(Default)]
    struct Group {
        root_name: Option<String>,
        fallback_name: Option<String>,
        battery: Option<u8>,
        connected: bool,
        services: Vec<String>,
        vendor_id: Option<u16>,
        product_id: Option<u16>,
    }

    let mut groups: BTreeMap<String, Group> = BTreeMap::new();
    for node in nodes {
        if node.container_id.is_empty() {
            continue;
        }
        let entry = groups.entry(node.container_id.clone()).or_default();
        if node.connected {
            entry.connected = true;
        }
        if let Some(pct) = node.battery {
            if pct <= 100 {
                entry.battery = Some(pct);
            }
        }
        if !node.service.is_empty() {
            entry.services.push(node.service.to_ascii_lowercase());
        }
        let inst_upper = node.instance_id.to_ascii_uppercase();
        if entry.vendor_id.is_none() {
            entry.vendor_id = parse_bt_hex_id(&inst_upper, "VID&");
        }
        if entry.product_id.is_none() {
            entry.product_id = parse_bt_hex_id(&inst_upper, "PID&");
        }
        let is_root =
            inst_upper.starts_with("BTHENUM\\DEV_") || inst_upper.starts_with("BTHLE\\DEV_");
        if is_root && !node.name.is_empty() {
            entry.root_name = Some(node.name);
        } else if entry.fallback_name.is_none() && !node.name.is_empty() {
            entry.fallback_name = Some(clean_bt_name(&node.name));
        }
    }

    let mut snapshots = Vec::new();
    for (container_id, group) in groups {
        if !group.connected {
            continue;
        }
        let Some(percent) = group.battery else {
            continue;
        };
        let name = group
            .root_name
            .or(group.fallback_name)
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| "Bluetooth Device".to_string());
        let kind = infer_kind(&name, &group.services);
        let mut reading = BatteryReading::online(percent, ChargeState::Unknown);
        reading.detail = Some("Windows Bluetooth PnP".to_string());

        snapshots.push(DeviceSnapshot {
            id: format!("bt:{container_id}"),
            name,
            kind,
            vendor_id: group.vendor_id.unwrap_or(0),
            product_id: group.product_id.unwrap_or(0),
            protocol: "bluetooth_pnp".to_string(),
            reading,
            updated_at: now,
            last_good_percent: Some(percent),
            last_good_at: Some(now),
        });
    }
    snapshots
}

fn parse_bt_hex_id(upper: &str, marker: &str) -> Option<u16> {
    let idx = upper.find(marker)?;
    let after = &upper[idx + marker.len()..];
    let hex_len = after
        .bytes()
        .take_while(|byte| byte.is_ascii_hexdigit())
        .count();
    if hex_len < 4 {
        return None;
    }
    let last4 = &after[hex_len - 4..hex_len];
    u16::from_str_radix(last4, 16).ok().filter(|&val| val != 0)
}

fn clean_bt_name(raw: &str) -> String {
    let suffixes = [
        " Hands-Free AG Audio",
        " Hands-Free AG",
        " Hands-Free",
        " Stereo",
        " Avrcp Transport",
        " Battery Service",
    ];
    let mut name = raw.trim().to_string();
    for suffix in suffixes {
        if let Some(stripped) = name.strip_suffix(suffix) {
            name = stripped.trim().to_string();
        }
    }
    name
}

fn infer_kind(name: &str, services: &[String]) -> DeviceKind {
    let lower = name.to_ascii_lowercase();
    if lower.contains("mouse") || lower.contains("鼠标") {
        return DeviceKind::Mouse;
    }
    if lower.contains("keyboard") || lower.contains("keychron") || lower.contains("键盘") {
        return DeviceKind::Keyboard;
    }
    if lower.contains("xbox")
        || lower.contains("controller")
        || lower.contains("gamepad")
        || lower.contains("dualsense")
        || lower.contains("dualshock")
        || lower.contains("pro controller")
        || lower.contains("手柄")
    {
        return DeviceKind::Gamepad;
    }
    if lower.contains("airpods")
        || lower.contains("buds")
        || lower.contains("pods")
        || lower.contains("enco")
        || lower.contains("headset")
        || lower.contains("headphone")
        || lower.contains("earbud")
        || lower.contains("wh-")
        || lower.contains("wf-")
        || lower.contains("耳机")
        || services
            .iter()
            .any(|svc| svc.contains("bthhfenum") || svc.contains("btha2dp"))
    {
        return DeviceKind::Headset;
    }
    DeviceKind::Other
}

#[cfg(windows)]
mod imp {
    use super::BtDevNode;
    use std::mem::{size_of, zeroed};
    use std::ptr::{null, null_mut};
    use windows_sys::core::GUID;
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW,
        SetupDiGetDevicePropertyW, DIGCF_ALLCLASSES, DIGCF_PRESENT, SP_DEVINFO_DATA,
    };
    use windows_sys::Win32::Devices::Properties::DEVPROPKEY;
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;

    const KEY_BT_BATTERY: DEVPROPKEY = DEVPROPKEY {
        fmtid: GUID {
            data1: 0x104E_A319,
            data2: 0x6EE2,
            data3: 0x4701,
            data4: [0xBD, 0x47, 0x8D, 0xDB, 0xF4, 0x25, 0xBB, 0xE5],
        },
        pid: 2,
    };

    const KEY_BT_CONNECTED: DEVPROPKEY = DEVPROPKEY {
        fmtid: GUID {
            data1: 0x83DA_6326,
            data2: 0x97A6,
            data3: 0x4088,
            data4: [0x94, 0x53, 0xA1, 0x92, 0x3F, 0x57, 0x3B, 0x29],
        },
        pid: 15,
    };

    const KEY_FRIENDLY_NAME: DEVPROPKEY = DEVPROPKEY {
        fmtid: GUID {
            data1: 0xA45C_254E,
            data2: 0xDF1C,
            data3: 0x4EFD,
            data4: [0x80, 0x20, 0x67, 0xD1, 0x46, 0xA8, 0x50, 0xE0],
        },
        pid: 14,
    };

    const KEY_DEVICE_DESC: DEVPROPKEY = DEVPROPKEY {
        fmtid: GUID {
            data1: 0xA45C_254E,
            data2: 0xDF1C,
            data3: 0x4EFD,
            data4: [0x80, 0x20, 0x67, 0xD1, 0x46, 0xA8, 0x50, 0xE0],
        },
        pid: 2,
    };

    const KEY_SERVICE: DEVPROPKEY = DEVPROPKEY {
        fmtid: GUID {
            data1: 0xA45C_254E,
            data2: 0xDF1C,
            data3: 0x4EFD,
            data4: [0x80, 0x20, 0x67, 0xD1, 0x46, 0xA8, 0x50, 0xE0],
        },
        pid: 6,
    };

    const KEY_CONTAINER_ID: DEVPROPKEY = DEVPROPKEY {
        fmtid: GUID {
            data1: 0x8C7E_D206,
            data2: 0x3F8A,
            data3: 0x4827,
            data4: [0xB3, 0xAB, 0xAE, 0x9E, 0x1F, 0xAE, 0xFC, 0x6C],
        },
        pid: 2,
    };

    const KEY_INSTANCE_ID: DEVPROPKEY = DEVPROPKEY {
        fmtid: GUID {
            data1: 0x78C3_4FC8,
            data2: 0x104A,
            data3: 0x4ACA,
            data4: [0x9E, 0xA4, 0x52, 0x4D, 0x52, 0x99, 0x6E, 0x57],
        },
        pid: 256,
    };

    pub fn enumerate_bluetooth_nodes() -> Vec<BtDevNode> {
        let mut nodes = Vec::new();
        unsafe {
            let dev_info =
                SetupDiGetClassDevsW(null(), null(), null_mut(), DIGCF_ALLCLASSES | DIGCF_PRESENT);
            if dev_info == INVALID_HANDLE_VALUE as isize || dev_info == 0 {
                return nodes;
            }

            let mut index = 0u32;
            loop {
                let mut info: SP_DEVINFO_DATA = zeroed();
                info.cbSize = size_of::<SP_DEVINFO_DATA>() as u32;
                if SetupDiEnumDeviceInfo(dev_info, index, &mut info) == 0 {
                    break;
                }
                index += 1;

                let instance_id = get_string_prop(dev_info, &info, &KEY_INSTANCE_ID);
                let upper = instance_id.to_ascii_uppercase();
                if !(upper.starts_with("BTHENUM\\")
                    || upper.starts_with("BTHLE\\")
                    || upper.starts_with("BTHLEDEVICE\\"))
                {
                    continue;
                }

                let container_id = get_guid_prop(dev_info, &info, &KEY_CONTAINER_ID);
                if container_id.is_empty() {
                    continue;
                }
                let friendly = get_string_prop(dev_info, &info, &KEY_FRIENDLY_NAME);
                let name = if friendly.is_empty() {
                    get_string_prop(dev_info, &info, &KEY_DEVICE_DESC)
                } else {
                    friendly
                };
                let service = get_string_prop(dev_info, &info, &KEY_SERVICE);
                let battery = get_u8_prop(dev_info, &info, &KEY_BT_BATTERY);
                let connected = get_u8_prop(dev_info, &info, &KEY_BT_CONNECTED)
                    .map(|val| val != 0)
                    .unwrap_or(false);

                nodes.push(BtDevNode {
                    container_id,
                    instance_id,
                    name,
                    service,
                    battery,
                    connected,
                });
            }

            SetupDiDestroyDeviceInfoList(dev_info);
        }
        nodes
    }

    unsafe fn get_string_prop(dev_info: isize, info: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> String {
        let mut prop_type = 0u32;
        let mut required = 0u32;
        let mut buf = [0u16; 256];
        if SetupDiGetDevicePropertyW(
            dev_info,
            info,
            key,
            &mut prop_type,
            buf.as_mut_ptr() as *mut u8,
            (buf.len() * 2) as u32,
            &mut required,
            0,
        ) == 0
        {
            return String::new();
        }
        let len = buf.iter().position(|&ch| ch == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..len]).trim().to_string()
    }

    unsafe fn get_u8_prop(dev_info: isize, info: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<u8> {
        let mut prop_type = 0u32;
        let mut required = 0u32;
        let mut value = 0u8;
        if SetupDiGetDevicePropertyW(
            dev_info,
            info,
            key,
            &mut prop_type,
            &mut value,
            1,
            &mut required,
            0,
        ) != 0
        {
            Some(value)
        } else {
            None
        }
    }

    unsafe fn get_guid_prop(dev_info: isize, info: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> String {
        let mut prop_type = 0u32;
        let mut required = 0u32;
        let mut guid: GUID = zeroed();
        if SetupDiGetDevicePropertyW(
            dev_info,
            info,
            key,
            &mut prop_type,
            (&mut guid as *mut GUID) as *mut u8,
            size_of::<GUID>() as u32,
            &mut required,
            0,
        ) == 0
        {
            return String::new();
        }
        format!(
            "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
            guid.data1,
            guid.data2,
            guid.data3,
            guid.data4[0],
            guid.data4[1],
            guid.data4[2],
            guid.data4[3],
            guid.data4[4],
            guid.data4[5],
            guid.data4[6],
            guid.data4[7],
        )
    }
}

#[cfg(not(windows))]
mod imp {
    use super::BtDevNode;
    pub fn enumerate_bluetooth_nodes() -> Vec<BtDevNode> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ReadStatus;

    #[test]
    fn filters_disconnected_bluetooth_devices_with_stale_battery() {
        let nodes = vec![
            BtDevNode {
                container_id: "489aaba9-0000-0000-0000-000000000000".into(),
                instance_id: "BTHENUM\\DEV_00A41C33F93F\\ROOT".into(),
                name: "OPPO Enco Free4".into(),
                service: String::new(),
                battery: None,
                connected: false,
            },
            BtDevNode {
                container_id: "489aaba9-0000-0000-0000-000000000000".into(),
                instance_id: "BTHENUM\\{0000111E}\\HF".into(),
                name: "OPPO Enco Free4 Hands-Free AG".into(),
                service: "BthHFEnum".into(),
                battery: Some(80),
                connected: false,
            },
        ];
        let devices = aggregate_nodes(nodes, 100);
        assert!(devices.is_empty());
    }

    #[test]
    fn groups_connected_bluetooth_container_with_clean_name_and_kind() {
        let nodes = vec![
            BtDevNode {
                container_id: "489aaba9-0000-0000-0000-000000000000".into(),
                instance_id: "BTHENUM\\DEV_00A41C33F93F\\ROOT".into(),
                name: "OPPO Enco Free4".into(),
                service: String::new(),
                battery: None,
                connected: true,
            },
            BtDevNode {
                container_id: "489aaba9-0000-0000-0000-000000000000".into(),
                instance_id: "BTHENUM\\{0000111E}\\HF".into(),
                name: "OPPO Enco Free4 Hands-Free AG".into(),
                service: "BthHFEnum".into(),
                battery: Some(80),
                connected: true,
            },
            BtDevNode {
                container_id: "a7936e3b-0000-0000-0000-000000000000".into(),
                instance_id: "BTHLE\\DEV_E00C454EB8CE\\ROOT".into(),
                name: "BT Keyboard".into(),
                service: "BthLEEnum".into(),
                battery: Some(72),
                connected: true,
            },
        ];
        let devices = aggregate_nodes(nodes, 200);
        assert_eq!(devices.len(), 2);

        let buds = devices
            .iter()
            .find(|d| d.name == "OPPO Enco Free4")
            .expect("buds");
        assert_eq!(buds.kind, DeviceKind::Headset);
        assert_eq!(buds.reading.percent, Some(80));
        assert_eq!(buds.reading.status, ReadStatus::Online);

        let kb = devices
            .iter()
            .find(|d| d.name == "BT Keyboard")
            .expect("kb");
        assert_eq!(kb.kind, DeviceKind::Keyboard);
        assert_eq!(kb.reading.percent, Some(72));
    }

    #[test]
    fn extracts_vid_and_pid_from_ble_gatt_instance_id() {
        let nodes = vec![
            BtDevNode {
                container_id: "9701017a-5769-56ae-abdd-810ffc5ee17b".into(),
                instance_id: "BTHLE\\DEV_EEC592E0B2B3\\8&A9F9E0&0&EEC592E0B2B3".into(),
                name: "BT5.0 Mouse".into(),
                service: "BthLEEnum".into(),
                battery: Some(80),
                connected: true,
            },
            BtDevNode {
                container_id: "9701017a-5769-56ae-abdd-810ffc5ee17b".into(),
                instance_id: "BTHLEDEVICE\\{0000180F-0000-1000-8000-00805F9B34FB}_DEV_VID&0225A7_PID&FA6C_REV&0300_EEC592E0B2B3\\9&8A0101F&0&0014".into(),
                name: "Battery Service".into(),
                service: String::new(),
                battery: None,
                connected: true,
            },
        ];
        let devices = aggregate_nodes(nodes, 300);
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].vendor_id, 0x25A7);
        assert_eq!(devices[0].product_id, 0xFA6C);
        assert_eq!(devices[0].kind, DeviceKind::Mouse);
        assert_eq!(devices[0].reading.percent, Some(80));
    }
}

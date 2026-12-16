use super::{format_hex, ProtocolDriver};
use crate::hid::{AccessMode, HidTransport};
use crate::model::{BatteryReading, ChargeState, DeviceKind};
use crate::registry::DeviceSpec;
use std::thread;
use std::time::Duration;

const REPORT_LEN: usize = 65;
const CMD_STATUS_F7: u8 = 0xF7;
const CMD_WIRED_BATTERY_82: u8 = 0x82;

pub struct RongyuanF7Driver;

#[derive(Clone, Copy, PartialEq, Eq)]
enum SlotTarget {
    Keyboard,
    Mouse,
    Auto,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StatusParse {
    Valid(u8),
    Sleeping,
    Invalid,
}

impl RongyuanF7Driver {
    fn build_f7_request(with_checksum: bool) -> [u8; REPORT_LEN] {
        let mut pkt = [0u8; REPORT_LEN];
        pkt[1] = CMD_STATUS_F7;
        if with_checksum {
            pkt[8] = 0xFFu8.wrapping_sub(CMD_STATUS_F7);
        }
        pkt
    }

    fn build_wired_82_request() -> [u8; REPORT_LEN] {
        let mut pkt = [0u8; REPORT_LEN];
        pkt[1] = CMD_WIRED_BATTERY_82;
        pkt[8] = 0xFFu8.wrapping_sub(CMD_WIRED_BATTERY_82);
        pkt
    }

    fn parse_f7_reply(reply: &[u8], slot: SlotTarget) -> StatusParse {
        if reply.len() < 10 {
            return StatusParse::Invalid;
        }
        if reply[0] != 0x00 || reply[1] > 1 || reply[9] == 1 {
            return StatusParse::Invalid;
        }
        let paired = reply[7];
        if !matches!(paired, 1..=3) {
            return StatusParse::Invalid;
        }
        let use_mouse = match slot {
            SlotTarget::Mouse => {
                if paired == 1 {
                    return StatusParse::Invalid;
                }
                true
            }
            SlotTarget::Keyboard => {
                if paired == 2 {
                    return StatusParse::Invalid;
                }
                false
            }
            SlotTarget::Auto => paired == 2,
        };
        let (level, offline) = if use_mouse {
            (reply[3], reply[5])
        } else {
            (reply[2], reply[4])
        };
        if offline == 1 {
            return StatusParse::Sleeping;
        }
        if offline == 0 && (1..=100).contains(&level) {
            return StatusParse::Valid(level);
        }
        StatusParse::Invalid
    }

    fn parse_wired_82_reply(reply: &[u8]) -> Option<u8> {
        if reply.len() < 3 {
            return None;
        }
        if reply[0] != 0x00 || reply[1] != CMD_WIRED_BATTERY_82 {
            return None;
        }
        let level = reply[2];
        if (1..=100).contains(&level) {
            Some(level)
        } else {
            None
        }
    }

    fn query_f7(
        transport: &mut dyn HidTransport,
        with_checksum: bool,
        slot: SlotTarget,
        debug: bool,
    ) -> Result<StatusParse, String> {
        let req = Self::build_f7_request(with_checksum);
        for attempt in 0..2 {
            if attempt > 0 {
                thread::sleep(Duration::from_millis(60));
            }
            if debug {
                eprintln!(
                    "[rongyuan_f7] TX f7 checksum={with_checksum} attempt={attempt}: {}",
                    format_hex(&req[..10])
                );
            }
            transport.set_feature(&req)?;
            thread::sleep(Duration::from_millis(30));
            let reply = transport.get_feature(0, REPORT_LEN)?;
            if debug {
                eprintln!(
                    "[rongyuan_f7] RX f7: {}",
                    format_hex(&reply[..reply.len().min(12)])
                );
            }
            let parsed = Self::parse_f7_reply(&reply, slot);
            if parsed != StatusParse::Invalid {
                return Ok(parsed);
            }
        }
        Ok(StatusParse::Invalid)
    }

    fn query_wired_82(transport: &mut dyn HidTransport, debug: bool) -> Result<Option<u8>, String> {
        let req = Self::build_wired_82_request();
        if debug {
            eprintln!("[rongyuan_f7] TX wired 0x82: {}", format_hex(&req[..10]));
        }
        transport.set_feature(&req)?;
        thread::sleep(Duration::from_millis(25));
        let reply = transport.get_feature(0, REPORT_LEN)?;
        if debug {
            eprintln!(
                "[rongyuan_f7] RX wired 0x82: {}",
                format_hex(&reply[..reply.len().min(10)])
            );
        }
        Ok(Self::parse_wired_82_reply(&reply))
    }
}

fn parse_slot(spec: &DeviceSpec) -> Result<SlotTarget, String> {
    match spec.params.get("slot").and_then(|val| val.as_str()) {
        None => Ok(match spec.kind {
            DeviceKind::Keyboard => SlotTarget::Keyboard,
            DeviceKind::Mouse => SlotTarget::Mouse,
            _ => SlotTarget::Auto,
        }),
        Some("keyboard") => Ok(SlotTarget::Keyboard),
        Some("mouse") => Ok(SlotTarget::Mouse),
        Some("auto") => Ok(SlotTarget::Auto),
        Some(other) => Err(format!(
            "rongyuan_f7: invalid slot '{other}' (expected 'keyboard', 'mouse', or 'auto')"
        )),
    }
}

fn parse_bool_param(spec: &DeviceSpec, key: &str, default: bool) -> Result<bool, String> {
    match spec.params.get(key) {
        None => Ok(default),
        Some(val) => val
            .as_bool()
            .ok_or_else(|| format!("rongyuan_f7: '{key}' must be a boolean")),
    }
}

impl ProtocolDriver for RongyuanF7Driver {
    fn name(&self) -> &'static str {
        "rongyuan_f7"
    }

    fn access_mode(&self, _spec: &DeviceSpec) -> AccessMode {
        AccessMode::FeatureOnly
    }

    fn validate_spec(&self, spec: &DeviceSpec) -> Result<(), String> {
        let _ = parse_slot(spec)?;
        let _ = parse_bool_param(spec, "checksum", false)?;
        let _ = parse_bool_param(spec, "allow_wired_82", true)?;
        Ok(())
    }

    fn read_battery(
        &self,
        transport: &mut dyn HidTransport,
        spec: &DeviceSpec,
        debug: bool,
    ) -> BatteryReading {
        let slot = match parse_slot(spec) {
            Ok(val) => val,
            Err(err) => return BatteryReading::error(err),
        };
        let prefer_checksum = match parse_bool_param(spec, "checksum", false) {
            Ok(val) => val,
            Err(err) => return BatteryReading::error(err),
        };
        let allow_wired_82 = match parse_bool_param(spec, "allow_wired_82", true) {
            Ok(val) => val,
            Err(err) => return BatteryReading::error(err),
        };

        let modes = [prefer_checksum, !prefer_checksum];
        for with_checksum in modes {
            match Self::query_f7(transport, with_checksum, slot, debug) {
                Ok(StatusParse::Valid(percent)) => {
                    let mut reading = BatteryReading::online(percent, ChargeState::Unknown);
                    reading.detail = Some("rongyuan 0xF7".to_string());
                    return reading;
                }
                Ok(StatusParse::Sleeping) => {
                    return BatteryReading::sleeping("设备休眠或未连接");
                }
                Ok(StatusParse::Invalid) => continue,
                Err(err) => return BatteryReading::error(err),
            }
        }

        if allow_wired_82 {
            match Self::query_wired_82(transport, debug) {
                Ok(Some(percent)) => {
                    let mut reading = BatteryReading::online(percent, ChargeState::Unknown);
                    reading.detail = Some("rongyuan 0x82".to_string());
                    return reading;
                }
                Ok(None) => {}
                Err(err) => return BatteryReading::error(err),
            }
        }

        BatteryReading::sleeping("设备休眠或未连接")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::mock::MockTransport;
    use crate::model::ReadStatus;

    fn make_spec(kind: DeviceKind) -> DeviceSpec {
        DeviceSpec {
            id: "royalaxe-r108".into(),
            group: None,
            name: "ROYALAXE R108".into(),
            kind,
            vendor_id: 0x3151,
            product_id: 0x4007,
            bluetooth_vendor_id: None,
            bluetooth_pids: Vec::new(),
            product_contains: Some("ROYALAXE R108".into()),
            usage_page: Some(0xFFFF),
            usage: Some(0x0002),
            input_len: None,
            output_len: None,
            feature_len: Some(65),
            protocol: "rongyuan_f7".into(),
            params: toml::Table::new(),
        }
    }

    fn f7_reply(kb_pct: u8, ms_pct: u8, kb_off: u8, ms_off: u8, paired: u8) -> Vec<u8> {
        let mut pkt = vec![0u8; REPORT_LEN];
        pkt[0] = 0x00;
        pkt[1] = 0x00;
        pkt[2] = kb_pct;
        pkt[3] = ms_pct;
        pkt[4] = kb_off;
        pkt[5] = ms_off;
        pkt[6] = 0x01;
        pkt[7] = paired;
        pkt
    }

    #[test]
    fn reads_keyboard_battery_from_bare_f7() {
        let mut transport = MockTransport::default();
        transport
            .feature_replies
            .push_back(Ok(f7_reply(76, 0, 0, 1, 1)));

        let reading =
            RongyuanF7Driver.read_battery(&mut transport, &make_spec(DeviceKind::Keyboard), false);
        assert_eq!(reading.status, ReadStatus::Online);
        assert_eq!(reading.percent, Some(76));
        assert_eq!(transport.sent_features[0][1], 0xF7);
        assert_eq!(transport.sent_features[0][8], 0x00);
    }

    #[test]
    fn falls_back_to_checksummed_f7_when_bare_echoes() {
        let mut transport = MockTransport::default();
        let mut echo = vec![0u8; REPORT_LEN];
        echo[1] = 0xF7;
        transport.feature_replies.push_back(Ok(echo.clone()));
        transport.feature_replies.push_back(Ok(echo));
        transport
            .feature_replies
            .push_back(Ok(f7_reply(54, 0, 0, 1, 1)));

        let reading =
            RongyuanF7Driver.read_battery(&mut transport, &make_spec(DeviceKind::Keyboard), false);
        assert_eq!(reading.status, ReadStatus::Online);
        assert_eq!(reading.percent, Some(54));
        assert_eq!(transport.sent_features[2][1], 0xF7);
        assert_eq!(transport.sent_features[2][8], 0x08);
    }

    #[test]
    fn reports_sleeping_when_keyboard_offline_flag_is_set() {
        let mut transport = MockTransport::default();
        transport
            .feature_replies
            .push_back(Ok(f7_reply(76, 0, 1, 1, 1)));

        let reading =
            RongyuanF7Driver.read_battery(&mut transport, &make_spec(DeviceKind::Keyboard), false);
        assert_eq!(reading.status, ReadStatus::Sleeping);
        assert_eq!(reading.percent, None);
    }

    #[test]
    fn reads_mouse_slot_and_falls_back_to_wired_82() {
        let mut mouse_transport = MockTransport::default();
        mouse_transport
            .feature_replies
            .push_back(Ok(f7_reply(0, 88, 1, 0, 2)));
        let mouse_reading = RongyuanF7Driver.read_battery(
            &mut mouse_transport,
            &make_spec(DeviceKind::Mouse),
            false,
        );
        assert_eq!(mouse_reading.percent, Some(88));

        let mut wired_transport = MockTransport::default();
        let zeros = vec![0u8; REPORT_LEN];
        for _ in 0..4 {
            wired_transport.feature_replies.push_back(Ok(zeros.clone()));
        }
        let mut wired_reply = vec![0u8; REPORT_LEN];
        wired_reply[0] = 0x00;
        wired_reply[1] = 0x82;
        wired_reply[2] = 91;
        wired_transport.feature_replies.push_back(Ok(wired_reply));
        let wired_reading = RongyuanF7Driver.read_battery(
            &mut wired_transport,
            &make_spec(DeviceKind::Keyboard),
            false,
        );
        assert_eq!(wired_reading.status, ReadStatus::Online);
        assert_eq!(wired_reading.percent, Some(91));
        assert_eq!(wired_transport.sent_features.last().unwrap()[1], 0x82);
        assert_eq!(wired_transport.sent_features.last().unwrap()[8], 0x7D);
    }
}

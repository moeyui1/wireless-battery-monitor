use super::{format_hex, ProtocolDriver};
use crate::hid::{AccessMode, HidTransport};
use crate::model::{BatteryReading, ChargeState};
use crate::registry::DeviceSpec;
use std::time::Duration;

const REPORT_ID_LONG: u8 = 0x11;
const REPORT_LEN_LONG: usize = 20;
const SW_ID: u8 = 0x0A;

const FEATURE_UNIFIED_BATTERY: u16 = 0x1004;
const FEATURE_BATTERY_STATUS: u16 = 0x1000;
const FEATURE_BATTERY_VOLTAGE: u16 = 0x1001;

const HIDPP_ERROR_MARKER: u8 = 0x8F;
const HIDPP_20_ERROR_MARKER: u8 = 0xFF;

pub struct LogitechHidppDriver;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Chemistry {
    LiIon,
    Alkaline,
}

impl LogitechHidppDriver {
    fn build_long_request(
        dev_idx: u8,
        feature_idx: u8,
        func: u8,
        params: &[u8],
    ) -> [u8; REPORT_LEN_LONG] {
        let mut pkt = [0u8; REPORT_LEN_LONG];
        pkt[0] = REPORT_ID_LONG;
        pkt[1] = dev_idx;
        pkt[2] = feature_idx;
        pkt[3] = ((func & 0x0F) << 4) | (SW_ID & 0x0F);
        let copy_len = params.len().min(REPORT_LEN_LONG - 4);
        pkt[4..4 + copy_len].copy_from_slice(&params[..copy_len]);
        pkt
    }

    fn exchange(
        transport: &mut dyn HidTransport,
        dev_idx: u8,
        feature_idx: u8,
        func: u8,
        params: &[u8],
        debug: bool,
    ) -> Result<Option<Vec<u8>>, String> {
        let req = Self::build_long_request(dev_idx, feature_idx, func, params);
        let expected_func_sw = req[3];

        for attempt in 0..2 {
            if debug {
                eprintln!(
                    "[logitech_hidpp] TX attempt={attempt}: {}",
                    format_hex(&req[..10])
                );
            }
            transport.write_output(&req)?;
            for _ in 0..6 {
                let reply =
                    match transport.read_input(REPORT_LEN_LONG, Duration::from_millis(120))? {
                        Some(data) => data,
                        None => continue,
                    };
                if reply.len() < 7 {
                    continue;
                }
                if debug {
                    eprintln!(
                        "[logitech_hidpp] RX: {}",
                        format_hex(&reply[..reply.len().min(12)])
                    );
                }
                if reply[1] != dev_idx {
                    continue;
                }
                if reply[2] == HIDPP_ERROR_MARKER || reply[2] == HIDPP_20_ERROR_MARKER {
                    let err_code = reply.get(5).copied().unwrap_or(0);
                    // 0x08 ResourceError / 0x09 UnknownDevice usually means sleeping or off
                    if err_code == 0x08 || err_code == 0x09 {
                        return Ok(None);
                    }
                    return Ok(None);
                }
                if reply[2] == feature_idx && reply[3] == expected_func_sw {
                    return Ok(Some(reply));
                }
            }
        }
        Ok(None)
    }

    fn discover_feature(
        transport: &mut dyn HidTransport,
        dev_idx: u8,
        feature_id: u16,
        debug: bool,
    ) -> Result<Option<u8>, String> {
        let [hi, lo] = feature_id.to_be_bytes();
        let Some(reply) = Self::exchange(transport, dev_idx, 0x00, 0x00, &[hi, lo], debug)? else {
            return Ok(None);
        };
        let idx = reply.get(4).copied().unwrap_or(0);
        if idx == 0 {
            Ok(None)
        } else {
            Ok(Some(idx))
        }
    }

    fn parse_unified_battery(reply: &[u8]) -> Option<BatteryReading> {
        // 0x1004 func 1 (get_status):
        // [4]=state_of_charge (0..=100), [5]=level_flags, [6]=charging_status
        // charging_status: 0=discharging, 1=charging, 2=slow_charging, 3=full, 4=error
        let soc = *reply.get(4)?;
        let status = *reply.get(6)?;
        if soc > 100 {
            return None;
        }
        let charge = match status {
            0 => ChargeState::Discharging,
            1 | 2 => ChargeState::Charging,
            3 => ChargeState::Full,
            _ => ChargeState::Unknown,
        };
        let mut reading = BatteryReading::online(soc, charge);
        reading.detail = Some(format!("hid++ 0x1004 status={status}"));
        Some(reading)
    }

    fn parse_battery_status(reply: &[u8]) -> Option<BatteryReading> {
        // 0x1000 func 0 (get_battery_level_status):
        // [4]=level (0..=100), [5]=next_level, [6]=status
        // status: 0=discharging, 1=recharging, 2=almost_full, 3=charged, 4=slow_recharge
        let level = *reply.get(4)?;
        let status = *reply.get(6)?;
        if level > 100 {
            return None;
        }
        let charge = match status {
            0 => ChargeState::Discharging,
            1 | 2 | 4 => ChargeState::Charging,
            3 => ChargeState::Full,
            _ => ChargeState::Unknown,
        };
        let mut reading = BatteryReading::online(level, charge);
        reading.detail = Some(format!("hid++ 0x1000 status={status}"));
        Some(reading)
    }

    fn parse_battery_voltage(reply: &[u8], chemistry: Chemistry) -> Option<BatteryReading> {
        // 0x1001 func 0 (get_battery_voltage):
        // [4..6]=big-endian mV, [6]=flags (bit7=charging, bit6=fast_charge, bit5=full)
        let mv_hi = *reply.get(4)?;
        let mv_lo = *reply.get(5)?;
        let flags = *reply.get(6)?;
        let mv = u16::from_be_bytes([mv_hi, mv_lo]);
        if !(800..=5000).contains(&mv) {
            return None;
        }
        let percent = voltage_to_percent(mv, chemistry);
        let charge = if flags & 0x20 != 0 {
            ChargeState::Full
        } else if flags & 0x80 != 0 {
            ChargeState::Charging
        } else {
            ChargeState::Discharging
        };
        let mut reading = BatteryReading::online(percent, charge);
        reading.detail = Some(format!("hid++ 0x1001 {mv}mV"));
        Some(reading)
    }
}

fn voltage_to_percent(mv: u16, chemistry: Chemistry) -> u8 {
    let curve: &[(u16, u8)] = match chemistry {
        Chemistry::Alkaline => &[
            (1500, 100),
            (1420, 90),
            (1360, 75),
            (1300, 55),
            (1240, 35),
            (1180, 20),
            (1100, 10),
            (1000, 5),
            (900, 0),
        ],
        Chemistry::LiIon => &[
            (4186, 100),
            (4067, 90),
            (3989, 80),
            (3922, 70),
            (3859, 60),
            (3811, 50),
            (3778, 40),
            (3751, 30),
            (3717, 20),
            (3671, 10),
            (3500, 0),
        ],
    };

    if mv >= curve[0].0 {
        return curve[0].1;
    }
    for window in curve.windows(2) {
        let (hi_v, hi_p) = window[0];
        let (lo_v, lo_p) = window[1];
        if mv >= lo_v {
            let span_v = (hi_v - lo_v) as u32;
            let span_p = (hi_p - lo_p) as u32;
            let delta = (mv - lo_v) as u32;
            return (lo_p as u32 + (delta * span_p + span_v / 2) / span_v).min(100) as u8;
        }
    }
    0
}

fn parse_chemistry(spec: &DeviceSpec) -> Result<Chemistry, String> {
    match spec.params.get("chemistry").and_then(|v| v.as_str()) {
        None | Some("liion") => Ok(Chemistry::LiIon),
        Some("alkaline") => Ok(Chemistry::Alkaline),
        Some(other) => Err(format!(
            "logitech_hidpp: unknown chemistry '{other}' (expected 'liion' or 'alkaline')"
        )),
    }
}

fn parse_device_index(spec: &DeviceSpec) -> Result<u8, String> {
    match spec.params.get("device_index") {
        None => Ok(0x01),
        Some(val) => {
            let idx = val
                .as_integer()
                .ok_or_else(|| "logitech_hidpp: device_index must be an integer".to_string())?;
            if !(0..=255).contains(&idx) {
                return Err("logitech_hidpp: device_index must be in 0..=255".to_string());
            }
            Ok(idx as u8)
        }
    }
}

impl ProtocolDriver for LogitechHidppDriver {
    fn name(&self) -> &'static str {
        "logitech_hidpp"
    }

    fn access_mode(&self, _spec: &DeviceSpec) -> AccessMode {
        AccessMode::ReadWrite
    }

    fn validate_spec(&self, spec: &DeviceSpec) -> Result<(), String> {
        let _ = parse_device_index(spec)?;
        let _ = parse_chemistry(spec)?;
        Ok(())
    }

    fn read_battery(
        &self,
        transport: &mut dyn HidTransport,
        spec: &DeviceSpec,
        debug: bool,
    ) -> BatteryReading {
        let dev_idx = match parse_device_index(spec) {
            Ok(v) => v,
            Err(err) => return BatteryReading::error(err),
        };
        let chemistry = match parse_chemistry(spec) {
            Ok(v) => v,
            Err(err) => return BatteryReading::error(err),
        };

        transport.drain_input(REPORT_LEN_LONG);

        if let Ok(Some(feat_idx)) =
            Self::discover_feature(transport, dev_idx, FEATURE_UNIFIED_BATTERY, debug)
        {
            if let Ok(Some(reply)) = Self::exchange(transport, dev_idx, feat_idx, 0x01, &[], debug)
            {
                if let Some(reading) = Self::parse_unified_battery(&reply) {
                    return reading;
                }
            }
        }

        if let Ok(Some(feat_idx)) =
            Self::discover_feature(transport, dev_idx, FEATURE_BATTERY_STATUS, debug)
        {
            if let Ok(Some(reply)) = Self::exchange(transport, dev_idx, feat_idx, 0x00, &[], debug)
            {
                if let Some(reading) = Self::parse_battery_status(&reply) {
                    return reading;
                }
            }
        }

        if let Ok(Some(feat_idx)) =
            Self::discover_feature(transport, dev_idx, FEATURE_BATTERY_VOLTAGE, debug)
        {
            if let Ok(Some(reply)) = Self::exchange(transport, dev_idx, feat_idx, 0x00, &[], debug)
            {
                if let Some(reading) = Self::parse_battery_voltage(&reply, chemistry) {
                    return reading;
                }
            }
        }

        BatteryReading::sleeping("设备休眠或未唤醒")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::mock::MockTransport;
    use crate::model::{DeviceKind, ReadStatus};

    fn test_spec(chemistry: &str) -> DeviceSpec {
        let mut params = toml::Table::new();
        params.insert("device_index".into(), toml::Value::Integer(1));
        params.insert("chemistry".into(), toml::Value::String(chemistry.into()));
        DeviceSpec {
            id: "logi-test".into(),
            group: None,
            name: "Logitech Test".into(),
            kind: DeviceKind::Mouse,
            vendor_id: 0x046D,
            product_id: 0xC547,
            product_contains: None,
            usage_page: Some(0xFF00),
            usage: Some(0x0002),
            input_len: Some(20),
            output_len: Some(20),
            feature_len: None,
            protocol: "logitech_hidpp".into(),
            params,
        }
    }

    fn long_reply(dev_idx: u8, feat_idx: u8, func: u8, payload: &[u8]) -> Vec<u8> {
        let mut pkt = vec![0u8; REPORT_LEN_LONG];
        pkt[0] = REPORT_ID_LONG;
        pkt[1] = dev_idx;
        pkt[2] = feat_idx;
        pkt[3] = ((func & 0x0F) << 4) | SW_ID;
        pkt[4..4 + payload.len()].copy_from_slice(payload);
        pkt
    }

    #[test]
    fn reads_unified_battery_0x1004() {
        let mut transport = MockTransport::default();
        transport
            .input_replies
            .push_back(Ok(Some(long_reply(1, 0x00, 0x00, &[0x07]))));
        transport
            .input_replies
            .push_back(Ok(Some(long_reply(1, 0x07, 0x01, &[27, 0x04, 0x00]))));

        let reading = LogitechHidppDriver.read_battery(&mut transport, &test_spec("liion"), false);
        assert_eq!(reading.status, ReadStatus::Online);
        assert_eq!(reading.percent, Some(27));
        assert_eq!(reading.charge, ChargeState::Discharging);
    }

    #[test]
    fn falls_back_to_voltage_0x1001_for_alkaline_g304() {
        let mut transport = MockTransport::default();
        // 0x1004 not supported -> idx 0
        transport
            .input_replies
            .push_back(Ok(Some(long_reply(1, 0x00, 0x00, &[0x00]))));
        // 0x1000 not supported -> idx 0
        transport
            .input_replies
            .push_back(Ok(Some(long_reply(1, 0x00, 0x00, &[0x00]))));
        // 0x1001 found at idx 0x06
        transport
            .input_replies
            .push_back(Ok(Some(long_reply(1, 0x00, 0x00, &[0x06]))));
        // 1360 mV big-endian = 0x0550 -> 75% alkaline, discharging
        transport
            .input_replies
            .push_back(Ok(Some(long_reply(1, 0x06, 0x00, &[0x05, 0x50, 0x00]))));

        let reading =
            LogitechHidppDriver.read_battery(&mut transport, &test_spec("alkaline"), false);
        assert_eq!(reading.status, ReadStatus::Online);
        assert_eq!(reading.percent, Some(75));
        assert_eq!(reading.charge, ChargeState::Discharging);
    }

    #[test]
    fn resource_error_reports_sleeping() {
        let mut transport = MockTransport::default();
        for _ in 0..3 {
            let mut err = vec![0u8; REPORT_LEN_LONG];
            err[0] = REPORT_ID_LONG;
            err[1] = 1;
            err[2] = HIDPP_ERROR_MARKER;
            err[5] = 0x08;
            transport.input_replies.push_back(Ok(Some(err)));
        }
        let reading = LogitechHidppDriver.read_battery(&mut transport, &test_spec("liion"), false);
        assert_eq!(reading.status, ReadStatus::Sleeping);
        assert_eq!(reading.percent, None);
    }
}

use super::{format_hex, PolledDevice, ProtocolDriver};
use crate::hid::{AccessMode, HidTransport};
use crate::model::{BatteryReading, ChargeState, DeviceKind};
use crate::registry::DeviceSpec;
use std::time::Duration;

const REPORT_ID_SHORT: u8 = 0x10;
const REPORT_LEN_SHORT: usize = 7;
const REPORT_ID_LONG: u8 = 0x11;
const REPORT_LEN_LONG: usize = 20;
const SW_ID: u8 = 0x0A;

const FEATURE_DEVICE_INFO: u16 = 0x0003;
const FEATURE_DEVICE_NAME: u16 = 0x0005;
const FEATURE_UNIFIED_BATTERY: u16 = 0x1004;
const FEATURE_BATTERY_STATUS: u16 = 0x1000;
const FEATURE_BATTERY_VOLTAGE: u16 = 0x1001;

const HIDPP10_GET_REGISTER: u8 = 0x81;
const HIDPP10_REG_BATTERY_STATUS: u8 = 0x07;
const HIDPP10_REG_BATTERY_MILEAGE: u8 = 0x0D;
const HIDPP10_ERR_INVALID_SUBID: u8 = 0x01;

const HIDPP_ERROR_MARKER: u8 = 0x8F;
const HIDPP_20_ERROR_MARKER: u8 = 0xFF;

pub struct LogitechHidppDriver;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Chemistry {
    LiIon,
    Alkaline,
}

enum ExchangeOutcome {
    Reply(Vec<u8>),
    Error(u8),
    NoReply,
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

    fn build_short_request(
        dev_idx: u8,
        sub_id: u8,
        address: u8,
        params: &[u8],
    ) -> [u8; REPORT_LEN_SHORT] {
        let mut pkt = [0u8; REPORT_LEN_SHORT];
        pkt[0] = REPORT_ID_SHORT;
        pkt[1] = dev_idx;
        pkt[2] = sub_id;
        pkt[3] = address;
        let copy_len = params.len().min(REPORT_LEN_SHORT - 4);
        pkt[4..4 + copy_len].copy_from_slice(&params[..copy_len]);
        pkt
    }

    fn classify_reply(
        reply: Vec<u8>,
        dev_idx: u8,
        feature_idx: u8,
        expected_func_sw: u8,
        debug: bool,
    ) -> Option<ExchangeOutcome> {
        if reply.len() < REPORT_LEN_SHORT {
            return None;
        }
        if debug {
            eprintln!(
                "[logitech_hidpp] RX: {}",
                format_hex(&reply[..reply.len().min(12)])
            );
        }
        if (reply[0] != REPORT_ID_SHORT && reply[0] != REPORT_ID_LONG) || reply[1] != dev_idx {
            return None;
        }
        if reply[2] == HIDPP_ERROR_MARKER || reply[2] == HIDPP_20_ERROR_MARKER {
            let matches_req = (reply[3] == feature_idx && reply[4] == expected_func_sw)
                || (reply[3] == 0 && reply[4] == 0);
            if matches_req {
                let err_code = reply.get(5).copied().unwrap_or(0);
                return Some(ExchangeOutcome::Error(err_code));
            }
            return None;
        }
        if reply[2] == feature_idx && reply[3] == expected_func_sw {
            return Some(ExchangeOutcome::Reply(reply));
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn exchange_with_aux(
        transport: &mut dyn HidTransport,
        aux_transport: &mut Option<&mut dyn HidTransport>,
        dev_idx: u8,
        feature_idx: u8,
        func: u8,
        params: &[u8],
        attempts: usize,
        debug: bool,
    ) -> Result<ExchangeOutcome, String> {
        let req = Self::build_long_request(dev_idx, feature_idx, func, params);
        let expected_func_sw = req[3];
        let has_aux = aux_transport.is_some();
        let rounds = if has_aux { 12 } else { 6 };
        let primary_timeout = if has_aux {
            Duration::from_millis(18)
        } else if attempts == 1 {
            Duration::from_millis(45)
        } else {
            Duration::from_millis(120)
        };

        for attempt in 0..attempts {
            if debug {
                eprintln!(
                    "[logitech_hidpp] TX slot={dev_idx} attempt={attempt}: {}",
                    format_hex(&req[..10])
                );
            }
            transport.write_output(&req)?;
            for _ in 0..rounds {
                if let Some(reply) = transport.read_input(REPORT_LEN_LONG, primary_timeout)? {
                    if let Some(outcome) =
                        Self::classify_reply(reply, dev_idx, feature_idx, expected_func_sw, debug)
                    {
                        return Ok(outcome);
                    }
                }
                if let Some(short_bus) = aux_transport.as_deref_mut() {
                    if let Some(reply) =
                        short_bus.read_input(REPORT_LEN_SHORT, Duration::from_millis(12))?
                    {
                        if let Some(outcome) = Self::classify_reply(
                            reply,
                            dev_idx,
                            feature_idx,
                            expected_func_sw,
                            debug,
                        ) {
                            return Ok(outcome);
                        }
                    }
                }
            }
        }
        Ok(ExchangeOutcome::NoReply)
    }

    fn exchange_short_register(
        short_bus: &mut dyn HidTransport,
        dev_idx: u8,
        register: u8,
        debug: bool,
    ) -> Result<Option<Vec<u8>>, String> {
        let req = Self::build_short_request(dev_idx, HIDPP10_GET_REGISTER, register, &[]);
        if debug {
            eprintln!(
                "[logitech_hidpp] TX hid++1.0 slot={dev_idx} reg=0x{register:02X}: {}",
                format_hex(&req)
            );
        }
        short_bus.write_output(&req)?;
        for _ in 0..6 {
            let Some(reply) = short_bus.read_input(REPORT_LEN_SHORT, Duration::from_millis(35))?
            else {
                continue;
            };
            if reply.len() < REPORT_LEN_SHORT || reply[0] != REPORT_ID_SHORT || reply[1] != dev_idx
            {
                continue;
            }
            if reply[2] == HIDPP_ERROR_MARKER {
                if reply[3] == HIDPP10_GET_REGISTER && reply[4] == register {
                    return Ok(None);
                }
                continue;
            }
            if reply[2] == HIDPP10_GET_REGISTER && reply[3] == register {
                return Ok(Some(reply));
            }
        }
        Ok(None)
    }

    fn discover_feature(
        transport: &mut dyn HidTransport,
        aux_transport: &mut Option<&mut dyn HidTransport>,
        dev_idx: u8,
        feature_id: u16,
        debug: bool,
    ) -> Result<Option<u8>, String> {
        let [hi, lo] = feature_id.to_be_bytes();
        let reply = match Self::exchange_with_aux(
            transport,
            aux_transport,
            dev_idx,
            0x00,
            0x00,
            &[hi, lo],
            2,
            debug,
        )? {
            ExchangeOutcome::Reply(data) => data,
            ExchangeOutcome::Error(_) | ExchangeOutcome::NoReply => return Ok(None),
        };
        let idx = reply.get(4).copied().unwrap_or(0);
        if idx == 0 {
            Ok(None)
        } else {
            Ok(Some(idx))
        }
    }

    fn call_feature(
        transport: &mut dyn HidTransport,
        aux_transport: &mut Option<&mut dyn HidTransport>,
        dev_idx: u8,
        feature_idx: u8,
        func: u8,
        params: &[u8],
        debug: bool,
    ) -> Result<Option<Vec<u8>>, String> {
        match Self::exchange_with_aux(
            transport,
            aux_transport,
            dev_idx,
            feature_idx,
            func,
            params,
            2,
            debug,
        )? {
            ExchangeOutcome::Reply(data) => Ok(Some(data)),
            ExchangeOutcome::Error(_) | ExchangeOutcome::NoReply => Ok(None),
        }
    }

    fn parse_unified_battery(reply: &[u8]) -> Option<BatteryReading> {
        let soc = *reply.get(4)?;
        let level_flags = *reply.get(5)?;
        let status = *reply.get(6)?;
        let percent = if (1..=100).contains(&soc) {
            soc
        } else if soc == 0 && level_flags != 0 {
            if level_flags & 0x08 != 0 {
                100
            } else if level_flags & 0x04 != 0 {
                60
            } else if level_flags & 0x02 != 0 {
                20
            } else {
                5
            }
        } else if soc == 0 && status == 3 {
            100
        } else {
            return None;
        };
        let charge = match status {
            0 => ChargeState::Discharging,
            1 | 2 => ChargeState::Charging,
            3 => ChargeState::Full,
            _ => ChargeState::Unknown,
        };
        let mut reading = BatteryReading::online(percent, charge);
        reading.detail = Some(format!("hid++ 0x1004 status={status}"));
        Some(reading)
    }

    fn parse_battery_status(reply: &[u8]) -> Option<BatteryReading> {
        let raw_level = *reply.get(4)?;
        let status = *reply.get(6)?;
        if raw_level > 100 {
            return None;
        }
        let level = if raw_level == 0 && status == 3 {
            100
        } else {
            raw_level
        };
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

    fn read_hidpp20_battery(
        transport: &mut dyn HidTransport,
        aux_transport: &mut Option<&mut dyn HidTransport>,
        dev_idx: u8,
        chemistry: Chemistry,
        debug: bool,
    ) -> Option<BatteryReading> {
        if let Ok(Some(feat_idx)) = Self::discover_feature(
            transport,
            aux_transport,
            dev_idx,
            FEATURE_UNIFIED_BATTERY,
            debug,
        ) {
            if let Ok(Some(reply)) = Self::call_feature(
                transport,
                aux_transport,
                dev_idx,
                feat_idx,
                0x01,
                &[],
                debug,
            ) {
                if let Some(reading) = Self::parse_unified_battery(&reply) {
                    return Some(reading);
                }
            }
        }

        if let Ok(Some(feat_idx)) = Self::discover_feature(
            transport,
            aux_transport,
            dev_idx,
            FEATURE_BATTERY_STATUS,
            debug,
        ) {
            if let Ok(Some(reply)) = Self::call_feature(
                transport,
                aux_transport,
                dev_idx,
                feat_idx,
                0x00,
                &[],
                debug,
            ) {
                if let Some(reading) = Self::parse_battery_status(&reply) {
                    return Some(reading);
                }
            }
        }

        if let Ok(Some(feat_idx)) = Self::discover_feature(
            transport,
            aux_transport,
            dev_idx,
            FEATURE_BATTERY_VOLTAGE,
            debug,
        ) {
            if let Ok(Some(reply)) = Self::call_feature(
                transport,
                aux_transport,
                dev_idx,
                feat_idx,
                0x00,
                &[],
                debug,
            ) {
                if let Some(reading) = Self::parse_battery_voltage(&reply, chemistry) {
                    return Some(reading);
                }
            }
        }

        None
    }

    fn read_hidpp10_battery(
        short_bus: &mut dyn HidTransport,
        dev_idx: u8,
        debug: bool,
    ) -> Option<BatteryReading> {
        if let Ok(Some(reply)) =
            Self::exchange_short_register(short_bus, dev_idx, HIDPP10_REG_BATTERY_MILEAGE, debug)
        {
            let pct = reply[4];
            if (1..=100).contains(&pct) {
                let charge_byte = reply[6];
                let charge = if (0x21..=0x26).contains(&charge_byte) {
                    ChargeState::Charging
                } else {
                    ChargeState::Discharging
                };
                let mut reading = BatteryReading::online(pct, charge);
                reading.detail = Some("hid++ 1.0 reg 0x0D".to_string());
                return Some(reading);
            }
        }
        if let Ok(Some(reply)) =
            Self::exchange_short_register(short_bus, dev_idx, HIDPP10_REG_BATTERY_STATUS, debug)
        {
            let level = reply[4];
            if level > 0 {
                let table = [0u8, 5, 10, 20, 35, 50, 75, 100];
                let pct = table[(level as usize).min(7)];
                let charge_byte = reply[5];
                let charge = if (0x21..=0x26).contains(&charge_byte) {
                    ChargeState::Charging
                } else {
                    ChargeState::Discharging
                };
                let mut reading = BatteryReading::online(pct, charge);
                reading.detail = Some(format!("hid++ 1.0 reg 0x07 lvl={level}"));
                return Some(reading);
            }
        }
        None
    }

    fn read_name_and_kind(
        transport: &mut dyn HidTransport,
        aux_transport: &mut Option<&mut dyn HidTransport>,
        dev_idx: u8,
        default_kind: DeviceKind,
        debug: bool,
    ) -> (Option<String>, DeviceKind) {
        let Ok(Some(feat_idx)) = Self::discover_feature(
            transport,
            aux_transport,
            dev_idx,
            FEATURE_DEVICE_NAME,
            debug,
        ) else {
            return (None, default_kind);
        };

        let mut resolved_name = None;
        if let Ok(Some(count_reply)) = Self::call_feature(
            transport,
            aux_transport,
            dev_idx,
            feat_idx,
            0x00,
            &[],
            debug,
        ) {
            let target_len = (count_reply.get(4).copied().unwrap_or(0) as usize).min(64);
            let mut raw = Vec::with_capacity(target_len);
            while raw.len() < target_len {
                let offset = raw.len() as u8;
                let Ok(Some(chunk)) = Self::call_feature(
                    transport,
                    aux_transport,
                    dev_idx,
                    feat_idx,
                    0x01,
                    &[offset],
                    debug,
                ) else {
                    break;
                };
                let before = raw.len();
                for &byte in chunk.get(4..).unwrap_or(&[]) {
                    if raw.len() >= target_len || byte == 0 {
                        break;
                    }
                    raw.push(byte);
                }
                if raw.len() == before {
                    break;
                }
            }
            let text = String::from_utf8_lossy(&raw).trim().to_string();
            if !text.is_empty() {
                resolved_name = Some(format_logitech_name(&text));
            }
        }

        let resolved_kind = if let Ok(Some(type_reply)) = Self::call_feature(
            transport,
            aux_transport,
            dev_idx,
            feat_idx,
            0x02,
            &[],
            debug,
        ) {
            match type_reply.get(4).copied().unwrap_or(0xFF) {
                0x00 | 0x02 => DeviceKind::Keyboard,
                0x03..=0x05 => DeviceKind::Mouse,
                0x08 => DeviceKind::Headset,
                0x0B | 0x0C => DeviceKind::Gamepad,
                _ => default_kind,
            }
        } else {
            default_kind
        };

        (resolved_name, resolved_kind)
    }

    fn read_unit_id(
        transport: &mut dyn HidTransport,
        aux_transport: &mut Option<&mut dyn HidTransport>,
        dev_idx: u8,
        debug: bool,
    ) -> Option<String> {
        let feat_idx = Self::discover_feature(
            transport,
            aux_transport,
            dev_idx,
            FEATURE_DEVICE_INFO,
            debug,
        )
        .ok()??;
        let reply = Self::call_feature(
            transport,
            aux_transport,
            dev_idx,
            feat_idx,
            0x00,
            &[],
            debug,
        )
        .ok()??;
        let bytes = reply.get(5..9)?;
        if bytes.iter().all(|&byte| byte == 0) {
            return None;
        }
        Some(format!(
            "logi-unit-{:02x}{:02x}{:02x}{:02x}",
            bytes[0], bytes[1], bytes[2], bytes[3]
        ))
    }
}

fn format_logitech_name(raw: &str) -> String {
    let prefixes = [
        "Logitech",
        "Logi ",
        "MX",
        "G ",
        "PRO ",
        "ERGO",
        "LIFT",
        "Signature",
        "Pebble",
    ];
    if prefixes.iter().any(|prefix| raw.starts_with(prefix)) {
        raw.to_string()
    } else {
        format!("Logitech {raw}")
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

fn parse_max_slots(spec: &DeviceSpec) -> Result<Option<u8>, String> {
    match spec.params.get("max_slots") {
        None => Ok(None),
        Some(val) => {
            let slots = val
                .as_integer()
                .ok_or_else(|| "logitech_hidpp: max_slots must be an integer".to_string())?;
            if !(1..=6).contains(&slots) {
                return Err("logitech_hidpp: max_slots must be in 1..=6".to_string());
            }
            Ok(Some(slots as u8))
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
        let _ = parse_max_slots(spec)?;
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
        let mut no_aux: Option<&mut dyn HidTransport> = None;
        Self::read_hidpp20_battery(transport, &mut no_aux, dev_idx, chemistry, debug)
            .unwrap_or_else(|| BatteryReading::sleeping("设备休眠或未唤醒"))
    }

    fn read_devices(
        &self,
        transport: &mut dyn HidTransport,
        mut aux_transport: Option<&mut dyn HidTransport>,
        spec: &DeviceSpec,
        debug: bool,
    ) -> Vec<PolledDevice> {
        let chemistry = match parse_chemistry(spec) {
            Ok(val) => val,
            Err(err) => {
                return vec![PolledDevice {
                    spec: spec.clone(),
                    reading: BatteryReading::error(err),
                }]
            }
        };
        let max_slots = match parse_max_slots(spec) {
            Ok(val) => val,
            Err(err) => {
                return vec![PolledDevice {
                    spec: spec.clone(),
                    reading: BatteryReading::error(err),
                }]
            }
        };

        transport.drain_input(REPORT_LEN_LONG);
        if let Some(short_bus) = aux_transport.as_deref_mut() {
            short_bus.drain_input(REPORT_LEN_SHORT);
        }

        let Some(slot_count) = max_slots else {
            let dev_idx = match parse_device_index(spec) {
                Ok(val) => val,
                Err(err) => {
                    return vec![PolledDevice {
                        spec: spec.clone(),
                        reading: BatteryReading::error(err),
                    }]
                }
            };
            let reading = Self::read_hidpp20_battery(
                transport,
                &mut aux_transport,
                dev_idx,
                chemistry,
                debug,
            )
            .unwrap_or_else(|| BatteryReading::sleeping("设备休眠或未唤醒"));
            return vec![PolledDevice {
                spec: spec.clone(),
                reading,
            }];
        };

        let mut devices = Vec::new();
        for slot in 1..=slot_count {
            let ping = match Self::exchange_with_aux(
                transport,
                &mut aux_transport,
                slot,
                0x00,
                0x01,
                &[0x00, 0x00, 0x5A],
                1,
                debug,
            ) {
                Ok(outcome) => outcome,
                Err(_) => break,
            };

            match ping {
                ExchangeOutcome::Reply(reply) if reply.get(4).copied().unwrap_or(0) >= 2 => {
                    let (name_opt, kind) = Self::read_name_and_kind(
                        transport,
                        &mut aux_transport,
                        slot,
                        spec.kind,
                        debug,
                    );
                    let Some(reading) = Self::read_hidpp20_battery(
                        transport,
                        &mut aux_transport,
                        slot,
                        chemistry,
                        debug,
                    ) else {
                        continue;
                    };
                    let unit_id = Self::read_unit_id(transport, &mut aux_transport, slot, debug);
                    let mut slot_spec = spec.clone();
                    slot_spec.id = format!("{}:slot{slot}", spec.id);
                    slot_spec.group = unit_id;
                    slot_spec.kind = kind;
                    slot_spec.name = name_opt.unwrap_or_else(|| format!("{} #{slot}", spec.name));
                    devices.push(PolledDevice {
                        spec: slot_spec,
                        reading,
                    });
                }
                ExchangeOutcome::Error(HIDPP10_ERR_INVALID_SUBID) => {
                    if let Some(short_bus) = aux_transport.as_deref_mut() {
                        if let Some(reading) = Self::read_hidpp10_battery(short_bus, slot, debug) {
                            let mut slot_spec = spec.clone();
                            slot_spec.id = format!("{}:slot{slot}", spec.id);
                            slot_spec.name = format!("{} #{slot}", spec.name);
                            devices.push(PolledDevice {
                                spec: slot_spec,
                                reading,
                            });
                        }
                    }
                }
                _ => {}
            }
        }
        devices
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
            bluetooth_vendor_id: None,
            bluetooth_pids: Vec::new(),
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

    fn short_reply(dev_idx: u8, b2: u8, b3: u8, payload: &[u8]) -> Vec<u8> {
        let mut pkt = vec![0u8; REPORT_LEN_SHORT];
        pkt[0] = REPORT_ID_SHORT;
        pkt[1] = dev_idx;
        pkt[2] = b2;
        pkt[3] = b3;
        let copy_len = payload.len().min(REPORT_LEN_SHORT - 4);
        pkt[4..4 + copy_len].copy_from_slice(&payload[..copy_len]);
        pkt
    }

    #[test]
    fn unifying_multi_slot_discovers_m590_name_type_and_battery() {
        let mut params = toml::Table::new();
        params.insert("max_slots".into(), toml::Value::Integer(3));
        params.insert("chemistry".into(), toml::Value::String("alkaline".into()));
        let spec = DeviceSpec {
            id: "logitech-unifying-c52b".into(),
            group: None,
            name: "Logitech Unifying".into(),
            kind: DeviceKind::Other,
            vendor_id: 0x046D,
            product_id: 0xC52B,
            bluetooth_vendor_id: None,
            bluetooth_pids: Vec::new(),
            product_contains: None,
            usage_page: Some(0xFF00),
            usage: Some(0x0002),
            input_len: Some(20),
            output_len: Some(20),
            feature_len: None,
            protocol: "logitech_hidpp".into(),
            params,
        };

        let mut long_bus = MockTransport::default();
        let mut short_bus = MockTransport::default();

        long_bus.input_replies.push_back(Ok(None));
        short_bus.input_replies.push_back(Ok(Some(short_reply(
            1,
            HIDPP_ERROR_MARKER,
            0x00,
            &[0x10 | SW_ID, 0x08, 0x00],
        ))));

        long_bus
            .input_replies
            .push_back(Ok(Some(long_reply(2, 0x00, 0x01, &[0x04, 0x05, 0x5A]))));
        long_bus
            .input_replies
            .push_back(Ok(Some(long_reply(2, 0x00, 0x00, &[0x05]))));
        long_bus
            .input_replies
            .push_back(Ok(Some(long_reply(2, 0x05, 0x00, &[9]))));
        long_bus
            .input_replies
            .push_back(Ok(Some(long_reply(2, 0x05, 0x01, b"M585/M590"))));
        long_bus
            .input_replies
            .push_back(Ok(Some(long_reply(2, 0x05, 0x02, &[0x03]))));
        long_bus
            .input_replies
            .push_back(Ok(Some(long_reply(2, 0x00, 0x00, &[0x00]))));
        long_bus
            .input_replies
            .push_back(Ok(Some(long_reply(2, 0x00, 0x00, &[0x08]))));
        long_bus
            .input_replies
            .push_back(Ok(Some(long_reply(2, 0x08, 0x00, &[80, 50, 0x00]))));
        long_bus
            .input_replies
            .push_back(Ok(Some(long_reply(2, 0x00, 0x00, &[0x03]))));
        long_bus.input_replies.push_back(Ok(Some(long_reply(
            2,
            0x03,
            0x00,
            &[0x01, 0xAA, 0xBB, 0xCC, 0xDD],
        ))));

        long_bus.input_replies.push_back(Ok(None));
        short_bus.input_replies.push_back(Ok(Some(short_reply(
            3,
            HIDPP_ERROR_MARKER,
            0x00,
            &[0x10 | SW_ID, HIDPP10_ERR_INVALID_SUBID, 0x00],
        ))));
        short_bus.input_replies.push_back(Ok(Some(short_reply(
            3,
            HIDPP10_GET_REGISTER,
            HIDPP10_REG_BATTERY_MILEAGE,
            &[75, 0x00, 0x00],
        ))));

        let found =
            LogitechHidppDriver.read_devices(&mut long_bus, Some(&mut short_bus), &spec, false);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].spec.name, "Logitech M585/M590");
        assert_eq!(found[0].spec.kind, DeviceKind::Mouse);
        assert_eq!(found[0].spec.group.as_deref(), Some("logi-unit-aabbccdd"));
        assert_eq!(found[0].reading.percent, Some(80));

        assert_eq!(found[1].spec.id, "logitech-unifying-c52b:slot3");
        assert_eq!(found[1].reading.percent, Some(75));
    }
}

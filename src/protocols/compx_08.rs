use super::{format_hex, PolledDevice, ProtocolDriver};
use crate::hid::{AccessMode, HidTransport};
use crate::model::{BatteryReading, ChargeState};
use crate::registry::DeviceSpec;
use std::thread;
use std::time::Duration;

const REPORT_ID_CMD: u8 = 0x08;
const REPORT_ID_REPLY_ALT: u8 = 0x09;
const CMD_ONLINE_STATUS: u8 = 0x03;
const CMD_GET_BATTERY: u8 = 0x04;
const PACKET_LEN: usize = 17;
const CHECKSUM_TARGET: u8 = 0x55;

pub struct Compx08Driver;

#[derive(Clone, Copy, PartialEq, Eq)]
enum TransportMode {
    FeatureInput,
    OutputInput,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LevelScale {
    Percent,
    Tens,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OnlineStatus {
    Online,
    Offline,
    Unsupported,
}

impl Compx08Driver {
    fn build_request(cmd: u8) -> [u8; PACKET_LEN] {
        let mut pkt = [0u8; PACKET_LEN];
        pkt[0] = REPORT_ID_CMD;
        pkt[1] = cmd;
        let sum = pkt[..PACKET_LEN - 1]
            .iter()
            .fold(0u8, |acc, &byte| acc.wrapping_add(byte));
        pkt[PACKET_LEN - 1] = CHECKSUM_TARGET.wrapping_sub(sum);
        pkt
    }

    fn checksum_valid(pkt: &[u8]) -> bool {
        if pkt.len() < PACKET_LEN {
            return false;
        }
        let total = pkt[..PACKET_LEN]
            .iter()
            .fold(0u8, |acc, &byte| acc.wrapping_add(byte));
        total == CHECKSUM_TARGET
    }

    fn parse_battery_reply(reply: &[u8], scale: LevelScale) -> Option<BatteryReading> {
        if !Self::checksum_valid(reply) {
            return None;
        }
        if (reply[0] != REPORT_ID_CMD && reply[0] != REPORT_ID_REPLY_ALT)
            || reply[1] != CMD_GET_BATTERY
        {
            return None;
        }
        let raw_level = reply[6];
        let raw_charge = reply[7];
        if raw_charge > 1 {
            return None;
        }
        let percent = match scale {
            LevelScale::Percent => {
                if raw_level == 0 || raw_level > 100 {
                    return None;
                }
                raw_level
            }
            LevelScale::Tens => {
                if raw_level > 10 {
                    return None;
                }
                if raw_level == 0 && raw_charge == 0 {
                    return None;
                }
                (raw_level * 10).min(100)
            }
        };
        let charge = if raw_charge != 0 {
            if percent == 100 {
                ChargeState::Full
            } else {
                ChargeState::Charging
            }
        } else {
            ChargeState::Discharging
        };
        let mut reading = BatteryReading::online(percent, charge);
        reading.detail = Some(format!("compx08 raw={raw_level} chg={raw_charge}"));
        Some(reading)
    }

    fn parse_online_reply(reply: &[u8]) -> Option<bool> {
        if !Self::checksum_valid(reply) {
            return None;
        }
        if (reply[0] != REPORT_ID_CMD && reply[0] != REPORT_ID_REPLY_ALT)
            || reply[1] != CMD_ONLINE_STATUS
        {
            return None;
        }
        Some(reply[6] != 0)
    }

    fn query_online_status(
        transport: &mut dyn HidTransport,
        aux_transport: &mut Option<&mut dyn HidTransport>,
        mode: TransportMode,
        debug: bool,
    ) -> Result<OnlineStatus, String> {
        if let Some(reply_bus) = aux_transport.as_deref_mut() {
            reply_bus.drain_input(PACKET_LEN);
        } else if mode == TransportMode::OutputInput {
            transport.drain_input(PACKET_LEN);
        }

        let req = Self::build_request(CMD_ONLINE_STATUS);
        if debug {
            eprintln!("[compx_08] TX online: {}", format_hex(&req));
        }
        match mode {
            TransportMode::FeatureInput => transport.set_feature(&req)?,
            TransportMode::OutputInput => transport.write_output(&req)?,
        }

        for _ in 0..4 {
            let read_res = match aux_transport.as_deref_mut() {
                Some(reply_bus) => reply_bus.read_input(PACKET_LEN, Duration::from_millis(60)),
                None if mode == TransportMode::OutputInput => {
                    transport.read_input(PACKET_LEN, Duration::from_millis(60))
                }
                None => Ok(None),
            };
            match read_res {
                Ok(Some(reply)) => {
                    if debug {
                        eprintln!(
                            "[compx_08] RX online: {}",
                            format_hex(&reply[..reply.len().min(PACKET_LEN)])
                        );
                    }
                    if let Some(is_online) = Self::parse_online_reply(&reply) {
                        return Ok(if is_online {
                            OnlineStatus::Online
                        } else {
                            OnlineStatus::Offline
                        });
                    }
                }
                Ok(None) => {
                    if aux_transport.is_none() && mode == TransportMode::FeatureInput {
                        break;
                    }
                }
                Err(err) => return Err(err),
            }
        }

        Ok(OnlineStatus::Unsupported)
    }

    fn poll_with_optional_aux(
        transport: &mut dyn HidTransport,
        mut aux_transport: Option<&mut dyn HidTransport>,
        mode: TransportMode,
        scale: LevelScale,
        check_online: bool,
        debug: bool,
    ) -> BatteryReading {
        if check_online {
            match Self::query_online_status(transport, &mut aux_transport, mode, debug) {
                Ok(OnlineStatus::Offline) => {
                    return BatteryReading::sleeping("鼠标休眠或未连接");
                }
                Ok(OnlineStatus::Online | OnlineStatus::Unsupported) => {}
                Err(err) => return BatteryReading::error(err),
            }
        }

        let req = Self::build_request(CMD_GET_BATTERY);

        for attempt in 0..2 {
            if attempt > 0 {
                thread::sleep(Duration::from_millis(120));
            }
            if let Some(reply_bus) = aux_transport.as_deref_mut() {
                reply_bus.drain_input(PACKET_LEN);
            } else if mode == TransportMode::OutputInput {
                transport.drain_input(PACKET_LEN);
            }

            if debug {
                eprintln!("[compx_08] TX attempt={attempt}: {}", format_hex(&req));
            }
            let send_res = match mode {
                TransportMode::FeatureInput => transport.set_feature(&req),
                TransportMode::OutputInput => transport.write_output(&req),
            };
            if let Err(err) = send_res {
                return BatteryReading::error(err);
            }

            for _ in 0..8 {
                let read_res = match aux_transport.as_deref_mut() {
                    Some(reply_bus) => reply_bus.read_input(PACKET_LEN, Duration::from_millis(90)),
                    None if mode == TransportMode::OutputInput => {
                        transport.read_input(PACKET_LEN, Duration::from_millis(90))
                    }
                    None => Ok(None),
                };
                match read_res {
                    Ok(Some(reply)) => {
                        if debug {
                            eprintln!(
                                "[compx_08] RX input: {}",
                                format_hex(&reply[..reply.len().min(PACKET_LEN)])
                            );
                        }
                        if let Some(reading) = Self::parse_battery_reply(&reply, scale) {
                            return reading;
                        }
                    }
                    Ok(None) => {
                        if aux_transport.is_none() && mode == TransportMode::FeatureInput {
                            break;
                        }
                    }
                    Err(err) => return BatteryReading::error(err),
                }
            }

            if mode == TransportMode::FeatureInput {
                if let Ok(feat_reply) = transport.get_feature(REPORT_ID_CMD, PACKET_LEN) {
                    if debug {
                        eprintln!(
                            "[compx_08] RX feature: {}",
                            format_hex(&feat_reply[..feat_reply.len().min(PACKET_LEN)])
                        );
                    }
                    if let Some(reading) = Self::parse_battery_reply(&feat_reply, scale) {
                        return reading;
                    }
                }
            }
        }

        BatteryReading::sleeping("鼠标休眠或未唤醒")
    }
}

fn parse_mode(spec: &DeviceSpec) -> Result<TransportMode, String> {
    match spec.params.get("mode").and_then(|val| val.as_str()) {
        None => {
            if spec.feature_len.is_some() && spec.output_len.is_none() {
                Ok(TransportMode::FeatureInput)
            } else {
                Ok(TransportMode::OutputInput)
            }
        }
        Some("feature_input") => Ok(TransportMode::FeatureInput),
        Some("output_input") => Ok(TransportMode::OutputInput),
        Some(other) => Err(format!(
            "compx_08: invalid mode '{other}' (expected 'feature_input' or 'output_input')"
        )),
    }
}

fn parse_scale(spec: &DeviceSpec) -> Result<LevelScale, String> {
    match spec.params.get("scale").and_then(|val| val.as_str()) {
        None | Some("percent") => Ok(LevelScale::Percent),
        Some("tens") => Ok(LevelScale::Tens),
        Some(other) => Err(format!(
            "compx_08: invalid scale '{other}' (expected 'percent' or 'tens')"
        )),
    }
}

fn parse_check_online(spec: &DeviceSpec) -> Result<bool, String> {
    match spec.params.get("check_online") {
        None => Ok(true),
        Some(val) => val
            .as_bool()
            .ok_or_else(|| "compx_08: 'check_online' must be a boolean".to_string()),
    }
}

impl ProtocolDriver for Compx08Driver {
    fn name(&self) -> &'static str {
        "compx_08"
    }

    fn access_mode(&self, spec: &DeviceSpec) -> AccessMode {
        match parse_mode(spec) {
            Ok(TransportMode::FeatureInput) => AccessMode::FeatureOnly,
            _ => AccessMode::ReadWrite,
        }
    }

    fn aux_access_mode(&self, _spec: &DeviceSpec) -> AccessMode {
        AccessMode::ReadWrite
    }

    fn validate_spec(&self, spec: &DeviceSpec) -> Result<(), String> {
        let _ = parse_mode(spec)?;
        let _ = parse_scale(spec)?;
        let _ = parse_check_online(spec)?;
        Ok(())
    }

    fn read_battery(
        &self,
        transport: &mut dyn HidTransport,
        spec: &DeviceSpec,
        debug: bool,
    ) -> BatteryReading {
        let mode = match parse_mode(spec) {
            Ok(val) => val,
            Err(err) => return BatteryReading::error(err),
        };
        let scale = match parse_scale(spec) {
            Ok(val) => val,
            Err(err) => return BatteryReading::error(err),
        };
        let check_online = match parse_check_online(spec) {
            Ok(val) => val,
            Err(err) => return BatteryReading::error(err),
        };
        Self::poll_with_optional_aux(transport, None, mode, scale, check_online, debug)
    }

    fn read_devices(
        &self,
        transport: &mut dyn HidTransport,
        aux_transport: Option<&mut dyn HidTransport>,
        spec: &DeviceSpec,
        debug: bool,
    ) -> Vec<PolledDevice> {
        let mode = match parse_mode(spec) {
            Ok(val) => val,
            Err(err) => {
                return vec![PolledDevice {
                    spec: spec.clone(),
                    reading: BatteryReading::error(err),
                }]
            }
        };
        let scale = match parse_scale(spec) {
            Ok(val) => val,
            Err(err) => {
                return vec![PolledDevice {
                    spec: spec.clone(),
                    reading: BatteryReading::error(err),
                }]
            }
        };
        let check_online = match parse_check_online(spec) {
            Ok(val) => val,
            Err(err) => {
                return vec![PolledDevice {
                    spec: spec.clone(),
                    reading: BatteryReading::error(err),
                }]
            }
        };
        let reading = Self::poll_with_optional_aux(
            transport,
            aux_transport,
            mode,
            scale,
            check_online,
            debug,
        );
        vec![PolledDevice {
            spec: spec.clone(),
            reading,
        }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::mock::MockTransport;
    use crate::model::{DeviceKind, ReadStatus};

    fn make_spec(mode: &str, scale: &str) -> DeviceSpec {
        let mut params = toml::Table::new();
        params.insert("mode".into(), toml::Value::String(mode.into()));
        params.insert("scale".into(), toml::Value::String(scale.into()));
        DeviceSpec {
            id: "redragon-g62-24g".into(),
            group: None,
            name: "Redragon G62".into(),
            kind: DeviceKind::Mouse,
            vendor_id: 0x25A7,
            product_id: 0xFA7C,
            bluetooth_vendor_id: None,
            bluetooth_pids: Vec::new(),
            product_contains: None,
            usage_page: Some(0xFF02),
            usage: Some(0x0002),
            input_len: None,
            output_len: None,
            feature_len: Some(17),
            protocol: "compx_08".into(),
            params,
        }
    }

    fn make_reply(report_id: u8, level: u8, charging: u8) -> Vec<u8> {
        let mut pkt = vec![0u8; PACKET_LEN];
        pkt[0] = report_id;
        pkt[1] = CMD_GET_BATTERY;
        pkt[6] = level;
        pkt[7] = charging;
        let sum = pkt[..PACKET_LEN - 1]
            .iter()
            .fold(0u8, |acc, &byte| acc.wrapping_add(byte));
        pkt[PACKET_LEN - 1] = CHECKSUM_TARGET.wrapping_sub(sum);
        pkt
    }

    fn make_online_reply(report_id: u8, online: u8) -> Vec<u8> {
        let mut pkt = vec![0u8; PACKET_LEN];
        pkt[0] = report_id;
        pkt[1] = CMD_ONLINE_STATUS;
        pkt[5] = 0x01;
        pkt[6] = online;
        let sum = pkt[..PACKET_LEN - 1]
            .iter()
            .fold(0u8, |acc, &byte| acc.wrapping_add(byte));
        pkt[PACKET_LEN - 1] = CHECKSUM_TARGET.wrapping_sub(sum);
        pkt
    }

    #[test]
    fn parses_real_redragon_g62_capture() {
        let mut feat_bus = MockTransport::default();
        let mut input_bus = MockTransport::default();
        input_bus
            .input_replies
            .push_back(Ok(Some(make_online_reply(0x09, 1))));
        let capture = vec![
            0x09, 0x04, 0x00, 0x00, 0x00, 0x02, 0x4B, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0xFB,
        ];
        input_bus.input_replies.push_back(Ok(Some(capture)));

        let devices = Compx08Driver.read_devices(
            &mut feat_bus,
            Some(&mut input_bus),
            &make_spec("feature_input", "percent"),
            false,
        );
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].reading.status, ReadStatus::Online);
        assert_eq!(devices[0].reading.percent, Some(75));
        assert_eq!(devices[0].reading.charge, ChargeState::Discharging);
    }

    #[test]
    fn real_offline_0x03_reply_reports_sleeping_even_with_cached_battery() {
        let mut feat_bus = MockTransport::default();
        let mut input_bus = MockTransport::default();
        let offline_capture = vec![
            0x09, 0x03, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x48,
        ];
        input_bus.input_replies.push_back(Ok(Some(offline_capture)));
        input_bus
            .input_replies
            .push_back(Ok(Some(make_reply(0x09, 75, 0))));

        let devices = Compx08Driver.read_devices(
            &mut feat_bus,
            Some(&mut input_bus),
            &make_spec("feature_input", "percent"),
            false,
        );
        assert_eq!(devices[0].reading.status, ReadStatus::Sleeping);
        assert_eq!(devices[0].reading.percent, None);
        assert_eq!(feat_bus.sent_features.len(), 1);
        assert_eq!(feat_bus.sent_features[0][1], CMD_ONLINE_STATUS);
    }

    #[test]
    fn reads_feature_input_percent_and_charging_reply() {
        let mut feat_bus = MockTransport::default();
        let mut input_bus = MockTransport::default();
        input_bus
            .input_replies
            .push_back(Ok(Some(make_online_reply(0x08, 1))));
        input_bus
            .input_replies
            .push_back(Ok(Some(make_reply(0x08, 72, 1))));

        let devices = Compx08Driver.read_devices(
            &mut feat_bus,
            Some(&mut input_bus),
            &make_spec("feature_input", "percent"),
            false,
        );
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].reading.status, ReadStatus::Online);
        assert_eq!(devices[0].reading.percent, Some(72));
        assert_eq!(devices[0].reading.charge, ChargeState::Charging);
        assert_eq!(feat_bus.sent_features[1][0], 0x08);
        assert_eq!(feat_bus.sent_features[1][1], 0x04);
        assert_eq!(feat_bus.sent_features[1][16], 0x49);
    }

    #[test]
    fn rejects_bad_checksum_and_handles_tens_scale() {
        let mut feat_bus = MockTransport::default();
        let mut input_bus = MockTransport::default();
        for _ in 0..4 {
            input_bus.input_replies.push_back(Ok(None));
        }
        let mut bad = make_reply(0x09, 8, 0);
        bad[16] ^= 0x01;
        input_bus.input_replies.push_back(Ok(Some(bad)));
        input_bus
            .input_replies
            .push_back(Ok(Some(make_reply(0x09, 8, 0))));

        let devices = Compx08Driver.read_devices(
            &mut feat_bus,
            Some(&mut input_bus),
            &make_spec("feature_input", "tens"),
            false,
        );
        assert_eq!(devices[0].reading.status, ReadStatus::Online);
        assert_eq!(devices[0].reading.percent, Some(80));
        assert_eq!(devices[0].reading.charge, ChargeState::Discharging);
    }

    #[test]
    fn timeout_reports_sleeping() {
        let mut feat_bus = MockTransport::default();
        let mut input_bus = MockTransport::default();
        let devices = Compx08Driver.read_devices(
            &mut feat_bus,
            Some(&mut input_bus),
            &make_spec("feature_input", "percent"),
            false,
        );
        assert_eq!(devices[0].reading.status, ReadStatus::Sleeping);
        assert_eq!(devices[0].reading.percent, None);
    }
}

use super::{format_hex, ProtocolDriver};
use crate::hid::{AccessMode, HidTransport};
use crate::model::{BatteryReading, ChargeState};
use crate::registry::DeviceSpec;
use std::time::Duration;

const REPORT_ID: u8 = 0x4D;
const VERSION: u8 = 0x01;
const FLAGS: u8 = 0x03;
const CMD_GET_BATTERY: u16 = 0x0904;
const BIZ_CODE: u8 = 0x00;

pub struct MchoseQhwDriver;

impl MchoseQhwDriver {
    pub fn build_battery_request(report_len: usize, seq: u8) -> Vec<u8> {
        let len = report_len.max(16);
        let mut pkt = vec![0u8; len];
        let [cmd_lo, cmd_hi] = CMD_GET_BATTERY.to_le_bytes();
        pkt[0] = REPORT_ID;
        pkt[1] = VERSION;
        pkt[2] = FLAGS;
        pkt[3] = 0x00;
        pkt[4] = cmd_lo;
        pkt[5] = cmd_hi;
        pkt[6] = BIZ_CODE;
        pkt[7] = seq;
        pkt[8] = xor_checksum(&pkt[2..8]);
        pkt
    }

    pub fn parse_battery_reply(reply: &[u8], expected_seq: u8) -> Option<BatteryReading> {
        if reply.len() < 11 {
            return None;
        }
        let [cmd_lo, cmd_hi] = CMD_GET_BATTERY.to_le_bytes();
        if reply[0] != REPORT_ID
            || reply[1] != VERSION
            || reply[2] != FLAGS
            || reply[4] != cmd_lo
            || reply[5] != cmd_hi
            || reply[6] != BIZ_CODE
            || reply[7] != expected_seq
        {
            return None;
        }

        let data_len = reply[3] as usize;
        if data_len < 2 || 8 + data_len >= reply.len() {
            return None;
        }
        let expected_chk = xor_checksum(&reply[2..8 + data_len]);
        if reply[8 + data_len] != expected_chk {
            return None;
        }

        let charge_raw = reply[8];
        let level = reply[9];
        if level > 100 {
            return None;
        }

        let charge = match charge_raw {
            0 => ChargeState::Discharging,
            1 => ChargeState::Charging,
            2 => ChargeState::Full,
            _ => ChargeState::Unknown,
        };

        let mut reading = BatteryReading::online(level, charge);
        reading.detail = Some(format!("qhw charge_raw={charge_raw}"));
        Some(reading)
    }
}

fn xor_checksum(slice: &[u8]) -> u8 {
    slice.iter().fold(0u8, |acc, &byte| acc ^ byte)
}

impl ProtocolDriver for MchoseQhwDriver {
    fn name(&self) -> &'static str {
        "mchose_qhw"
    }

    fn access_mode(&self, _spec: &DeviceSpec) -> AccessMode {
        AccessMode::ReadWrite
    }

    fn read_battery(
        &self,
        transport: &mut dyn HidTransport,
        spec: &DeviceSpec,
        debug: bool,
    ) -> BatteryReading {
        let report_len = spec.output_len.or(spec.input_len).unwrap_or(64) as usize;
        transport.drain_input(report_len);

        for attempt in 1..=3u8 {
            let req = Self::build_battery_request(report_len, attempt);
            if debug {
                eprintln!(
                    "[mchose_qhw] TX attempt={attempt}: {}",
                    format_hex(&req[..12])
                );
            }
            if let Err(err) = transport.write_output(&req) {
                return BatteryReading::error(err);
            }

            for _ in 0..5 {
                match transport.read_input(report_len, Duration::from_millis(120)) {
                    Ok(Some(reply)) => {
                        if debug {
                            eprintln!(
                                "[mchose_qhw] RX: {}",
                                format_hex(&reply[..reply.len().min(16)])
                            );
                        }
                        if let Some(reading) = Self::parse_battery_reply(&reply, attempt) {
                            return reading;
                        }
                    }
                    Ok(None) => continue,
                    Err(err) => return BatteryReading::error(err),
                }
            }
        }

        BatteryReading::sleeping("键盘休眠或未连接")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::mock::MockTransport;
    use crate::model::{DeviceKind, ReadStatus};

    fn test_spec() -> DeviceSpec {
        DeviceSpec {
            id: "mchose-g87-v3-24g".into(),
            group: None,
            name: "MCHOSE G87 V3".into(),
            kind: DeviceKind::Keyboard,
            vendor_id: 0x3837,
            product_id: 0x1015,
            bluetooth_vendor_id: None,
            bluetooth_pids: Vec::new(),
            product_contains: Some("G87 V3".into()),
            usage_page: Some(0xFF80),
            usage: Some(0x0001),
            input_len: Some(64),
            output_len: Some(64),
            feature_len: None,
            protocol: "mchose_qhw".into(),
            params: toml::Table::new(),
        }
    }

    #[test]
    fn parses_real_g87_v3_capture() {
        let mut transport = MockTransport::default();
        let mut reply = vec![0u8; 64];
        let capture = [
            0x4d, 0x01, 0x03, 0x02, 0x04, 0x09, 0x00, 0x01, 0x00, 0x3f, 0x32,
        ];
        reply[..capture.len()].copy_from_slice(&capture);
        transport.input_replies.push_back(Ok(Some(reply)));

        let reading = MchoseQhwDriver.read_battery(&mut transport, &test_spec(), false);
        assert_eq!(reading.status, ReadStatus::Online);
        assert_eq!(reading.percent, Some(63));
        assert_eq!(reading.charge, ChargeState::Discharging);
    }

    #[test]
    fn rejects_corrupted_checksum_and_handles_timeout() {
        let mut transport = MockTransport::default();
        let mut bad = vec![0u8; 64];
        let capture = [
            0x4d, 0x01, 0x03, 0x02, 0x04, 0x09, 0x00, 0x01, 0x01, 0x50, 0xFF,
        ];
        bad[..capture.len()].copy_from_slice(&capture);
        transport.input_replies.push_back(Ok(Some(bad)));

        let reading = MchoseQhwDriver.read_battery(&mut transport, &test_spec(), false);
        assert_eq!(reading.status, ReadStatus::Sleeping);
        assert_eq!(reading.percent, None);
    }
}

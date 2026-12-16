use super::{format_hex, ProtocolDriver};
use crate::hid::{AccessMode, HidTransport};
use crate::model::{BatteryReading, ChargeState};
use crate::registry::DeviceSpec;
#[cfg(not(test))]
use std::time::Duration;

const REPORT_LEN: usize = 91;
const CMD_CLASS_POWER: u8 = 0x07;
const CMD_GET_BATTERY: u8 = 0x80;
const CMD_GET_CHARGING: u8 = 0x84;
const STATUS_BUSY: u8 = 0x01;
const STATUS_SUCCESS: u8 = 0x02;
const STATUS_FAILURE: u8 = 0x03;
const STATUS_TIMEOUT: u8 = 0x04;
const STATUS_NO_RESPONSE: u8 = 0x05;

pub struct Razer90Driver;

impl Razer90Driver {
    pub fn build_packet(tx_id: u8, cmd_class: u8, cmd_id: u8, data_size: u8) -> [u8; REPORT_LEN] {
        let mut pkt = [0u8; REPORT_LEN];
        pkt[0] = 0x00;
        pkt[1] = 0x00;
        pkt[2] = tx_id;
        pkt[6] = data_size;
        pkt[7] = cmd_class;
        pkt[8] = cmd_id;
        pkt[89] = compute_crc(&pkt);
        pkt
    }

    fn query_command(
        transport: &mut dyn HidTransport,
        tx_id: u8,
        cmd_class: u8,
        cmd_id: u8,
        debug: bool,
    ) -> Result<Option<Vec<u8>>, String> {
        let pkt = Self::build_packet(tx_id, cmd_class, cmd_id, 0x02);

        for attempt in 0..4 {
            if debug {
                eprintln!(
                    "[razer90] TX attempt={attempt} cmd={cmd_class:02x}/{cmd_id:02x}: {}",
                    format_hex(&pkt[..16])
                );
            }
            transport.set_feature(&pkt)?;

            let mut foreign_reply_hits = 0u8;
            for poll in 0..6 {
                #[cfg(not(test))]
                std::thread::sleep(Duration::from_millis(5));

                let resp = transport.get_feature(0x00, REPORT_LEN)?;
                if resp.len() != REPORT_LEN {
                    continue;
                }
                if resp[2] != tx_id || resp[7] != cmd_class || resp[8] != cmd_id {
                    foreign_reply_hits += 1;
                    if foreign_reply_hits >= 2 {
                        if debug {
                            eprintln!(
                                "[razer90] slot preempted by cmd={:02x}/{:02x}, backing off",
                                resp[7], resp[8]
                            );
                        }
                        #[cfg(not(test))]
                        std::thread::sleep(Duration::from_millis(8));
                        break;
                    }
                    continue;
                }
                if compute_crc(&resp) != resp[89] {
                    if debug {
                        eprintln!("[razer90] RX crc mismatch poll={poll}");
                    }
                    continue;
                }
                if debug {
                    eprintln!(
                        "[razer90] RX attempt={attempt} poll={poll} st=0x{:02x}: {}",
                        resp[1],
                        format_hex(&resp[..16])
                    );
                }
                match resp[1] {
                    STATUS_SUCCESS => return Ok(Some(resp)),
                    STATUS_BUSY => continue,
                    STATUS_TIMEOUT | STATUS_NO_RESPONSE => return Ok(None),
                    STATUS_FAILURE => return Err("device returned command failure".to_string()),
                    _ => continue,
                }
            }
        }
        Ok(None)
    }
}

fn compute_crc(report: &[u8]) -> u8 {
    report[3..89].iter().fold(0u8, |acc, &byte| acc ^ byte)
}

impl ProtocolDriver for Razer90Driver {
    fn name(&self) -> &'static str {
        "razer90"
    }

    fn access_mode(&self, _spec: &DeviceSpec) -> AccessMode {
        AccessMode::FeatureOnly
    }

    fn validate_spec(&self, spec: &DeviceSpec) -> Result<(), String> {
        if let Some(val) = spec.params.get("transaction_id") {
            let tx = val
                .as_integer()
                .ok_or_else(|| "razer90: params.transaction_id must be an integer".to_string())?;
            if !(0..=255).contains(&tx) {
                return Err("razer90: params.transaction_id must be in 0..=255".to_string());
            }
        }
        Ok(())
    }

    fn read_battery(
        &self,
        transport: &mut dyn HidTransport,
        spec: &DeviceSpec,
        debug: bool,
    ) -> BatteryReading {
        let tx_id = spec
            .params
            .get("transaction_id")
            .and_then(|val| val.as_integer())
            .map(|val| val as u8)
            .unwrap_or(0x1F);

        let bat_resp =
            match Self::query_command(transport, tx_id, CMD_CLASS_POWER, CMD_GET_BATTERY, debug) {
                Ok(Some(resp)) => resp,
                Ok(None) => return BatteryReading::sleeping("鼠标休眠或未唤醒"),
                Err(err) => return BatteryReading::error(err),
            };

        let raw_level = bat_resp[10];
        #[cfg(not(test))]
        std::thread::sleep(Duration::from_millis(10));
        let charging =
            match Self::query_command(transport, tx_id, CMD_CLASS_POWER, CMD_GET_CHARGING, debug) {
                Ok(Some(resp)) => Some(resp[10] != 0),
                _ => None,
            };

        if raw_level == 0 && charging != Some(true) {
            return BatteryReading::sleeping("鼠标休眠或已关机");
        }

        let percent = (((raw_level as u16) * 100 + 127) / 255).min(100) as u8;
        let charge = match charging {
            Some(true) if percent >= 100 => ChargeState::Full,
            Some(true) => ChargeState::Charging,
            Some(false) => ChargeState::Discharging,
            None => ChargeState::Unknown,
        };

        let mut reading = BatteryReading::online(percent, charge);
        reading.detail = Some(format!("raw={raw_level}/255"));
        reading
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::mock::MockTransport;
    use crate::model::{DeviceKind, ReadStatus};

    fn test_spec() -> DeviceSpec {
        let mut params = toml::Table::new();
        params.insert("transaction_id".into(), toml::Value::Integer(0x1F));
        DeviceSpec {
            id: "razer-test".into(),
            group: None,
            name: "Razer Test".into(),
            kind: DeviceKind::Mouse,
            vendor_id: 0x1532,
            product_id: 0x00AB,
            bluetooth_vendor_id: None,
            bluetooth_pids: Vec::new(),
            product_contains: None,
            usage_page: Some(0x0001),
            usage: Some(0x0002),
            input_len: None,
            output_len: None,
            feature_len: Some(91),
            protocol: "razer90".into(),
            params,
        }
    }

    fn make_reply(status: u8, tx_id: u8, cmd_class: u8, cmd_id: u8, arg1: u8) -> Vec<u8> {
        let mut pkt = vec![0u8; REPORT_LEN];
        pkt[1] = status;
        pkt[2] = tx_id;
        pkt[6] = 0x02;
        pkt[7] = cmd_class;
        pkt[8] = cmd_id;
        pkt[10] = arg1;
        pkt[89] = compute_crc(&pkt);
        pkt
    }

    #[test]
    fn parses_real_basilisk_v3_pro_with_synapse_noise() {
        let mut transport = MockTransport::default();
        // First reply is Synapse RGB chatter (class 0x0F, cmd 0x03) -> must be ignored.
        transport
            .feature_replies
            .push_back(Ok(make_reply(STATUS_SUCCESS, 0x1B, 0x0F, 0x03, 0xFF)));
        // Second reply is real battery 0x6E = 110/255 -> 43%.
        transport
            .feature_replies
            .push_back(Ok(make_reply(STATUS_SUCCESS, 0x1F, 0x07, 0x80, 0x6E)));
        // Charging reply = 0 (discharging).
        transport
            .feature_replies
            .push_back(Ok(make_reply(STATUS_SUCCESS, 0x1F, 0x07, 0x84, 0x00)));

        let reading = Razer90Driver.read_battery(&mut transport, &test_spec(), false);
        assert_eq!(reading.status, ReadStatus::Online);
        assert_eq!(reading.percent, Some(43));
        assert_eq!(reading.charge, ChargeState::Discharging);
    }

    #[test]
    fn rejects_bad_crc_and_detects_charging() {
        let mut transport = MockTransport::default();
        let mut bad = make_reply(STATUS_SUCCESS, 0x1F, 0x07, 0x80, 0xFF);
        bad[89] ^= 0x01;
        transport.feature_replies.push_back(Ok(bad));
        transport
            .feature_replies
            .push_back(Ok(make_reply(STATUS_SUCCESS, 0x1F, 0x07, 0x80, 0x80)));
        transport
            .feature_replies
            .push_back(Ok(make_reply(STATUS_SUCCESS, 0x1F, 0x07, 0x84, 0x01)));

        let reading = Razer90Driver.read_battery(&mut transport, &test_spec(), false);
        assert_eq!(reading.status, ReadStatus::Online);
        assert_eq!(reading.percent, Some(50));
        assert_eq!(reading.charge, ChargeState::Charging);
    }

    #[test]
    fn zero_level_while_not_charging_is_sleeping() {
        let mut transport = MockTransport::default();
        transport
            .feature_replies
            .push_back(Ok(make_reply(STATUS_SUCCESS, 0x1F, 0x07, 0x80, 0x00)));
        transport
            .feature_replies
            .push_back(Ok(make_reply(STATUS_SUCCESS, 0x1F, 0x07, 0x84, 0x00)));

        let reading = Razer90Driver.read_battery(&mut transport, &test_spec(), false);
        assert_eq!(reading.status, ReadStatus::Sleeping);
        assert_eq!(reading.percent, None);
    }

    #[test]
    fn bails_out_early_when_synapse_repeatedly_preempts_slot() {
        let mut transport = MockTransport::default();
        transport
            .feature_replies
            .push_back(Ok(make_reply(STATUS_SUCCESS, 0x1B, 0x0F, 0x03, 0x01)));
        transport
            .feature_replies
            .push_back(Ok(make_reply(STATUS_SUCCESS, 0x1C, 0x0F, 0x03, 0x02)));
        transport
            .feature_replies
            .push_back(Ok(make_reply(STATUS_SUCCESS, 0x1F, 0x07, 0x80, 0x6E)));
        transport
            .feature_replies
            .push_back(Ok(make_reply(STATUS_SUCCESS, 0x1F, 0x07, 0x84, 0x00)));

        let reading = Razer90Driver.read_battery(&mut transport, &test_spec(), false);
        assert_eq!(reading.status, ReadStatus::Online);
        assert_eq!(reading.percent, Some(43));
        assert_eq!(transport.sent_features.len(), 3);
    }
}

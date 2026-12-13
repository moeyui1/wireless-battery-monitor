use super::{format_hex, ProtocolDriver};
use crate::hid::{AccessMode, HidTransport};
use crate::model::{BatteryReading, ChargeState};
use crate::registry::DeviceSpec;
use std::time::Duration;

pub struct GenericFrameDriver;

struct FrameParams {
    use_feature: bool,
    report_len: usize,
    request: Vec<u8>,
    reply_prefix: Vec<u8>,
    reply_match_offset: usize,
    battery_offset: usize,
    battery_max: u16,
    status_offset: Option<usize>,
    charging_values: Vec<u8>,
    full_values: Vec<u8>,
    discharging_values: Vec<u8>,
    sleeping_values: Vec<u8>,
    timeout_ms: u64,
}

fn parse_hex(text: &str) -> Result<Vec<u8>, String> {
    let clean: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
    if !clean.len().is_multiple_of(2) {
        return Err(format!("invalid hex length: '{text}'"));
    }
    let mut out = Vec::with_capacity(clean.len() / 2);
    for idx in (0..clean.len()).step_by(2) {
        let byte = u8::from_str_radix(&clean[idx..idx + 2], 16)
            .map_err(|err| format!("invalid hex '{text}': {err}"))?;
        out.push(byte);
    }
    Ok(out)
}

fn u8_array_param(table: &toml::Table, key: &str) -> Vec<u8> {
    table
        .get(key)
        .and_then(|val| val.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item.as_integer().map(|v| v as u8))
                .collect()
        })
        .unwrap_or_default()
}

impl FrameParams {
    fn from_spec(spec: &DeviceSpec) -> Result<Self, String> {
        let p = &spec.params;
        let use_feature = p
            .get("mode")
            .and_then(|v| v.as_str())
            .map(|mode| mode.eq_ignore_ascii_case("feature"))
            .unwrap_or(false);

        let report_len = p
            .get("report_len")
            .and_then(|v| v.as_integer())
            .map(|v| v as usize)
            .or_else(|| spec.output_len.or(spec.feature_len).map(|v| v as usize))
            .unwrap_or(64);

        let req_hex = p
            .get("request_hex")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "generic_frame requires params.request_hex".to_string())?;
        let mut request = parse_hex(req_hex)?;
        if request.len() > report_len {
            return Err("params.request_hex exceeds report_len".to_string());
        }
        request.resize(report_len, 0);

        let reply_prefix = match p.get("reply_prefix_hex").and_then(|v| v.as_str()) {
            Some(hex) => parse_hex(hex)?,
            None => Vec::new(),
        };

        let reply_match_offset = p
            .get("reply_match_offset")
            .and_then(|v| v.as_integer())
            .unwrap_or(0) as usize;

        let battery_offset = p
            .get("battery_offset")
            .and_then(|v| v.as_integer())
            .ok_or_else(|| "generic_frame requires params.battery_offset".to_string())?
            as usize;

        let battery_max = p
            .get("battery_max")
            .and_then(|v| v.as_integer())
            .unwrap_or(100)
            .clamp(1, 255) as u16;

        let status_offset = p
            .get("status_offset")
            .and_then(|v| v.as_integer())
            .map(|v| v as usize);

        let timeout_ms = p
            .get("timeout_ms")
            .and_then(|v| v.as_integer())
            .unwrap_or(700)
            .clamp(100, 5000) as u64;

        Ok(Self {
            use_feature,
            report_len,
            request,
            reply_prefix,
            reply_match_offset,
            battery_offset,
            battery_max,
            status_offset,
            charging_values: u8_array_param(p, "charging_values"),
            full_values: u8_array_param(p, "full_values"),
            discharging_values: u8_array_param(p, "discharging_values"),
            sleeping_values: u8_array_param(p, "sleeping_values"),
            timeout_ms,
        })
    }

    fn parse_reply(&self, reply: &[u8]) -> Option<BatteryReading> {
        if reply.len() <= self.battery_offset {
            return None;
        }
        if !self.reply_prefix.is_empty() {
            let end = self.reply_match_offset + self.reply_prefix.len();
            if reply.len() < end
                || &reply[self.reply_match_offset..end] != self.reply_prefix.as_slice()
            {
                return None;
            }
        }

        let mut charge = ChargeState::Unknown;
        if let Some(offset) = self.status_offset {
            if let Some(&state_byte) = reply.get(offset) {
                if self.sleeping_values.contains(&state_byte) {
                    return Some(BatteryReading::sleeping("设备休眠或未连接"));
                }
                if self.charging_values.contains(&state_byte) {
                    charge = ChargeState::Charging;
                } else if self.full_values.contains(&state_byte) {
                    charge = ChargeState::Full;
                } else if self.discharging_values.contains(&state_byte) {
                    charge = ChargeState::Discharging;
                }
            }
        }

        let raw = reply[self.battery_offset];
        if raw as u16 > self.battery_max {
            return None;
        }
        let percent = if self.battery_max == 100 {
            raw
        } else {
            (((raw as u16) * 100 + self.battery_max / 2) / self.battery_max).min(100) as u8
        };
        Some(BatteryReading::online(percent, charge))
    }
}

impl ProtocolDriver for GenericFrameDriver {
    fn name(&self) -> &'static str {
        "generic_frame"
    }

    fn access_mode(&self, spec: &DeviceSpec) -> AccessMode {
        let is_feature = spec
            .params
            .get("mode")
            .and_then(|v| v.as_str())
            .map(|mode| mode.eq_ignore_ascii_case("feature"))
            .unwrap_or(false);
        if is_feature {
            AccessMode::FeatureOnly
        } else {
            AccessMode::ReadWrite
        }
    }

    fn read_battery(
        &self,
        transport: &mut dyn HidTransport,
        spec: &DeviceSpec,
        debug: bool,
    ) -> BatteryReading {
        let params = match FrameParams::from_spec(spec) {
            Ok(parsed) => parsed,
            Err(err) => return BatteryReading::error(err),
        };

        if params.use_feature {
            let report_id = params.request.first().copied().unwrap_or(0);
            if let Err(err) = transport.set_feature(&params.request) {
                return BatteryReading::error(err);
            }
            for _ in 0..5 {
                #[cfg(not(test))]
                std::thread::sleep(Duration::from_millis(30));
                match transport.get_feature(report_id, params.report_len) {
                    Ok(reply) => {
                        if debug {
                            eprintln!(
                                "[generic_frame] RX feat: {}",
                                format_hex(&reply[..reply.len().min(16)])
                            );
                        }
                        if let Some(reading) = params.parse_reply(&reply) {
                            return reading;
                        }
                    }
                    Err(err) => return BatteryReading::error(err),
                }
            }
            return BatteryReading::sleeping("设备无响应或休眠");
        }

        transport.drain_input(params.report_len);
        let poll_timeout = Duration::from_millis((params.timeout_ms / 5).max(50));
        for attempt in 0..3 {
            if debug {
                eprintln!(
                    "[generic_frame] TX attempt={attempt}: {}",
                    format_hex(&params.request[..params.request.len().min(16)])
                );
            }
            if let Err(err) = transport.write_output(&params.request) {
                return BatteryReading::error(err);
            }
            for _ in 0..5 {
                match transport.read_input(params.report_len, poll_timeout) {
                    Ok(Some(reply)) => {
                        if debug {
                            eprintln!(
                                "[generic_frame] RX: {}",
                                format_hex(&reply[..reply.len().min(16)])
                            );
                        }
                        if let Some(reading) = params.parse_reply(&reply) {
                            return reading;
                        }
                    }
                    Ok(None) => continue,
                    Err(err) => return BatteryReading::error(err),
                }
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
    use crate::registry::DeviceRegistry;

    #[test]
    fn mchose_x9_toml_definition_parses_real_packets() {
        let reg = DeviceRegistry::load_default().expect("load default");
        let spec = reg
            .specs()
            .iter()
            .find(|item| item.id == "mchose-x9-24g")
            .expect("x9 spec");

        let mut transport = MockTransport::default();
        let mut rx = vec![0u8; 64];
        rx[0] = 0x55;
        rx[1] = 0x65;
        rx[2] = 0x14;
        rx[3] = 0x02;
        transport.input_replies.push_back(Ok(Some(rx)));

        let reading = GenericFrameDriver.read_battery(&mut transport, spec, false);
        assert_eq!(reading.status, ReadStatus::Online);
        assert_eq!(reading.percent, Some(20));
        assert_eq!(reading.charge, ChargeState::Discharging);

        let mut transport_sleep = MockTransport::default();
        let mut rx_sleep = vec![0u8; 64];
        rx_sleep[0] = 0x55;
        rx_sleep[1] = 0x65;
        rx_sleep[2] = 0x00;
        rx_sleep[3] = 0x1A;
        transport_sleep.input_replies.push_back(Ok(Some(rx_sleep)));

        let reading_sleep = GenericFrameDriver.read_battery(&mut transport_sleep, spec, false);
        assert_eq!(reading_sleep.status, ReadStatus::Sleeping);
        assert_eq!(reading_sleep.percent, None);
    }
}

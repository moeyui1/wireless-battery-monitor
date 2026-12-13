use super::{format_hex, ProtocolDriver};
use crate::hid::{AccessMode, HidTransport};
use crate::model::{BatteryReading, ChargeState};
use crate::registry::DeviceSpec;
use std::time::Duration;

pub struct GenericFrameDriver;

#[derive(Clone, Copy)]
enum ChecksumKind {
    Sum8,
    Xor8,
}

#[derive(Clone, Copy)]
struct ChecksumRule {
    kind: ChecksumKind,
    start: usize,
    end: usize,
    offset: usize,
    seed: u8,
}

impl ChecksumRule {
    fn compute(self, frame: &[u8]) -> Option<u8> {
        if self.end > frame.len() || self.start > self.end || self.offset >= frame.len() {
            return None;
        }
        let slice = &frame[self.start..self.end];
        let value = match self.kind {
            ChecksumKind::Sum8 => slice
                .iter()
                .fold(self.seed, |acc, &byte| acc.wrapping_add(byte)),
            ChecksumKind::Xor8 => slice.iter().fold(self.seed, |acc, &byte| acc ^ byte),
        };
        Some(value)
    }
}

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
    reply_checksum: Option<ChecksumRule>,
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

fn parse_checksum_rule(
    table: &toml::Table,
    prefix: &str,
    report_len: usize,
) -> Result<Option<ChecksumRule>, String> {
    let kind_key = format!("{prefix}_checksum");
    let Some(kind_val) = table.get(&kind_key) else {
        return Ok(None);
    };
    let kind_str = kind_val
        .as_str()
        .ok_or_else(|| format!("generic_frame: params.{kind_key} must be a string"))?;
    let kind = match kind_str {
        "sum8" => ChecksumKind::Sum8,
        "xor8" => ChecksumKind::Xor8,
        other => {
            return Err(format!(
                "generic_frame: unknown params.{kind_key}='{other}' (expected 'sum8' or 'xor8')"
            ))
        }
    };
    let start = table
        .get(&format!("{prefix}_checksum_start"))
        .and_then(|v| v.as_integer())
        .unwrap_or(0) as usize;
    let offset = table
        .get(&format!("{prefix}_checksum_offset"))
        .and_then(|v| v.as_integer())
        .unwrap_or((report_len.saturating_sub(1)) as i64) as usize;
    let end = table
        .get(&format!("{prefix}_checksum_end"))
        .and_then(|v| v.as_integer())
        .unwrap_or(offset as i64) as usize;
    let seed = table
        .get(&format!("{prefix}_checksum_seed"))
        .and_then(|v| v.as_integer())
        .unwrap_or(0) as u8;
    if offset >= report_len || start > end || end > report_len {
        return Err(format!(
            "generic_frame: invalid {prefix}_checksum range [{start}..{end}) -> {offset} for report_len={report_len}"
        ));
    }
    Ok(Some(ChecksumRule {
        kind,
        start,
        end,
        offset,
        seed,
    }))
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
        if let Some(rule) = parse_checksum_rule(p, "request", report_len)? {
            if let Some(byte) = rule.compute(&request) {
                request[rule.offset] = byte;
            }
        }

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
        if battery_offset >= report_len {
            return Err("params.battery_offset exceeds report_len".to_string());
        }

        let battery_max = p
            .get("battery_max")
            .and_then(|v| v.as_integer())
            .unwrap_or(100)
            .clamp(1, 255) as u16;

        let status_offset = p
            .get("status_offset")
            .and_then(|v| v.as_integer())
            .map(|v| v as usize);
        let reply_checksum = parse_checksum_rule(p, "reply", report_len)?;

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
            reply_checksum,
            timeout_ms,
        })
    }

    fn parse_reply(&self, reply: &[u8]) -> Option<BatteryReading> {
        if reply.len() <= self.battery_offset {
            return None;
        }
        if let Some(rule) = self.reply_checksum {
            let expected = rule.compute(reply)?;
            if reply.get(rule.offset).copied()? != expected {
                return None;
            }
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

    fn validate_spec(&self, spec: &DeviceSpec) -> Result<(), String> {
        let _ = FrameParams::from_spec(spec)?;
        Ok(())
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

    #[test]
    fn sum8_checksum_computes_request_and_validates_reply() {
        let spec: DeviceSpec = toml::from_str(
            r#"
            id = "sum8-kb"
            name = "Sum8 Keyboard"
            kind = "keyboard"
            vendor_id = 0x41E4
            product_id = 0x2001
            usage_page = 0xFF02
            usage = 0x0002
            input_len = 20
            output_len = 20
            protocol = "generic_frame"

            [params]
            report_len = 20
            request_hex = "13 4A 01 00 00"
            request_checksum = "sum8"
            request_checksum_start = 0
            request_checksum_end = 19
            request_checksum_offset = 19
            reply_prefix_hex = "13 4A"
            reply_checksum = "sum8"
            reply_checksum_start = 0
            reply_checksum_end = 19
            reply_checksum_offset = 19
            battery_offset = 5
            status_offset = 6
            charging_values = [0x10]
            discharging_values = [0x01]
            "#,
        )
        .expect("parse spec");

        let mut transport = MockTransport::default();
        let mut rx_bad = vec![0u8; 20];
        rx_bad[0] = 0x13;
        rx_bad[1] = 0x4A;
        rx_bad[5] = 88;
        rx_bad[6] = 0x01;
        rx_bad[19] = 0xFF; // bad checksum

        let mut rx_good = rx_bad.clone();
        rx_good[19] = rx_good[..19]
            .iter()
            .fold(0u8, |acc, &b| acc.wrapping_add(b));

        transport.input_replies.push_back(Ok(Some(rx_bad)));
        transport.input_replies.push_back(Ok(Some(rx_good)));

        let reading = GenericFrameDriver.read_battery(&mut transport, &spec, false);
        assert_eq!(
            transport.sent_outputs[0][19],
            (0x13u8).wrapping_add(0x4A).wrapping_add(0x01)
        );
        assert_eq!(reading.status, ReadStatus::Online);
        assert_eq!(reading.percent, Some(88));
        assert_eq!(reading.charge, ChargeState::Discharging);
    }
}

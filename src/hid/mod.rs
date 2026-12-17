use serde::Serialize;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::time::Duration;

#[cfg(windows)]
pub mod win32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessMode {
    FeatureOnly,
    ReadWrite,
}

#[derive(Debug, Clone, Serialize)]
pub struct HidInterfaceInfo {
    pub path: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub version: u16,
    pub manufacturer: String,
    pub product: String,
    pub usage_page: u16,
    pub usage: u16,
    pub input_len: u16,
    pub output_len: u16,
    pub feature_len: u16,
}

pub fn format_hid_scan_report(interfaces: &[HidInterfaceInfo]) -> String {
    let mut grouped: BTreeMap<(u16, u16, String, String), Vec<&HidInterfaceInfo>> = BTreeMap::new();
    for iface in interfaces {
        let key = (
            iface.vendor_id,
            iface.product_id,
            iface.manufacturer.clone(),
            iface.product.clone(),
        );
        grouped.entry(key).or_default().push(iface);
    }

    let mut output = String::new();
    for ((vid, pid, mfg, prod), list) in grouped {
        let _ = writeln!(
            output,
            "VID=0x{vid:04X} PID=0x{pid:04X} | MFG=\"{mfg}\" | PROD=\"{prod}\""
        );
        for item in list {
            let _ = writeln!(
                output,
                "  UP=0x{:04X} U=0x{:04X} in={} out={} feat={}",
                item.usage_page, item.usage, item.input_len, item.output_len, item.feature_len
            );
        }
    }
    output
}

pub trait HidTransport {
    fn set_feature(&mut self, report: &[u8]) -> Result<(), String>;
    fn get_feature(&mut self, report_id: u8, len: usize) -> Result<Vec<u8>, String>;
    fn write_output(&mut self, report: &[u8]) -> Result<(), String>;
    fn read_input(&mut self, len: usize, timeout: Duration) -> Result<Option<Vec<u8>>, String>;

    fn drain_input(&mut self, len: usize) {
        for _ in 0..8 {
            match self.read_input(len, Duration::from_millis(1)) {
                Ok(Some(_)) => continue,
                _ => break,
            }
        }
    }
}

#[cfg(test)]
pub mod mock {
    use super::HidTransport;
    use std::collections::VecDeque;
    use std::time::Duration;

    #[derive(Default)]
    pub struct MockTransport {
        pub sent_features: Vec<Vec<u8>>,
        pub sent_outputs: Vec<Vec<u8>>,
        pub feature_replies: VecDeque<Result<Vec<u8>, String>>,
        pub input_replies: VecDeque<Result<Option<Vec<u8>>, String>>,
    }

    impl HidTransport for MockTransport {
        fn set_feature(&mut self, report: &[u8]) -> Result<(), String> {
            self.sent_features.push(report.to_vec());
            Ok(())
        }

        fn get_feature(&mut self, _report_id: u8, _len: usize) -> Result<Vec<u8>, String> {
            self.feature_replies
                .pop_front()
                .unwrap_or_else(|| Err("no mock feature reply".to_string()))
        }

        fn write_output(&mut self, report: &[u8]) -> Result<(), String> {
            self.sent_outputs.push(report.to_vec());
            Ok(())
        }

        fn read_input(
            &mut self,
            _len: usize,
            _timeout: Duration,
        ) -> Result<Option<Vec<u8>>, String> {
            self.input_replies.pop_front().unwrap_or(Ok(None))
        }

        fn drain_input(&mut self, _len: usize) {}
    }
}

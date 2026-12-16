use crate::hid::HidInterfaceInfo;
use crate::model::DeviceKind;
use crate::protocols::driver_for;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

include!(concat!(env!("OUT_DIR"), "/builtin_devices.rs"));

#[derive(Debug, Clone, Deserialize)]
pub struct DeviceSpec {
    pub id: String,
    #[serde(default)]
    pub group: Option<String>,
    pub name: String,
    pub kind: DeviceKind,
    pub vendor_id: u16,
    pub product_id: u16,
    #[serde(default)]
    pub bluetooth_vendor_id: Option<u16>,
    #[serde(default)]
    pub bluetooth_pids: Vec<u16>,
    #[serde(default)]
    pub product_contains: Option<String>,
    #[serde(default)]
    pub usage_page: Option<u16>,
    #[serde(default)]
    pub usage: Option<u16>,
    #[serde(default)]
    pub input_len: Option<u16>,
    #[serde(default)]
    pub output_len: Option<u16>,
    #[serde(default)]
    pub feature_len: Option<u16>,
    pub protocol: String,
    #[serde(default)]
    pub params: toml::Table,
}

#[derive(Debug, Deserialize)]
struct DeviceFile {
    #[serde(default)]
    devices: Vec<DeviceSpec>,
}

#[derive(Debug, Clone)]
pub struct DeviceRegistry {
    specs: Vec<DeviceSpec>,
}

#[derive(Debug, Clone)]
pub struct MatchedDevice {
    pub spec: DeviceSpec,
    pub interface: HidInterfaceInfo,
    pub aux_path: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ValidationReport {
    pub sources: Vec<String>,
    pub total_devices: usize,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
}

impl ValidationReport {
    pub fn is_ok(&self) -> bool {
        self.errors.is_empty()
    }
}

impl DeviceSpec {
    pub fn logical_id(&self) -> &str {
        self.group
            .as_deref()
            .map(str::trim)
            .filter(|val| !val.is_empty())
            .unwrap_or(&self.id)
    }

    pub fn matches(&self, iface: &HidInterfaceInfo) -> bool {
        if iface.vendor_id != self.vendor_id || iface.product_id != self.product_id {
            return false;
        }
        if let Some(needle) = &self.product_contains {
            if !iface
                .product
                .to_ascii_lowercase()
                .contains(&needle.to_ascii_lowercase())
            {
                return false;
            }
        }
        if let Some(up) = self.usage_page {
            if iface.usage_page != up {
                return false;
            }
        }
        if let Some(u) = self.usage {
            if iface.usage != u {
                return false;
            }
        }
        if let Some(len) = self.input_len {
            if iface.input_len != len {
                return false;
            }
        }
        if let Some(len) = self.output_len {
            if iface.output_len != len {
                return false;
            }
        }
        if let Some(len) = self.feature_len {
            if iface.feature_len != len {
                return false;
            }
        }
        true
    }
}

impl DeviceRegistry {
    pub fn load_default() -> Result<Self, String> {
        let (registry, report) = Self::load_with_diagnostics();
        for err in &report.errors {
            eprintln!("warning: {err}");
        }
        if registry.specs.is_empty() && !report.errors.is_empty() {
            return Err(report.errors.join("; "));
        }
        Ok(registry)
    }

    pub fn load_with_diagnostics() -> (Self, ValidationReport) {
        let mut by_id: HashMap<String, usize> = HashMap::new();
        let mut specs: Vec<DeviceSpec> = Vec::new();
        let mut report = ValidationReport::default();

        for (name, content) in BUILTIN_TOMLS {
            let source = format!("builtin:{name}");
            report.sources.push(source.clone());
            match toml::from_str::<DeviceFile>(content) {
                Ok(parsed) => {
                    let valid = validate_file_specs(&source, parsed.devices, &mut report);
                    merge_specs(&mut specs, &mut by_id, valid);
                }
                Err(err) => report.errors.push(format!("{source}: {err}")),
            }
        }

        for path in external_catalog_paths() {
            if path.is_file() {
                let source = path.display().to_string();
                report.sources.push(source.clone());
                match std::fs::read_to_string(&path) {
                    Ok(content) => match toml::from_str::<DeviceFile>(&content) {
                        Ok(parsed) => {
                            let valid = validate_file_specs(&source, parsed.devices, &mut report);
                            merge_specs(&mut specs, &mut by_id, valid);
                        }
                        Err(err) => report.errors.push(format!("{source}: {err}")),
                    },
                    Err(err) => report.errors.push(format!("{source}: {err}")),
                }
            }
        }

        report.total_devices = specs.len();
        (Self { specs }, report)
    }

    #[cfg(test)]
    pub fn specs(&self) -> &[DeviceSpec] {
        &self.specs
    }

    pub fn find_bluetooth_alias(&self, vendor_id: u16, product_id: u16) -> Option<&DeviceSpec> {
        if vendor_id == 0 || product_id == 0 {
            return None;
        }
        self.specs.iter().find(|spec| {
            let bt_vid = spec.bluetooth_vendor_id.unwrap_or(spec.vendor_id);
            bt_vid == vendor_id && spec.bluetooth_pids.contains(&product_id)
        })
    }

    pub fn match_interfaces(&self, interfaces: &[HidInterfaceInfo]) -> Vec<MatchedDevice> {
        let mut matched = Vec::new();
        for spec in &self.specs {
            if let Some(iface) = interfaces.iter().find(|item| spec.matches(item)) {
                let aux_path = if spec.protocol == "logitech_hidpp" {
                    find_logitech_short_sibling(iface, interfaces)
                } else if spec.protocol == "compx_08" && iface.input_len == 0 {
                    find_compx_input_sibling(iface, interfaces)
                } else {
                    None
                };
                matched.push(MatchedDevice {
                    spec: spec.clone(),
                    interface: iface.clone(),
                    aux_path,
                });
            }
        }
        matched
    }
}

fn find_compx_input_sibling(
    primary: &HidInterfaceInfo,
    interfaces: &[HidInterfaceInfo],
) -> Option<String> {
    let primary_key = hid_physical_prefix(&primary.path);
    let mut fallback: Option<String> = None;
    for candidate in interfaces {
        if candidate.vendor_id != primary.vendor_id
            || candidate.product_id != primary.product_id
            || candidate.usage_page != 0xFF01
            || candidate.usage != 0x0000
            || candidate.input_len < 17
        {
            continue;
        }
        if !primary_key.is_empty() && hid_physical_prefix(&candidate.path) == primary_key {
            return Some(candidate.path.clone());
        }
        if fallback.is_none() {
            fallback = Some(candidate.path.clone());
        }
    }
    fallback
}

fn find_logitech_short_sibling(
    primary: &HidInterfaceInfo,
    interfaces: &[HidInterfaceInfo],
) -> Option<String> {
    let primary_key = hid_physical_prefix(&primary.path);
    let mut fallback: Option<String> = None;
    for candidate in interfaces {
        if candidate.vendor_id != primary.vendor_id
            || candidate.product_id != primary.product_id
            || candidate.usage_page != 0xFF00
            || candidate.usage != 0x0001
            || candidate.input_len != 7
            || candidate.output_len != 7
        {
            continue;
        }
        if !primary_key.is_empty() && hid_physical_prefix(&candidate.path) == primary_key {
            return Some(candidate.path.clone());
        }
        if fallback.is_none() {
            fallback = Some(candidate.path.clone());
        }
    }
    fallback
}

fn hid_physical_prefix(path: &str) -> String {
    let lower = path.to_ascii_lowercase();
    let Some(first_hash) = lower.find('#') else {
        return String::new();
    };
    let rest = &lower[first_hash + 1..];
    let Some(second_rel) = rest.find('#') else {
        return String::new();
    };
    let second_hash = first_hash + 1 + second_rel;
    let tail = &lower[second_hash + 1..];
    let Some(third_rel) = tail.find('#') else {
        return String::new();
    };
    let mut hw_part = lower[first_hash + 1..second_hash].to_string();
    if let Some(col_idx) = hw_part.find("&col") {
        let remove_end = (col_idx + 6).min(hw_part.len());
        hw_part.replace_range(col_idx..remove_end, "");
    }
    let mut inst_part = tail[..third_rel].to_string();
    if let Some(amp_idx) = inst_part.rfind('&') {
        inst_part.truncate(amp_idx);
    }
    format!("{hw_part}#{inst_part}")
}

fn validate_file_specs(
    source: &str,
    incoming: Vec<DeviceSpec>,
    report: &mut ValidationReport,
) -> Vec<DeviceSpec> {
    let mut seen_in_file = HashSet::new();
    let mut valid = Vec::with_capacity(incoming.len());
    for spec in incoming {
        if spec.id.trim().is_empty() {
            report
                .errors
                .push(format!("{source}: device entry has empty id"));
            continue;
        }
        if !seen_in_file.insert(spec.id.clone()) {
            report
                .errors
                .push(format!("{source}: duplicate device id '{}'", spec.id));
            continue;
        }
        if spec.name.trim().is_empty() {
            report
                .errors
                .push(format!("{source} [{}]: device name is empty", spec.id));
            continue;
        }
        let Some(driver) = driver_for(&spec.protocol) else {
            report.errors.push(format!(
                "{source} [{}]: unknown protocol '{}'",
                spec.id, spec.protocol
            ));
            continue;
        };
        if let Err(err) = driver.validate_spec(&spec) {
            report.errors.push(format!("{source} [{}]: {err}", spec.id));
            continue;
        }
        if spec.usage_page.is_none()
            && spec.input_len.is_none()
            && spec.output_len.is_none()
            && spec.feature_len.is_none()
        {
            report.warnings.push(format!(
                "{source} [{}]: no usage_page or report length filter; matching may be too broad",
                spec.id
            ));
        }
        valid.push(spec);
    }
    valid
}

fn merge_specs(
    target: &mut Vec<DeviceSpec>,
    by_id: &mut HashMap<String, usize>,
    incoming: Vec<DeviceSpec>,
) {
    for spec in incoming {
        if let Some(&idx) = by_id.get(&spec.id) {
            target[idx] = spec;
        } else {
            let idx = target.len();
            by_id.insert(spec.id.clone(), idx);
            target.push(spec);
        }
    }
}

fn external_catalog_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(appdata) = std::env::var("APPDATA") {
        paths.push(
            Path::new(&appdata)
                .join("wireless-battery-monitor")
                .join("devices.toml"),
        );
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            paths.push(dir.join("devices.local.toml"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        let local = cwd.join("devices.local.toml");
        if !paths.contains(&local) {
            paths.push(local);
        }
    }
    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_catalog_loads_and_matches_known_devices() {
        let (registry, report) = DeviceRegistry::load_with_diagnostics();
        assert!(
            report.is_ok(),
            "builtin catalog errors: {:?}",
            report.errors
        );
        assert!(
            report.warnings.is_empty(),
            "warnings: {:?}",
            report.warnings
        );
        assert!(registry.specs().len() >= 8);

        let mut merged = registry.specs().to_vec();
        let mut by_id: HashMap<String, usize> = merged
            .iter()
            .enumerate()
            .map(|(idx, item)| (item.id.clone(), idx))
            .collect();
        let override_file: DeviceFile = toml::from_str(
            r#"
            [[devices]]
            id = "razer-basilisk-v3-pro-wireless"
            name = "My Basilisk"
            kind = "mouse"
            vendor_id = 0x1532
            product_id = 0x00AB
            protocol = "razer90"
            "#,
        )
        .expect("override toml");
        merge_specs(&mut merged, &mut by_id, override_file.devices);
        let overridden = merged
            .iter()
            .find(|item| item.id == "razer-basilisk-v3-pro-wireless")
            .expect("overridden basilisk entry");
        assert_eq!(overridden.name, "My Basilisk");

        let interfaces = vec![
            HidInterfaceInfo {
                path: "razer-feat".into(),
                vendor_id: 0x1532,
                product_id: 0x00AB,
                version: 0,
                manufacturer: "Razer".into(),
                product: "Razer Basilisk V3 Pro".into(),
                usage_page: 0x0001,
                usage: 0x0002,
                input_len: 9,
                output_len: 0,
                feature_len: 91,
            },
            HidInterfaceInfo {
                path: "mchose-ff80".into(),
                vendor_id: 0x3837,
                product_id: 0x1015,
                version: 0,
                manufacturer: "MCHOSE".into(),
                product: "MCHOSE G87 V3 2.4G".into(),
                usage_page: 0xFF80,
                usage: 0x0001,
                input_len: 64,
                output_len: 64,
                feature_len: 0,
            },
            HidInterfaceInfo {
                path: "unknown-screen".into(),
                vendor_id: 0x3633,
                product_id: 0x0016,
                version: 0,
                manufacturer: "DC".into(),
                product: "CH270-DIGITAL".into(),
                usage_page: 0x00FF,
                usage: 0x0001,
                input_len: 64,
                output_len: 64,
                feature_len: 64,
            },
        ];

        let matched = registry.match_interfaces(&interfaces);
        assert_eq!(matched.len(), 2);
        assert!(matched
            .iter()
            .any(|item| item.spec.id == "razer-basilisk-v3-pro-wireless"));
        assert!(matched
            .iter()
            .any(|item| item.spec.id == "mchose-g87-v3-24g"));
    }

    #[test]
    fn validator_catches_unknown_protocol_and_bad_params() {
        let parsed: DeviceFile = toml::from_str(
            r#"
            [[devices]]
            id = "bad-proto"
            name = "Bad Proto"
            kind = "mouse"
            vendor_id = 0x1111
            product_id = 0x2222
            usage_page = 0xFF00
            protocol = "nonexistent"

            [[devices]]
            id = "bad-frame"
            name = "Bad Frame"
            kind = "mouse"
            vendor_id = 0x1111
            product_id = 0x2223
            usage_page = 0xFF00
            protocol = "generic_frame"
            "#,
        )
        .expect("toml syntax");
        let mut report = ValidationReport::default();
        let valid = validate_file_specs("test.toml", parsed.devices, &mut report);
        assert!(valid.is_empty());
        assert_eq!(report.errors.len(), 2);
    }
}

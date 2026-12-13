use crate::hid::HidInterfaceInfo;
use crate::model::DeviceKind;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const BUILTIN_TOMLS: &[(&str, &str)] = &[
    ("razer.toml", include_str!("../devices/razer.toml")),
    ("mchose.toml", include_str!("../devices/mchose.toml")),
];

#[derive(Debug, Clone, Deserialize)]
pub struct DeviceSpec {
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
    pub vendor_id: u16,
    pub product_id: u16,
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
}

impl DeviceSpec {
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
        let mut by_id: HashMap<String, usize> = HashMap::new();
        let mut specs: Vec<DeviceSpec> = Vec::new();

        for (name, content) in BUILTIN_TOMLS {
            let parsed: DeviceFile =
                toml::from_str(content).map_err(|err| format!("built-in {name}: {err}"))?;
            merge_specs(&mut specs, &mut by_id, parsed.devices);
        }

        for path in external_catalog_paths() {
            if path.is_file() {
                if let Ok(content) = std::fs::read_to_string(&path) {
                    match toml::from_str::<DeviceFile>(&content) {
                        Ok(parsed) => merge_specs(&mut specs, &mut by_id, parsed.devices),
                        Err(err) => {
                            eprintln!("warning: ignoring invalid {}: {err}", path.display())
                        }
                    }
                }
            }
        }

        Ok(Self { specs })
    }

    #[cfg(test)]
    pub fn specs(&self) -> &[DeviceSpec] {
        &self.specs
    }

    pub fn match_interfaces(&self, interfaces: &[HidInterfaceInfo]) -> Vec<MatchedDevice> {
        let mut matched = Vec::new();
        for spec in &self.specs {
            if let Some(iface) = interfaces.iter().find(|item| spec.matches(item)) {
                matched.push(MatchedDevice {
                    spec: spec.clone(),
                    interface: iface.clone(),
                });
            }
        }
        matched
    }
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
        paths.push(Path::new(&appdata).join("hidbat").join("devices.toml"));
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
        let registry = DeviceRegistry::load_default().expect("builtin catalog must parse");
        assert!(registry.specs().len() >= 4);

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
        assert_eq!(merged[0].name, "My Basilisk");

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
        assert_eq!(matched[0].spec.id, "razer-basilisk-v3-pro-wireless");
        assert_eq!(matched[1].spec.id, "mchose-g87-v3-24g");
    }
}

use crate::i18n::LanguagePref;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DisplayMode {
    #[default]
    Capsule,
    #[serde(rename = "tray")]
    TrayIcon,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapsuleAnchor {
    #[default]
    TrayLeft,
    TaskbarLeft,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceSortOrder {
    #[default]
    Category,
    LowestBattery,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_poll_interval")]
    pub poll_interval_secs: u64,
    #[serde(default = "default_true")]
    pub low_battery_notify: bool,
    #[serde(default = "default_true")]
    pub pause_on_fullscreen: bool,
    #[serde(default = "default_true")]
    pub monitor_bluetooth: bool,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    #[serde(default)]
    pub display_mode: DisplayMode,
    #[serde(default)]
    pub capsule_anchor: CapsuleAnchor,
    #[serde(default)]
    pub sort_order: DeviceSortOrder,
    #[serde(default)]
    pub language: LanguagePref,
    #[serde(default = "default_low_threshold")]
    pub low_battery_threshold: u8,
    #[serde(default = "default_critical_threshold")]
    pub critical_battery_threshold: u8,
    #[serde(default = "default_sleep_hide_after")]
    pub sleep_hide_after_secs: u64,
}

fn default_poll_interval() -> u64 {
    300
}

fn default_true() -> bool {
    true
}

fn default_low_threshold() -> u8 {
    15
}

fn default_critical_threshold() -> u8 {
    10
}

fn default_sleep_hide_after() -> u64 {
    900
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            poll_interval_secs: default_poll_interval(),
            low_battery_notify: true,
            pause_on_fullscreen: true,
            monitor_bluetooth: true,
            auto_check_updates: true,
            display_mode: DisplayMode::Capsule,
            capsule_anchor: CapsuleAnchor::TrayLeft,
            sort_order: DeviceSortOrder::Category,
            language: LanguagePref::Auto,
            low_battery_threshold: default_low_threshold(),
            critical_battery_threshold: default_critical_threshold(),
            sleep_hide_after_secs: default_sleep_hide_after(),
        }
    }
}

impl AppConfig {
    pub fn config_path() -> Option<PathBuf> {
        let appdata = std::env::var("APPDATA").ok()?;
        Some(
            PathBuf::from(appdata)
                .join("wireless-battery-monitor")
                .join("config.toml"),
        )
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        let Ok(content) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        let mut cfg: Self = toml::from_str(&content).unwrap_or_default();
        cfg.poll_interval_secs = cfg.poll_interval_secs.clamp(15, 1800);
        cfg.low_battery_threshold = cfg.low_battery_threshold.clamp(5, 50);
        cfg.critical_battery_threshold = cfg
            .critical_battery_threshold
            .clamp(3, cfg.low_battery_threshold.saturating_sub(1).max(3));
        if cfg.sleep_hide_after_secs > 0 {
            cfg.sleep_hide_after_secs = cfg.sleep_hide_after_secs.clamp(60, 86_400);
        }
        cfg
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::config_path().ok_or_else(|| "APPDATA is not set".to_string())?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
        let content = toml::to_string_pretty(self).map_err(|err| err.to_string())?;
        std::fs::write(&path, content).map_err(|err| err.to_string())
    }
}

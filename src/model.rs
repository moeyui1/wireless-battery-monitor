use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceKind {
    Mouse,
    Keyboard,
    Headset,
    Gamepad,
    Other,
}

impl DeviceKind {
    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Mouse => "鼠标",
            Self::Keyboard => "键盘",
            Self::Headset => "耳机",
            Self::Gamepad => "手柄",
            Self::Other => "外设",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChargeState {
    Discharging,
    Charging,
    Full,
    Unknown,
}

impl ChargeState {
    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Discharging => "使用中",
            Self::Charging => "充电中",
            Self::Full => "已充满",
            Self::Unknown => "在线",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", content = "message", rename_all = "lowercase")]
pub enum ReadStatus {
    Online,
    Sleeping,
    Disconnected,
    Error(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatteryReading {
    pub percent: Option<u8>,
    pub charge: ChargeState,
    pub status: ReadStatus,
    pub detail: Option<String>,
}

impl BatteryReading {
    pub fn online(percent: u8, charge: ChargeState) -> Self {
        Self {
            percent: Some(percent.min(100)),
            charge,
            status: ReadStatus::Online,
            detail: None,
        }
    }

    pub fn sleeping(detail: impl Into<String>) -> Self {
        Self {
            percent: None,
            charge: ChargeState::Unknown,
            status: ReadStatus::Sleeping,
            detail: Some(detail.into()),
        }
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self {
            percent: None,
            charge: ChargeState::Unknown,
            status: ReadStatus::Error(message.into()),
            detail: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceSnapshot {
    pub id: String,
    pub name: String,
    pub kind: DeviceKind,
    pub vendor_id: u16,
    pub product_id: u16,
    pub protocol: String,
    pub reading: BatteryReading,
    pub updated_at: u64,
    pub last_good_percent: Option<u8>,
    pub last_good_at: Option<u64>,
}

impl DeviceSnapshot {
    pub fn display_percent(&self) -> Option<u8> {
        self.reading.percent.or(self.last_good_percent)
    }

    pub fn is_live(&self) -> bool {
        matches!(self.reading.status, ReadStatus::Online) && self.reading.percent.is_some()
    }

    pub fn status_text_zh(&self) -> String {
        match &self.reading.status {
            ReadStatus::Online => self.reading.charge.label_zh().to_string(),
            ReadStatus::Sleeping => match self.last_good_percent {
                Some(pct) => format!("休眠中 · 上次 {pct}%"),
                None => "休眠或关机".to_string(),
            },
            ReadStatus::Disconnected => "未连接".to_string(),
            ReadStatus::Error(err) => format!("读取失败: {err}"),
        }
    }
}

pub fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

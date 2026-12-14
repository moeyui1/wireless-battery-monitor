use crate::config::DeviceSortOrder;
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceKind {
    Mouse,
    Keyboard,
    Headset,
    Gamepad,
    Other,
}

impl DeviceKind {
    pub fn sort_rank(self) -> u8 {
        match self {
            Self::Mouse => 0,
            Self::Keyboard => 1,
            Self::Headset => 2,
            Self::Gamepad => 3,
            Self::Other => 4,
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
}

pub fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

pub fn sort_snapshots(snapshots: &mut [DeviceSnapshot], order: DeviceSortOrder) {
    snapshots.sort_by(|left, right| {
        let cat_cmp = left.kind.sort_rank().cmp(&right.kind.sort_rank());
        let name_cmp = left
            .name
            .to_ascii_lowercase()
            .cmp(&right.name.to_ascii_lowercase())
            .then_with(|| left.id.cmp(&right.id));
        match order {
            DeviceSortOrder::Category => cat_cmp.then(name_cmp),
            DeviceSortOrder::LowestBattery => {
                let left_key = battery_urgency_key(left);
                let right_key = battery_urgency_key(right);
                left_key.cmp(&right_key).then(cat_cmp).then(name_cmp)
            }
        }
    });
}

fn battery_urgency_key(snap: &DeviceSnapshot) -> (u8, u8) {
    match (snap.is_live(), snap.reading.percent, snap.reading.charge) {
        (true, Some(pct), ChargeState::Charging) => (1, pct),
        (true, Some(pct), _) => (0, pct),
        _ => (2, snap.last_good_percent.unwrap_or(255)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(
        id: &str,
        name: &str,
        kind: DeviceKind,
        pct: Option<u8>,
        charge: ChargeState,
    ) -> DeviceSnapshot {
        let reading = match pct {
            Some(val) => BatteryReading::online(val, charge),
            None => BatteryReading::sleeping("sleep"),
        };
        DeviceSnapshot {
            id: id.into(),
            name: name.into(),
            kind,
            vendor_id: 0,
            product_id: 0,
            protocol: "test".into(),
            reading,
            updated_at: 0,
            last_good_percent: pct,
            last_good_at: Some(0),
        }
    }

    #[test]
    fn sorts_by_category_mouse_keyboard_headset_gamepad() {
        let mut list = vec![
            snap(
                "gp",
                "Xbox",
                DeviceKind::Gamepad,
                Some(15),
                ChargeState::Discharging,
            ),
            snap(
                "kb",
                "G87",
                DeviceKind::Keyboard,
                Some(60),
                ChargeState::Discharging,
            ),
            snap(
                "ot",
                "Other",
                DeviceKind::Other,
                Some(5),
                ChargeState::Discharging,
            ),
            snap(
                "hs",
                "Enco",
                DeviceKind::Headset,
                Some(80),
                ChargeState::Discharging,
            ),
            snap(
                "ms",
                "Basilisk",
                DeviceKind::Mouse,
                Some(40),
                ChargeState::Discharging,
            ),
        ];
        sort_snapshots(&mut list, DeviceSortOrder::Category);
        let ids: Vec<&str> = list.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["ms", "kb", "hs", "gp", "ot"]);
    }

    #[test]
    fn sorts_by_lowest_battery_prioritizing_discharging_before_sleeping() {
        let mut list = vec![
            snap(
                "sleep",
                "Sleep Mouse",
                DeviceKind::Mouse,
                None,
                ChargeState::Unknown,
            ),
            snap(
                "kb",
                "G87",
                DeviceKind::Keyboard,
                Some(60),
                ChargeState::Discharging,
            ),
            snap(
                "chg",
                "Charging Headset",
                DeviceKind::Headset,
                Some(18),
                ChargeState::Charging,
            ),
            snap(
                "gp",
                "Xbox",
                DeviceKind::Gamepad,
                Some(18),
                ChargeState::Discharging,
            ),
            snap(
                "ms",
                "Basilisk",
                DeviceKind::Mouse,
                Some(40),
                ChargeState::Discharging,
            ),
        ];
        sort_snapshots(&mut list, DeviceSortOrder::LowestBattery);
        let ids: Vec<&str> = list.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, vec!["gp", "ms", "kb", "chg", "sleep"]);
    }
}

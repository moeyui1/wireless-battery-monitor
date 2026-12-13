use crate::bluetooth::read_connected_bluetooth_devices;
use crate::hid::win32::{enumerate_hid, DeviceMutexGuard, Win32HidTransport};
use crate::model::{now_epoch_secs, BatteryReading, ChargeState, DeviceSnapshot, ReadStatus};
use crate::protocols::driver_for;
use crate::registry::{DeviceRegistry, MatchedDevice};
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct AlertEvent {
    pub device_name: String,
    pub percent: u8,
    pub critical: bool,
}

pub struct MonitorEngine {
    registry: DeviceRegistry,
    cached_matches: Option<Vec<MatchedDevice>>,
    last_good: HashMap<String, (u8, u64)>,
    notified_tier: HashMap<String, u8>,
}

impl MonitorEngine {
    pub fn new(registry: DeviceRegistry) -> Self {
        Self {
            registry,
            cached_matches: None,
            last_good: HashMap::new(),
            notified_tier: HashMap::new(),
        }
    }

    pub fn set_registry(&mut self, registry: DeviceRegistry) {
        self.registry = registry;
        self.cached_matches = None;
    }

    pub fn poll_all(&mut self, debug: bool, include_bluetooth: bool) -> Vec<DeviceSnapshot> {
        self.poll_with_options(debug, true, include_bluetooth)
    }

    pub fn poll_with_options(
        &mut self,
        debug: bool,
        force_rescan: bool,
        include_bluetooth: bool,
    ) -> Vec<DeviceSnapshot> {
        let mut did_rescan = false;
        if force_rescan || self.cached_matches.as_ref().is_none_or(Vec::is_empty) {
            let interfaces = enumerate_hid();
            self.cached_matches = Some(self.registry.match_interfaces(&interfaces));
            did_rescan = true;
        }

        let matched = self.cached_matches.clone().unwrap_or_default();
        let now = now_epoch_secs();
        let mut snapshots = Vec::with_capacity(matched.len());
        let mut had_transport_open_error = false;

        for item in matched {
            let spec = &item.spec;
            let reading = match driver_for(&spec.protocol) {
                Some(driver) => {
                    let _guard =
                        match DeviceMutexGuard::acquire(spec.vendor_id, spec.product_id, 2000) {
                            Ok(guard) => guard,
                            Err(err) => {
                                snapshots.push(self.build_snapshot(
                                    spec,
                                    BatteryReading::error(err),
                                    now,
                                ));
                                continue;
                            }
                        };
                    match Win32HidTransport::open(&item.interface.path, driver.access_mode(spec)) {
                        Ok(mut transport) => driver.read_battery(&mut transport, spec, debug),
                        Err(err) => {
                            had_transport_open_error = true;
                            BatteryReading::error(err)
                        }
                    }
                }
                None => BatteryReading::error(format!("unknown protocol '{}'", spec.protocol)),
            };

            if matches!(reading.status, ReadStatus::Online) {
                if let Some(percent) = reading.percent {
                    self.last_good.insert(spec.id.clone(), (percent, now));
                }
            }

            snapshots.push(self.build_snapshot(spec, reading, now));
        }

        if had_transport_open_error && !did_rescan {
            self.cached_matches = None;
            return self.poll_with_options(debug, true, include_bluetooth);
        }

        if include_bluetooth {
            for bt_snap in read_connected_bluetooth_devices(debug) {
                if let Some(pct) = bt_snap.reading.percent {
                    self.last_good.insert(bt_snap.id.clone(), (pct, now));
                }
                snapshots.push(bt_snap);
            }
        }

        snapshots
    }

    fn build_snapshot(
        &self,
        spec: &crate::registry::DeviceSpec,
        reading: BatteryReading,
        now: u64,
    ) -> DeviceSnapshot {
        let (last_good_percent, last_good_at) = self
            .last_good
            .get(&spec.id)
            .map(|&(pct, ts)| (Some(pct), Some(ts)))
            .unwrap_or((None, None));

        DeviceSnapshot {
            id: spec.id.clone(),
            name: spec.name.clone(),
            kind: spec.kind,
            vendor_id: spec.vendor_id,
            product_id: spec.product_id,
            protocol: spec.protocol.clone(),
            reading,
            updated_at: now,
            last_good_percent,
            last_good_at,
        }
    }

    pub fn evaluate_alerts(
        &mut self,
        snapshots: &[DeviceSnapshot],
        low_threshold: u8,
        critical_threshold: u8,
    ) -> Vec<AlertEvent> {
        let mut events = Vec::new();
        for snap in snapshots {
            if !snap.is_live() {
                continue;
            }
            let Some(percent) = snap.reading.percent else {
                continue;
            };
            if matches!(
                snap.reading.charge,
                ChargeState::Charging | ChargeState::Full
            ) {
                self.notified_tier.remove(&snap.id);
                continue;
            }
            if percent > low_threshold.saturating_add(5) {
                self.notified_tier.remove(&snap.id);
                continue;
            }
            let prev_tier = self.notified_tier.get(&snap.id).copied().unwrap_or(0);
            if percent <= critical_threshold && prev_tier < 2 {
                self.notified_tier.insert(snap.id.clone(), 2);
                events.push(AlertEvent {
                    device_name: snap.name.clone(),
                    percent,
                    critical: true,
                });
            } else if percent <= low_threshold && prev_tier < 1 {
                self.notified_tier.insert(snap.id.clone(), 1);
                events.push(AlertEvent {
                    device_name: snap.name.clone(),
                    percent,
                    critical: false,
                });
            }
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::DeviceKind;

    fn make_snap(id: &str, percent: u8, charge: ChargeState) -> DeviceSnapshot {
        DeviceSnapshot {
            id: id.into(),
            name: "Demo Mouse".into(),
            kind: DeviceKind::Mouse,
            vendor_id: 0x1532,
            product_id: 0x00AB,
            protocol: "razer90".into(),
            reading: BatteryReading::online(percent, charge),
            updated_at: 100,
            last_good_percent: Some(percent),
            last_good_at: Some(100),
        }
    }

    #[test]
    fn low_battery_alerts_deduplicate_and_reset_on_charge() {
        let registry = DeviceRegistry::load_default().expect("registry");
        let mut engine = MonitorEngine::new(registry);

        assert!(engine
            .evaluate_alerts(&[make_snap("m1", 25, ChargeState::Discharging)], 20, 10)
            .is_empty());

        let first =
            engine.evaluate_alerts(&[make_snap("m1", 19, ChargeState::Discharging)], 20, 10);
        assert_eq!(first.len(), 1);
        assert!(!first[0].critical);

        // Same tier should not notify again
        assert!(engine
            .evaluate_alerts(&[make_snap("m1", 18, ChargeState::Discharging)], 20, 10)
            .is_empty());

        // Dropping into critical triggers critical alert once
        let crit = engine.evaluate_alerts(&[make_snap("m1", 9, ChargeState::Discharging)], 20, 10);
        assert_eq!(crit.len(), 1);
        assert!(crit[0].critical);
        assert!(engine
            .evaluate_alerts(&[make_snap("m1", 8, ChargeState::Discharging)], 20, 10)
            .is_empty());

        // Charging resets notification state
        assert!(engine
            .evaluate_alerts(&[make_snap("m1", 15, ChargeState::Charging)], 20, 10)
            .is_empty());
        let again =
            engine.evaluate_alerts(&[make_snap("m1", 19, ChargeState::Discharging)], 20, 10);
        assert_eq!(again.len(), 1);
    }
}

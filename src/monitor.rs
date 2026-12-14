use crate::bluetooth::read_connected_bluetooth_devices;
use crate::hid::win32::{enumerate_hid, DeviceMutexGuard, Win32HidTransport};
use crate::model::{now_epoch_secs, BatteryReading, ChargeState, DeviceSnapshot, ReadStatus};
use crate::protocols::driver_for;
use crate::registry::{DeviceRegistry, DeviceSpec, MatchedDevice};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone)]
pub struct AlertEvent {
    pub device_name: String,
    pub percent: u8,
    pub critical: bool,
}

#[derive(Debug, Clone, Copy)]
struct UnresponsiveState {
    since: u64,
    consecutive_polls: u32,
}

pub struct MonitorEngine {
    registry: DeviceRegistry,
    cached_matches: Option<Vec<MatchedDevice>>,
    last_good: HashMap<String, (u8, u64)>,
    unresponsive: HashMap<String, UnresponsiveState>,
    notified_tier: HashMap<String, u8>,
}

impl MonitorEngine {
    pub fn new(registry: DeviceRegistry) -> Self {
        Self {
            registry,
            cached_matches: None,
            last_good: HashMap::new(),
            unresponsive: HashMap::new(),
            notified_tier: HashMap::new(),
        }
    }

    pub fn set_registry(&mut self, registry: DeviceRegistry) {
        self.registry = registry;
        self.cached_matches = None;
    }

    pub fn poll_all(&mut self, debug: bool, include_bluetooth: bool) -> Vec<DeviceSnapshot> {
        self.poll_with_options(debug, true, include_bluetooth, 0)
    }

    pub fn poll_with_options(
        &mut self,
        debug: bool,
        force_rescan: bool,
        include_bluetooth: bool,
        sleep_hide_after_secs: u64,
    ) -> Vec<DeviceSnapshot> {
        let now = now_epoch_secs();
        let mut did_rescan = false;
        if force_rescan || self.cached_matches.as_ref().is_none_or(Vec::is_empty) {
            let interfaces = enumerate_hid();
            self.cached_matches = Some(self.registry.match_interfaces(&interfaces));
            did_rescan = true;
        }

        let matched = self.cached_matches.clone().unwrap_or_default();
        let mut raw_readings: Vec<(DeviceSpec, BatteryReading)> = Vec::with_capacity(matched.len());
        let mut had_transport_open_error = false;

        for item in matched {
            let spec = &item.spec;
            let reading = match driver_for(&spec.protocol) {
                Some(driver) => {
                    let _guard =
                        match DeviceMutexGuard::acquire(spec.vendor_id, spec.product_id, 2000) {
                            Ok(guard) => guard,
                            Err(err) => {
                                raw_readings.push((spec.clone(), BatteryReading::error(err)));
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

            raw_readings.push((spec.clone(), reading));
        }

        if had_transport_open_error && !did_rescan {
            self.cached_matches = None;
            return self.poll_with_options(debug, true, include_bluetooth, sleep_hide_after_secs);
        }

        let mut present_ids: HashSet<String> = HashSet::with_capacity(raw_readings.len());
        let mut snapshots = Vec::with_capacity(raw_readings.len());
        for (spec, reading) in raw_readings {
            present_ids.insert(spec.id.clone());
            if self.record_hid_reading(&spec.id, &reading, now, sleep_hide_after_secs) {
                snapshots.push(self.build_snapshot(&spec, reading, now));
            }
        }

        if include_bluetooth {
            for bt_snap in read_connected_bluetooth_devices(debug) {
                present_ids.insert(bt_snap.id.clone());
                self.unresponsive.remove(&bt_snap.id);
                if let Some(pct) = bt_snap.reading.percent {
                    self.last_good.insert(bt_snap.id.clone(), (pct, now));
                }
                snapshots.push(bt_snap);
            }
        }

        self.prune_absent_devices(&present_ids);
        snapshots
    }

    fn record_hid_reading(
        &mut self,
        device_id: &str,
        reading: &BatteryReading,
        now: u64,
        sleep_hide_after_secs: u64,
    ) -> bool {
        if matches!(reading.status, ReadStatus::Online) {
            if let Some(percent) = reading.percent {
                self.last_good.insert(device_id.to_string(), (percent, now));
                self.unresponsive.remove(device_id);
                return true;
            }
        }

        let fallback_since = self
            .last_good
            .get(device_id)
            .map(|&(_, last_ts)| last_ts)
            .unwrap_or(now);
        let entry = self
            .unresponsive
            .entry(device_id.to_string())
            .or_insert(UnresponsiveState {
                since: fallback_since,
                consecutive_polls: 0,
            });
        entry.consecutive_polls = entry.consecutive_polls.saturating_add(1);

        let should_hide = sleep_hide_after_secs > 0
            && entry.consecutive_polls >= 2
            && now.saturating_sub(entry.since) >= sleep_hide_after_secs;
        !should_hide
    }

    fn prune_absent_devices(&mut self, present_ids: &HashSet<String>) {
        self.last_good.retain(|id, _| present_ids.contains(id));
        self.unresponsive.retain(|id, _| present_ids.contains(id));
        self.notified_tier.retain(|id, _| present_ids.contains(id));
    }

    fn build_snapshot(
        &self,
        spec: &DeviceSpec,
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

    #[test]
    fn hides_sleeping_device_after_timeout_and_restores_on_wake() {
        let registry = DeviceRegistry::load_default().expect("registry");
        let mut engine = MonitorEngine::new(registry);
        let online = BatteryReading::online(85, ChargeState::Discharging);
        let sleeping = BatteryReading::sleeping("sleep");

        assert!(engine.record_hid_reading("kb1", &online, 1000, 900));
        assert!(engine.record_hid_reading("kb1", &sleeping, 1300, 900));
        assert!(engine.record_hid_reading("kb1", &sleeping, 1600, 900));
        assert!(!engine.record_hid_reading("kb1", &sleeping, 1900, 900));
        assert!(!engine.record_hid_reading("kb1", &sleeping, 2200, 900));

        let woke = BatteryReading::online(82, ChargeState::Discharging);
        assert!(engine.record_hid_reading("kb1", &woke, 2260, 900));
        assert_eq!(engine.last_good.get("kb1"), Some(&(82, 2260)));
        assert!(!engine.unresponsive.contains_key("kb1"));
    }

    #[test]
    fn requires_two_unresponsive_polls_before_hiding_after_resume() {
        let registry = DeviceRegistry::load_default().expect("registry");
        let mut engine = MonitorEngine::new(registry);
        let online = BatteryReading::online(70, ChargeState::Discharging);
        let sleeping = BatteryReading::sleeping("sleep");

        assert!(engine.record_hid_reading("m1", &online, 1000, 900));
        assert!(engine.record_hid_reading("m1", &sleeping, 8200, 900));
        assert!(!engine.record_hid_reading("m1", &sleeping, 8500, 900));
    }

    #[test]
    fn hides_initially_sleeping_device_after_timeout_and_respects_disabled_mode() {
        let registry = DeviceRegistry::load_default().expect("registry");
        let mut engine = MonitorEngine::new(registry);
        let sleeping = BatteryReading::sleeping("sleep");

        assert!(engine.record_hid_reading("kb_off", &sleeping, 1000, 900));
        assert!(engine.record_hid_reading("kb_off", &sleeping, 1300, 900));
        assert!(engine.record_hid_reading("kb_off", &sleeping, 1600, 900));
        assert!(!engine.record_hid_reading("kb_off", &sleeping, 1900, 900));

        assert!(engine.record_hid_reading("kb_keep", &sleeping, 1000, 0));
        assert!(engine.record_hid_reading("kb_keep", &sleeping, 5000, 0));
    }

    #[test]
    fn prunes_state_when_device_is_physically_removed() {
        let registry = DeviceRegistry::load_default().expect("registry");
        let mut engine = MonitorEngine::new(registry);
        let online = BatteryReading::online(12, ChargeState::Discharging);
        let sleeping = BatteryReading::sleeping("sleep");

        assert!(engine.record_hid_reading("dongle_a", &online, 1000, 900));
        assert!(engine.record_hid_reading("dongle_a", &sleeping, 1300, 900));
        let _ = engine.evaluate_alerts(
            &[make_snap("dongle_a", 12, ChargeState::Discharging)],
            15,
            10,
        );
        assert!(engine.last_good.contains_key("dongle_a"));
        assert!(engine.unresponsive.contains_key("dongle_a"));
        assert!(engine.notified_tier.contains_key("dongle_a"));

        let present = HashSet::from(["dongle_b".to_string()]);
        engine.prune_absent_devices(&present);
        assert!(!engine.last_good.contains_key("dongle_a"));
        assert!(!engine.unresponsive.contains_key("dongle_a"));
        assert!(!engine.notified_tier.contains_key("dongle_a"));
    }
}

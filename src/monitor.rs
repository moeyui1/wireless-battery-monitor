use crate::bluetooth::read_connected_bluetooth_devices;
use crate::hid::win32::{enumerate_hid, DeviceMutexGuard, Win32HidTransport};
use crate::hid::HidTransport;
use crate::model::{
    now_epoch_secs, BatteryReading, ChargeState, DeviceKind, DeviceSnapshot, ReadStatus,
};
use crate::protocols::{driver_for, PolledDevice};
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
    known_receiver_slots: HashMap<String, HashMap<String, DeviceSpec>>,
    last_good: HashMap<String, (u8, u64)>,
    unresponsive: HashMap<String, UnresponsiveState>,
    notified_tier: HashMap<String, u8>,
}

impl MonitorEngine {
    pub fn new(registry: DeviceRegistry) -> Self {
        Self {
            registry,
            cached_matches: None,
            known_receiver_slots: HashMap::new(),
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
        let mut batch_results: Vec<(String, bool, Vec<PolledDevice>)> =
            Vec::with_capacity(matched.len());
        let mut had_transport_open_error = false;

        for item in matched {
            let spec = &item.spec;
            let is_multi_slot = spec.params.contains_key("max_slots");
            let polled_list = match driver_for(&spec.protocol) {
                Some(driver) => {
                    let _guard =
                        match DeviceMutexGuard::acquire(spec.vendor_id, spec.product_id, 2000) {
                            Ok(guard) => guard,
                            Err(err) => {
                                if !is_multi_slot {
                                    batch_results.push((
                                        spec.id.clone(),
                                        false,
                                        vec![PolledDevice {
                                            spec: spec.clone(),
                                            reading: BatteryReading::error(err),
                                        }],
                                    ));
                                }
                                continue;
                            }
                        };
                    let mode = driver.access_mode(spec);
                    let aux_mode = driver.aux_access_mode(spec);
                    match Win32HidTransport::open(&item.interface.path, mode) {
                        Ok(mut transport) => {
                            let mut aux_transport = item
                                .aux_path
                                .as_deref()
                                .and_then(|path| Win32HidTransport::open(path, aux_mode).ok());
                            let aux_ref = aux_transport
                                .as_mut()
                                .map(|bus| bus as &mut dyn HidTransport);
                            driver.read_devices(&mut transport, aux_ref, spec, debug)
                        }
                        Err(err) => {
                            had_transport_open_error = true;
                            vec![PolledDevice {
                                spec: spec.clone(),
                                reading: BatteryReading::error(err),
                            }]
                        }
                    }
                }
                None => vec![PolledDevice {
                    spec: spec.clone(),
                    reading: BatteryReading::error(format!("unknown protocol '{}'", spec.protocol)),
                }],
            };

            batch_results.push((spec.id.clone(), is_multi_slot, polled_list));
        }

        if had_transport_open_error && !did_rescan {
            self.cached_matches = None;
            return self.poll_with_options(debug, true, include_bluetooth, sleep_hide_after_secs);
        }

        let raw_readings = self.reconcile_receiver_slots(batch_results);
        let merged_hid = merge_hid_readings(raw_readings);
        let mut bt_snapshots = if include_bluetooth {
            read_connected_bluetooth_devices(debug)
        } else {
            Vec::new()
        };
        self.apply_bluetooth_aliases(&mut bt_snapshots);

        let bt_live_by_id: HashMap<String, u8> = bt_snapshots
            .iter()
            .filter(|snap| snap.is_live())
            .map(|snap| (snap.id.clone(), reading_priority(&snap.reading)))
            .collect();
        let bt_live_keys: HashSet<(DeviceKind, String)> = bt_snapshots
            .iter()
            .filter(|snap| snap.is_live())
            .map(|snap| (snap.kind, normalize_device_name(&snap.name)))
            .collect();

        let mut present_ids: HashSet<String> =
            HashSet::with_capacity(merged_hid.len() + bt_snapshots.len());
        let mut snapshots = Vec::with_capacity(merged_hid.len() + bt_snapshots.len());
        let mut hid_won_bt_ids: HashSet<String> = HashSet::new();

        for (logical_id, spec, reading) in merged_hid {
            present_ids.insert(logical_id.clone());
            let is_live = matches!(reading.status, ReadStatus::Online) && reading.percent.is_some();
            if let Some(&bt_prio) = bt_live_by_id.get(&logical_id) {
                if reading_priority(&reading) > bt_prio {
                    hid_won_bt_ids.insert(logical_id.clone());
                } else {
                    self.unresponsive.remove(&logical_id);
                    continue;
                }
            }
            if !is_live && is_superseded_by_live_bluetooth(&spec, &bt_live_keys) {
                self.unresponsive.remove(&logical_id);
                continue;
            }
            if self.record_hid_reading(&logical_id, &reading, now, sleep_hide_after_secs) {
                snapshots.push(self.build_snapshot(&logical_id, &spec, reading, now));
            }
        }

        for bt_snap in bt_snapshots {
            present_ids.insert(bt_snap.id.clone());
            if hid_won_bt_ids.contains(&bt_snap.id) {
                continue;
            }
            self.unresponsive.remove(&bt_snap.id);
            if let Some(pct) = bt_snap.reading.percent {
                self.last_good.insert(bt_snap.id.clone(), (pct, now));
            }
            snapshots.push(bt_snap);
        }

        self.prune_absent_devices(&present_ids);
        snapshots
    }

    fn apply_bluetooth_aliases(&self, bt_snapshots: &mut [DeviceSnapshot]) {
        for snap in bt_snapshots.iter_mut() {
            if let Some(spec) = self
                .registry
                .find_bluetooth_alias(snap.vendor_id, snap.product_id)
            {
                snap.id = spec.logical_id().to_string();
                snap.name = spec.name.clone();
                snap.kind = spec.kind;
            }
        }
    }

    fn reconcile_receiver_slots(
        &mut self,
        batch_results: Vec<(String, bool, Vec<PolledDevice>)>,
    ) -> Vec<(DeviceSpec, BatteryReading)> {
        let mut raw_readings = Vec::with_capacity(batch_results.len());
        let mut present_receivers = HashSet::new();

        for (receiver_id, is_multi_slot, polled_list) in batch_results {
            if !is_multi_slot {
                for polled in polled_list {
                    raw_readings.push((polled.spec, polled.reading));
                }
                continue;
            }

            present_receivers.insert(receiver_id.clone());
            let known = self.known_receiver_slots.entry(receiver_id).or_default();
            let mut seen_ids = HashSet::with_capacity(polled_list.len());
            for polled in polled_list {
                let logical_id = polled.spec.logical_id().to_string();
                seen_ids.insert(logical_id.clone());
                known.insert(logical_id, polled.spec.clone());
                raw_readings.push((polled.spec, polled.reading));
            }
            for (logical_id, saved_spec) in known.iter() {
                if !seen_ids.contains(logical_id) {
                    raw_readings.push((
                        saved_spec.clone(),
                        BatteryReading::sleeping("设备休眠或未唤醒"),
                    ));
                }
            }
        }

        self.known_receiver_slots
            .retain(|receiver_id, _| present_receivers.contains(receiver_id));
        raw_readings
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
        logical_id: &str,
        spec: &DeviceSpec,
        reading: BatteryReading,
        now: u64,
    ) -> DeviceSnapshot {
        let (last_good_percent, last_good_at) = self
            .last_good
            .get(logical_id)
            .map(|&(pct, ts)| (Some(pct), Some(ts)))
            .unwrap_or((None, None));

        DeviceSnapshot {
            id: logical_id.to_string(),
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

fn reading_priority(reading: &BatteryReading) -> u8 {
    match (&reading.status, reading.percent, reading.charge) {
        (ReadStatus::Online, Some(_), ChargeState::Charging) => 6,
        (ReadStatus::Online, Some(_), ChargeState::Full) => 5,
        (ReadStatus::Online, Some(_), _) => 4,
        (ReadStatus::Online, None, _) => 3,
        (ReadStatus::Sleeping, _, _) => 2,
        (ReadStatus::Disconnected, _, _) => 1,
        (ReadStatus::Error(_), _, _) => 0,
    }
}

fn merge_hid_readings(
    raw_readings: Vec<(DeviceSpec, BatteryReading)>,
) -> Vec<(String, DeviceSpec, BatteryReading)> {
    let mut merged: Vec<(String, DeviceSpec, BatteryReading)> =
        Vec::with_capacity(raw_readings.len());
    let mut index_by_id: HashMap<String, usize> = HashMap::with_capacity(raw_readings.len());

    for (spec, reading) in raw_readings {
        let logical_id = spec.logical_id().to_string();
        if let Some(&slot) = index_by_id.get(&logical_id) {
            if reading_priority(&reading) > reading_priority(&merged[slot].2) {
                merged[slot].1 = spec;
                merged[slot].2 = reading;
            }
        } else {
            index_by_id.insert(logical_id.clone(), merged.len());
            merged.push((logical_id, spec, reading));
        }
    }

    merged
}

fn normalize_device_name(name: &str) -> String {
    name.trim().to_ascii_lowercase()
}

fn is_superseded_by_live_bluetooth(
    spec: &DeviceSpec,
    bt_live_keys: &HashSet<(DeviceKind, String)>,
) -> bool {
    bt_live_keys.contains(&(spec.kind, normalize_device_name(&spec.name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_spec(id: &str, group: Option<&str>, name: &str, pid: u16) -> DeviceSpec {
        DeviceSpec {
            id: id.into(),
            group: group.map(str::to_string),
            name: name.into(),
            kind: DeviceKind::Mouse,
            vendor_id: 0x1532,
            product_id: pid,
            bluetooth_vendor_id: None,
            bluetooth_pids: Vec::new(),
            product_contains: None,
            usage_page: Some(0x0001),
            usage: Some(0x0002),
            input_len: None,
            output_len: None,
            feature_len: Some(91),
            protocol: "razer90".into(),
            params: toml::Table::new(),
        }
    }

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

    #[test]
    fn merges_wired_charging_and_sleeping_wireless_into_one_device() {
        let wireless = make_spec(
            "razer-basilisk-v3-pro-wireless",
            Some("razer-basilisk-v3-pro"),
            "Razer Basilisk V3 Pro",
            0x00AB,
        );
        let wired = make_spec(
            "razer-basilisk-v3-pro-wired",
            Some("razer-basilisk-v3-pro"),
            "Razer Basilisk V3 Pro",
            0x00AA,
        );
        let merged = merge_hid_readings(vec![
            (wireless, BatteryReading::sleeping("sleep")),
            (wired, BatteryReading::online(16, ChargeState::Charging)),
        ]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].0, "razer-basilisk-v3-pro");
        assert_eq!(merged[0].1.product_id, 0x00AA);
        assert_eq!(merged[0].2.percent, Some(16));
        assert_eq!(merged[0].2.charge, ChargeState::Charging);
    }

    #[test]
    fn prefers_charging_transport_when_both_transports_report_online() {
        let wireless = make_spec(
            "razer-basilisk-v3-pro-wireless",
            Some("razer-basilisk-v3-pro"),
            "Razer Basilisk V3 Pro",
            0x00AB,
        );
        let wired = make_spec(
            "razer-basilisk-v3-pro-wired",
            Some("razer-basilisk-v3-pro"),
            "Razer Basilisk V3 Pro",
            0x00AA,
        );
        let merged = merge_hid_readings(vec![
            (
                wireless,
                BatteryReading::online(27, ChargeState::Discharging),
            ),
            (wired, BatteryReading::online(27, ChargeState::Charging)),
        ]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].1.product_id, 0x00AA);
        assert_eq!(merged[0].2.charge, ChargeState::Charging);
    }

    #[test]
    fn suppresses_sleeping_hid_duplicate_when_bluetooth_is_live() {
        let spec = make_spec(
            "razer-basilisk-v3-pro-wireless",
            Some("razer-basilisk-v3-pro"),
            "Razer Basilisk V3 Pro",
            0x00AB,
        );
        let bt_live = HashSet::from([(DeviceKind::Mouse, "razer basilisk v3 pro".to_string())]);
        assert!(is_superseded_by_live_bluetooth(&spec, &bt_live));
    }

    #[test]
    fn remembers_multi_slot_receiver_devices_while_sleeping_and_prunes_on_unplug() {
        let registry = DeviceRegistry::load_default().expect("registry");
        let mut engine = MonitorEngine::new(registry);
        let m590 = make_spec(
            "logitech-unifying-c52b:slot2",
            Some("logi-unit-11223344"),
            "Logitech M585/M590",
            0xC52B,
        );

        let first = engine.reconcile_receiver_slots(vec![(
            "logitech-unifying-c52b".into(),
            true,
            vec![PolledDevice {
                spec: m590.clone(),
                reading: BatteryReading::online(80, ChargeState::Discharging),
            }],
        )]);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].1.status, ReadStatus::Online);

        let asleep = engine.reconcile_receiver_slots(vec![(
            "logitech-unifying-c52b".into(),
            true,
            Vec::new(),
        )]);
        assert_eq!(asleep.len(), 1);
        assert_eq!(asleep[0].0.name, "Logitech M585/M590");
        assert_eq!(asleep[0].1.status, ReadStatus::Sleeping);

        let unplugged = engine.reconcile_receiver_slots(Vec::new());
        assert!(unplugged.is_empty());
        assert!(engine.known_receiver_slots.is_empty());
    }

    #[test]
    fn maps_redragon_g62_bluetooth_pid_to_shared_logical_group() {
        let registry = DeviceRegistry::load_default().expect("registry");
        let engine = MonitorEngine::new(registry);
        let mut bt = vec![DeviceSnapshot {
            id: "bt:9701017a".into(),
            name: "BT5.0 Mouse".into(),
            kind: DeviceKind::Mouse,
            vendor_id: 0x25A7,
            product_id: 0xFA6C,
            protocol: "bluetooth_pnp".into(),
            reading: BatteryReading::online(80, ChargeState::Unknown),
            updated_at: 200,
            last_good_percent: Some(80),
            last_good_at: Some(200),
        }];
        engine.apply_bluetooth_aliases(&mut bt);
        assert_eq!(bt[0].id, "redragon-g62");
        assert_eq!(bt[0].name, "Redragon G62");
        assert_eq!(bt[0].kind, DeviceKind::Mouse);
    }
}

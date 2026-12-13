pub mod generic_frame;
pub mod logitech_hidpp;
pub mod mchose_qhw;
pub mod razer90;

use crate::hid::{AccessMode, HidTransport};
use crate::model::BatteryReading;
use crate::registry::DeviceSpec;

pub trait ProtocolDriver: Send + Sync {
    fn name(&self) -> &'static str;
    fn access_mode(&self, spec: &DeviceSpec) -> AccessMode;
    fn validate_spec(&self, _spec: &DeviceSpec) -> Result<(), String> {
        Ok(())
    }
    fn read_battery(
        &self,
        transport: &mut dyn HidTransport,
        spec: &DeviceSpec,
        debug: bool,
    ) -> BatteryReading;
}

const ALL_DRIVERS: &[&'static dyn ProtocolDriver] = &[
    &razer90::Razer90Driver,
    &mchose_qhw::MchoseQhwDriver,
    &logitech_hidpp::LogitechHidppDriver,
    &generic_frame::GenericFrameDriver,
];

pub fn driver_for(protocol: &str) -> Option<&'static dyn ProtocolDriver> {
    ALL_DRIVERS
        .iter()
        .copied()
        .find(|driver| driver.name() == protocol)
}

pub fn format_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

pub mod generic_frame;
pub mod mchose_qhw;
pub mod razer90;

use crate::hid::{AccessMode, HidTransport};
use crate::model::BatteryReading;
use crate::registry::DeviceSpec;

pub trait ProtocolDriver: Send + Sync {
    fn name(&self) -> &'static str;
    fn access_mode(&self, spec: &DeviceSpec) -> AccessMode;
    fn read_battery(
        &self,
        transport: &mut dyn HidTransport,
        spec: &DeviceSpec,
        debug: bool,
    ) -> BatteryReading;
}

static RAZER90: razer90::Razer90Driver = razer90::Razer90Driver;
static MCHOSE_QHW: mchose_qhw::MchoseQhwDriver = mchose_qhw::MchoseQhwDriver;
static GENERIC_FRAME: generic_frame::GenericFrameDriver = generic_frame::GenericFrameDriver;

pub fn driver_for(protocol: &str) -> Option<&'static dyn ProtocolDriver> {
    match protocol {
        "razer90" => Some(&RAZER90),
        "mchose_qhw" => Some(&MCHOSE_QHW),
        "generic_frame" => Some(&GENERIC_FRAME),
        _ => None,
    }
}

pub fn format_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

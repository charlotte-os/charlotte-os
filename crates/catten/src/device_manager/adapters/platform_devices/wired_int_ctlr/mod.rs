#[cfg(target_arch = "x86_64")]
pub mod ioapic;

use crate::cpu::isa::lp::WiredIntCtlrId;
use crate::device_manager::adapters::platform_devices::PlatformDeviceCp;
use crate::device_manager::interrupt_routing;
pub enum Error {
    InvalidSource,
    InvalidTarget,
    IdOutOfRange,
    DoesNotApplyToThisController,
}

pub trait WiredIntCtlrCp: PlatformDeviceCp {
    fn id(&self) -> WiredIntCtlrId;
    fn num_sources(&self) -> u64;
    fn try_get_gsi_input(&self, gsi: u32) -> Option<u64>;
    fn set_entry(
        &mut self,
        source: interrupt_routing::WiredSource,
        target: interrupt_routing::InterruptTarget,
    ) -> Result<(), Error>;
    fn clear_entry(&mut self, source: interrupt_routing::WiredSource) -> Result<(), Error>;
}

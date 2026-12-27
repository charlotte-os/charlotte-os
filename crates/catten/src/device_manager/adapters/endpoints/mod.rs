pub mod ethernet;
pub mod input_ctlr;
pub mod persistent_storage;
pub mod uart;

use crate::device_manager::DeviceLocation;
use crate::device_manager::adapters::DeviceClassControlPlane;

pub trait EndpointControlPlane: DeviceClassControlPlane {
    fn get_location(&self) -> &DeviceLocation;
}

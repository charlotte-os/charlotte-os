use crate::device_manager::adapters::DeviceClassControlPlane;

pub mod iommu;
pub mod wired_int_ctlr;

pub trait PlatformDeviceCp: DeviceClassControlPlane {}

//! # Device Adapters
//!
//! Unlike older kernels that use traditional device drivers that take control of hardware devices
//! and provide access to them to both the kernel and userspace, Catten makes use a much lighter
//! abstraction called device adapters, which provide device class control planes that lightly
//! abstract over specific hardware devices while exposing a low level interface that the device
//! manager as a whole can use to control the hardware directly.
//!
//! The most notable differences between device adapters and traditional device drivers are:
//! - Device adapters do not take control or ownership of the hardware devices they abstract over.
//! - They act more like libraries that help the DM interface with specific devices.
//! - They do not manage the lifecycle of the hardware devices themselves.
//! - They do not manage any general system resources at all. That is left entirely to the DM and
//!   other kernel subsystems.
//! - Adapters do not project anything into the system namespace. That must be done by the DM when
//!   necessary.

use core::fmt::Debug;

use crate::power_management::PowerState;

pub mod busses;
pub mod endpoints;
pub mod platform_devices;

pub enum Error {
    DeviceNotRecognized,
    InitializationFailed,
    DeinitializationFailed,
    DeviceAlreadyBoundToDriver,
    TargetLpIdOutOfRange,
    NoInterruptTargetAvailable,
    InvalidInterruptSource,
}

/// The top level trait that all device class specific control planes must implement.
pub trait DeviceClassControlPlane: Debug {
    type Status: Debug;

    fn get_status(&self) -> Self::Status;
    fn transition_power_state(&mut self, state: PowerState) -> Result<(), Error>;
    fn initialize(&mut self) -> Result<(), Error>;
    fn deinitialize(&mut self) -> Result<(), Error>;
}

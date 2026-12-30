//! # The Device Manager
pub mod adapters;
pub mod hw_interface;
pub mod interrupt_routing;

#[cfg(feature = "acpi")]
use alloc::ffi::CString;
use alloc::sync::Arc;
use alloc::vec::Vec;

use ::spin::LazyLock;
use adapters::busses::*;

use crate::cpu::multiprocessor::spin;
use crate::device_manager::adapters::busses::ps2::i8042::I8042;
use crate::device_manager::adapters::platform_devices::wired_int_ctlr::ioapic::IoapicControlPlane;

/// Contains the kernel abstracted Device Class Control Plane (DCCP) interfaces most of which are
/// trait objects. These DCCPs are the means by which both kernel subsystems outside the DM and
/// userspace applications interact with the underlying hardware. In the Catten Kernel driver model,
/// drivers are built to facilitate interaction with the underlying hardware through these DCCPs.
/// DCCPs should generalize exact device model specific hardware interfaces while still allowing
/// their users to have fine-grained control over the underlying hardware to the fullest extent
/// possible. The marker trait `DeviceClassControlPlane` should be used as a trait
/// bound on all device class specific DCCP traits and the few concrete (single implementation)
/// DCCPs.

pub static DEVICE_CONTROL_PLANE_TABLE: LazyLock<DeviceControlPlaneTable> =
    LazyLock::new(DeviceControlPlaneTable::new);

pub type WiredIntCtlrCpImpl = cfg_select! {
    target_arch = "x86_64" => IoapicControlPlane,
};
pub struct DeviceControlPlaneTable {
    pub wired_int_ctlrs: Vec<Arc<spin::mutex::Mutex<WiredIntCtlrCpImpl>>>,
    pub pcie_root_complex: Vec<Arc<spin::mutex::Mutex<pci_express::topology::PcieSegmentGroup>>>,
    // pub uart: Vec<Ns16x50>,
    #[cfg(target_arch = "x86_64")]
    /* The PS/2 Host Controller Interface (HCI). The only one still in common use is the i8042 interface
    emulated by laptop embedded controllers and sometimes by desktop firmware on x86_64 systems.
    This kernel supports at most one instance of such an interface exclusively to support built in laptop keyboards with no other access mechanism. */
    pub ps2_hci: Arc<spin::mutex::Mutex<Option<I8042>>>,
}

impl DeviceControlPlaneTable {
    pub fn new() -> Self {
        Self {
            wired_int_ctlrs: Vec::new(),
            pcie_root_complex: Vec::new(),
            ps2_hci: Arc::new(spin::mutex::Mutex::new(None)),
        }
    }
}

unsafe impl Sync for DeviceControlPlaneTable {}

pub enum DeviceLocation {
    #[cfg(feature = "acpi")]
    AcpiNamespace(CString),
    #[cfg(feature = "devicetree")]
    Devicetree(DevicetreePath),
    Pcie(pci_express::topology::PcieLocation),
    // Usb(usb::UsbAddress),
    // I2c(i2c::I2cAddress),
    // Spi(spi::SpiAddress),
}

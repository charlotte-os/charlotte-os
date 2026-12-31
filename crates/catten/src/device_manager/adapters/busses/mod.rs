pub mod acpi_ns;
pub mod i2c;
pub mod pci_express;
pub mod ps2;
pub mod smbus;
pub mod spi;
pub mod usb;

/// Marker trait for bus control planes.
pub trait BusControlPlane {}

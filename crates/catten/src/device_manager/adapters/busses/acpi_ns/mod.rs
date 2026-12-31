//! The ACPI Namespace pseudo-bus driver
//!
//! This driver provides a bus like interface for enumerating devices from the ACPI namespace.
//! It also provides abstractions for calling control methods on those devices.

pub type AcpiHid = [u8; 8];
pub type AcpiCid = [u8; 8];
pub fn enumerate_acpi_namespace() {}

//! # Intel 8042 Compatible PS/2 Controller Driver

use alloc::vec::Vec;

use crate::cpu::isa::interface::interrupts::DynIhMapIfce;
use crate::cpu::isa::interrupts::dynamic::DYN_IH_MAP;
use crate::cpu::isa::io::IoPortAddr;
use crate::cpu::isa::lp::IntSrcDscr;
use crate::device_manager::adapters::DeviceClassControlPlane;
use crate::device_manager::adapters::Error::{InvalidInterruptSource, NoInterruptTargetAvailable};
use crate::device_manager::adapters::busses::BusControlPlane;
use crate::device_manager::adapters::busses::ps2::Ps2CtlrCp;
use crate::device_manager::interrupt_routing::InterruptSource;
use crate::log::logln;

#[repr(u8)]
enum Command {
    DisablePort1 = 0xad,
    DisablePort2 = 0xa7,
    ReadControllerConfig = 0x20,
    WriteControllerConfig = 0x60,
    ControllerSelfTest = 0xaa,
    EnablePort1 = 0xae,
    EnablePort2 = 0xa8,
    WriteNextByteToC1InputBuffer = 0xd1,
    WriteNextByteToC2InputBuffer = 0xd4,
}

struct StatusByte(u8);

impl StatusByte {
    fn output_buffer_full(&self) -> bool {
        self.0 & 1 != 0
    }

    fn input_buffer_full(&self) -> bool {
        self.0 & 2 != 0
    }

    fn system_flag_set(&self) -> bool {
        self.0 & 4 != 0
    }

    fn keyboard_locked(&self) -> bool {
        self.0 & 0x10 != 0
    }

    fn aux_output_buffer_full(&self) -> bool {
        self.0 & 0x20 != 0
    }

    fn timeout_error(&self) -> bool {
        self.0 & 0x40 != 0
    }

    fn parity_error(&self) -> bool {
        self.0 & 0x80 != 0
    }
}

const CB_PORT1_INTERRUPT_ENABLED: u8 = 1 << 0;
const CB_PORT2_INTERRUPT_ENABLED: u8 = 1 << 1;
const CB_SYSTEM_FLAG: u8 = 1 << 2;
const CB_PORT1_CLOCK_DISABLED: u8 = 1 << 4;
const CB_PORT2_CLOCK_DISABLED: u8 = 1 << 5;
const CB_PORT1_TRANSLATION_ENABLED: u8 = 1 << 6;
const CB_STANDARD: u8 = (1 << 6) - 1;
const CB_C1_ONLY: u8 = CB_STANDARD & !(CB_PORT2_INTERRUPT_ENABLED | CB_PORT2_CLOCK_DISABLED);

type ConfigByte = u8;

#[derive(Debug)]
/// Intel 8042 Compatible PS/2 Controller Control Plane
pub struct I8042 {
    data_port: IoPortAddr,
    cmd_status_port: IoPortAddr,
}

impl I8042 {
    pub fn new(data_port: IoPortAddr, cmd_status_port: IoPortAddr) -> Self {
        Self {
            data_port,
            cmd_status_port,
        }
    }

    fn send_command(&self, command: Command) {
        unsafe {
            self.cmd_status_port.out8(command as u8);
        }
    }

    fn read_status(&self) -> StatusByte {
        let status = unsafe { self.cmd_status_port.in8() };
        StatusByte(status)
    }

    fn await_output_buffer_full(&self) {
        logln!("[i8042] Waiting for data in the output buffer");
        while !self.read_status().output_buffer_full() {}
    }

    fn read_data(&self) -> u8 {
        self.await_output_buffer_full();
        unsafe { self.data_port.in8() }
    }

    fn await_input_buffer_empty(&self) {
        logln!("[i8042] Waiting for input buffer to become available");
        while self.read_status().input_buffer_full() {}
    }

    fn write_data(&self, data: u8) {
        self.await_input_buffer_empty();
        unsafe { self.data_port.out8(data) };
    }

    fn read_controller_config_byte(&self) -> ConfigByte {
        self.send_command(Command::ReadControllerConfig);
        self.read_data()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct I8042Status {
    pub output_buffer_full: bool,
    pub input_buffer_empty: bool,
    pub channel1_device_present: bool,
    pub channel1_device_enabled: bool,
    pub channel2_device_present: bool,
    pub channel2_device_enabled: bool,
}

impl DeviceClassControlPlane for I8042 {
    type Status = I8042Status;

    fn get_status(&self) -> Self::Status {
        todo!()
    }

    fn initialize(&mut self) -> Result<(), crate::device_manager::adapters::Error> {
        // Disable both PS/2 ports to prevent any input during initialization
        self.send_command(Command::DisablePort1);
        self.send_command(Command::DisablePort2);

        // Clear the device output buffer by reading any pending data
        while self.read_status().0 & 1 != 0 {
            self.read_data();
        }

        // Read the current controller configuration
        let mut config = self.read_controller_config_byte();

        // Disable port interrupts
        config &= !CB_PORT1_INTERRUPT_ENABLED;
        config &= !CB_PORT2_INTERRUPT_ENABLED;
        // Enable port clocks
        config &= !CB_PORT1_CLOCK_DISABLED;
        config &= !CB_PORT2_CLOCK_DISABLED;
        // Disable port translation
        config &= !CB_PORT1_TRANSLATION_ENABLED;

        // Write the updated configuration back to the controller
        self.send_command(Command::WriteControllerConfig);
        self.write_data(config);

        // Perform controller self-test
        self.send_command(Command::ControllerSelfTest);
        let test_result = self.read_data();
        if test_result != 0x55 {
            logln!(
                "[i8042] Controller self-test for controller located at ports 0x{:x}:0x{:x} \
                 failed with code: {:x}",
                self.data_port,
                self.cmd_status_port,
                test_result
            );
            Err(crate::device_manager::adapters::Error::InitializationFailed)
        } else {
            logln!(
                "[i8042] Controller self-test for controller located at ports 0x{:x}:0x{:x} \
                 succeeded",
                self.data_port,
                self.cmd_status_port
            );
            // Assume IRQ1 for port 1
            let int_tgt =
                DYN_IH_MAP.write().find_available_target().ok_or(NoInterruptTargetAvailable)?;
            DYN_IH_MAP
                .write()
                .set_dyn_ih(int_tgt.lp_id, int_tgt.discriminator, i8042_ih)
                .expect("Failed to set dynamic interrupt handler");
            let int_src = InterruptSource::from_legacy_irq(1).ok_or(InvalidInterruptSource)?;
            int_src
                .register_target(int_tgt)
                .expect("Failed to register target with interrupt source.");
            self.await_input_buffer_empty();
            self.send_command(Command::WriteControllerConfig);
            self.write_data(CB_C1_ONLY);
            self.send_command(Command::EnablePort1);
            Ok(())
        }
    }

    fn deinitialize(&mut self) -> Result<(), crate::device_manager::adapters::Error> {
        // Disable both PS/2 ports
        self.send_command(Command::DisablePort1);
        self.send_command(Command::DisablePort2);
        // Disable everything else
        while self.read_status().0 & 1 != 0 {
            self.read_data();
        }
        let mut config_byte = self.read_controller_config_byte();
        config_byte &= !CB_PORT1_INTERRUPT_ENABLED;
        config_byte &= !CB_PORT2_INTERRUPT_ENABLED;
        config_byte |= CB_PORT1_CLOCK_DISABLED;
        config_byte |= CB_PORT2_CLOCK_DISABLED;
        config_byte &= !CB_PORT1_TRANSLATION_ENABLED;
        self.await_input_buffer_empty();
        self.send_command(Command::WriteControllerConfig);
        self.write_data(config_byte);

        Ok(())
    }

    fn transition_power_state(
        &mut self,
        state: crate::power_management::PowerState,
    ) -> Result<(), crate::device_manager::adapters::Error> {
        todo!()
    }
}

impl BusControlPlane for I8042 {}

impl Ps2CtlrCp for I8042 {
    fn readb_c1(&self) -> u8 {
        self.await_output_buffer_full();
        self.read_data()
    }

    fn writeb_c1(&self, value: u8) {
        self.send_command(Command::WriteNextByteToC1InputBuffer);
        self.write_data(value);
    }

    fn readb_c2(&self) -> u8 {
        self.await_output_buffer_full();
        self.read_data()
    }

    fn writeb_c2(&self, value: u8) {
        self.send_command(Command::WriteNextByteToC2InputBuffer);
        self.write_data(value);
    }
}

pub extern "C" fn i8042_ih(vector: IntSrcDscr) {}

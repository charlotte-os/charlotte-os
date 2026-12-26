//! # Intel 8042 Compatible PS/2 Controller Driver

use core::ffi::c_int;

use crate::cpu::isa::io::IoPortAddr;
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
}

struct Status(u8);

impl Status {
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

type ConfigByte = u8;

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
        .initialize()
    }

    fn send_command(&self, command: Command) {
        unsafe {
            self.cmd_status_port.out8(command as u8);
        }
    }

    fn read_status(&self) -> Status {
        let status = unsafe { self.cmd_status_port.in8() };
        Status(status)
    }

    fn await_output_buffer_full(&self) {
        while !self.read_status().output_buffer_full() {}
    }

    fn read_data(&self) -> u8 {
        self.await_output_buffer_full();
        unsafe { self.data_port.in8() }
    }

    fn await_input_buffer_empty(&self) {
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

    pub fn initialize(self) -> Self {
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
        } else {
            logln!(
                "[i8042] Controller self-test for controller located at ports 0x{:x}:0x{:x} \
                 succeeded",
                self.data_port,
                self.cmd_status_port
            );
        }
        self
    }
}

struct Driver {
    ns_path: String,
    devices: Vec<I8042>,
}

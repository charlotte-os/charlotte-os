mod irte;

use core::ptr::NonNull;

use hashbrown::HashMap;
use spin::LazyLock;

use crate::cpu::isa::interface::memory::address::VirtualAddressIfce;
use crate::cpu::isa::interrupts::LocalIntCtlr;
use crate::cpu::multiprocessor::spin::mutex::Mutex;
use crate::cpu::multiprocessor::spin::rwlock::RwLock;
use crate::device_manager::adapters::DeviceClassControlPlane;
use crate::device_manager::adapters::platform_devices::PlatformDeviceCp;
use crate::device_manager::adapters::platform_devices::wired_int_ctlr::Error::InvalidTarget;
use crate::device_manager::adapters::platform_devices::wired_int_ctlr::WiredIntCtlrCp;
use crate::environment::acpi::sdt::madt::interface::enumerate_ioapics;
use crate::klib::bitwise::read_subfield;
use crate::memory::VirtualAddress;

pub static IOAPIC_LIST: LazyLock<RwLock<HashMap<IoapicId, Mutex<IoapicControlPlane>>>> =
    LazyLock::new(|| RwLock::new(unsafe { enumerate_ioapics() }));

pub type IoapicId = u8;

#[derive(Debug)]
pub struct IoapicControlPlane {
    id: IoapicId,
    base: VirtualAddress,
    version: u8,
    acpi_gsi_base: u32,
    num_redirection_entries: u16,
}

impl IoapicControlPlane {
    const IRT_BASE_OFFSET: u32 = 0x10;

    /// Create a new IOAPIC descriptor from the given base address.
    ///
    /// # Safety
    ///
    /// The caller must ensure that the base address is valid and points to a properly mapped IOAPIC
    /// MMIO region.
    pub unsafe fn new(base: VirtualAddress, acpi_gsi_base: u32) -> Self {
        // save the MMIO addresses
        let io_reg_sel_addr = base.clone().into_mut::<u32>();
        let io_reg_win_addr = (base + 0x10usize).into_mut::<u32>();

        const IOAPIC_ID_OFFSET: u32 = 0x00;
        const IOAPIC_ID_SHIFT: u8 = 24;
        let id = unsafe {
            io_reg_sel_addr.write_volatile(IOAPIC_ID_OFFSET);
            (io_reg_win_addr.read_volatile() >> IOAPIC_ID_SHIFT) as IoapicId
        };
        // read the version register
        let version_reg = unsafe {
            io_reg_sel_addr.write_volatile(0x01);
            io_reg_win_addr.read_volatile()
        };
        // extract the version and number of redirection entries from the version register
        // value and construct the descriptor
        const IOAPIC_VERSION_MASK: u32 = 0xff;
        const IOAPIC_REDIRECTION_ENTRY_MAX_MASK: u32 = 0xff;
        const IOAPIC_REDIRECTION_ENTRY_MAX_SHIFT: u8 = 16;
        let mut descriptor = Self {
            id,
            base,
            acpi_gsi_base,
            version: (version_reg & IOAPIC_VERSION_MASK) as u8,
            num_redirection_entries: (read_subfield(
                version_reg,
                IOAPIC_REDIRECTION_ENTRY_MAX_SHIFT,
                IOAPIC_REDIRECTION_ENTRY_MAX_MASK,
            ) + 1) as u16,
        };
        descriptor
    }

    /// Get the MMIO addresses for the IOAPIC registers.
    fn get_mmio(&self) -> (NonNull<u32>, NonNull<u32>) {
        unsafe {
            let io_reg_sel_addr = NonNull::new_unchecked(self.base.clone().into_mut::<u32>());
            let io_reg_win_addr =
                NonNull::new_unchecked((self.base.clone() + 16usize).into_mut::<u32>());
            (io_reg_sel_addr, io_reg_win_addr)
        }
    }

    /// Write a 32-bit value to the specified IOAPIC register.
    fn write_reg32(&mut self, offset: u32, value: u32) {
        let (io_reg_sel_addr, io_reg_win_addr) = self.get_mmio();
        unsafe {
            io_reg_sel_addr.write_volatile(offset);
            io_reg_win_addr.write_volatile(value);
        }
    }

    /// Read a 32-bit value from the specified IOAPIC register.
    fn read_reg32(&mut self, offset: u32) -> u32 {
        let (io_reg_sel_addr, io_reg_win_addr) = self.get_mmio();
        unsafe {
            io_reg_sel_addr.write_volatile(offset);
            io_reg_win_addr.read_volatile()
        }
    }

    // /// Signal End Of Interrupt (EOI) to the IOAPIC
    // fn signal_eoi(&mut self, vector: u8) {
    //     const IOXAPIC_THRESHOLD_VERSION: u8 = 0x20;
    //     if self.version >= IOXAPIC_THRESHOLD_VERSION {
    //         let ioapic_eoi_reg_ptr = (self.base + 0x40usize).into_mut::<u32>();
    //         unsafe {
    //             ioapic_eoi_reg_ptr.write_volatile(vector as u32);
    //         }
    //     } else {
    //         todo!("Use the trick Linux uses for signaling EOI on older IOAPIC versions")
    //     }
    // }

    pub fn set_irte(&mut self, index: u8, irte: irte::Irte) {
        let low_offset = Self::IRT_BASE_OFFSET + (index as u32) * 2;
        let high_offset = low_offset + 1;
        let (reg_low, reg_high) = irte.get_reg_vals();
        // Disable delivery before changing the destination, then publish the final low word.
        let previous_low = self.read_reg32(low_offset);
        self.write_reg32(low_offset, previous_low | (1 << 16));
        self.write_reg32(high_offset, reg_high);
        self.write_reg32(low_offset, reg_low);
    }

    pub fn get_irte(&mut self, index: u8) -> irte::Irte {
        let low_offset = Self::IRT_BASE_OFFSET + (index as u32) * 2;
        let high_offset = low_offset + 1;
        let reg_low = self.read_reg32(low_offset);
        let reg_high = self.read_reg32(high_offset);
        irte::Irte::from_reg_vals(reg_low, reg_high)
    }
}

impl DeviceClassControlPlane for IoapicControlPlane {
    type Status = ();

    fn initialize(&mut self) -> Result<(), crate::device_manager::adapters::Error> {
        for i in 0..self.num_redirection_entries {
            self.set_irte(i as u8, irte::Irte::default());
        }
        Ok(())
    }

    fn deinitialize(&mut self) -> Result<(), crate::device_manager::adapters::Error> {
        for i in 0..self.num_redirection_entries {
            self.set_irte(i as u8, irte::Irte::default());
        }
        Ok(())
    }

    fn get_status(&self) -> Self::Status {
        todo!()
    }

    fn transition_power_state(
        &mut self,
        _: crate::power_management::PowerState,
    ) -> Result<(), crate::device_manager::adapters::Error> {
        // Nothing needs to be done to the IOAPIC for power state transitions
        Ok(())
    }
}

impl PlatformDeviceCp for IoapicControlPlane {}

impl WiredIntCtlrCp for IoapicControlPlane {
    fn id(&self) -> crate::cpu::isa::lp::WiredIntCtlrId {
        self.id
    }

    fn num_sources(&self) -> u64 {
        self.num_redirection_entries as u64
    }

    fn set_entry(
        &mut self,
        source: crate::device_manager::interrupt_routing::WiredSource,
        target: crate::device_manager::interrupt_routing::InterruptTarget,
    ) -> Result<(), super::Error> {
        let index = source.source_num;
        let destination = LocalIntCtlr::physical_id(target.lp_id).ok_or(InvalidTarget)?;
        // The physical destination is eight bits wide and 0xff is broadcast.
        if destination >= 0xff {
            return Err(super::Error::IdOutOfRange);
        }
        let irte = irte::Irte::new(
            target.discriminator,
            destination as u8,
            !source.active_polarity,
            source.latched,
            false,
        );
        self.set_irte(index, irte);
        Ok(())
    }

    fn clear_entry(
        &mut self,
        source: crate::device_manager::interrupt_routing::WiredSource,
    ) -> Result<(), super::Error> {
        if source.wired_ic_id != self.id() {
            Err(super::Error::DoesNotApplyToThisController)
        } else {
            let index = source.source_num;
            self.set_irte(index, irte::Irte::default());
            Ok(())
        }
    }

    fn try_get_gsi_input(&self, gsi: u32) -> Option<u64> {
        if gsi >= self.acpi_gsi_base
            && gsi < self.acpi_gsi_base + self.num_redirection_entries as u32
        {
            Some((gsi - self.acpi_gsi_base) as u64)
        } else {
            None
        }
    }
}

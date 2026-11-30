use spin::LazyLock;

use crate::cpu::isa::interface::interrupts::ExtIntCtlrIfce;
use crate::device_management::drivers::platform_devices::wired_int_ctlr::ioapic::IOAPIC_LIST;
use crate::device_management::interrupt_routing::WiredSource;
use crate::environment::acpi::sdt::madt::interface::{IrqGsiMapping, create_irq_gsi_mapping_table};

pub const LEGACY_IRQ_COUNT: usize = 16;

static LEGACY_IRQ_TO_GSI_MAPPING: LazyLock<[IrqGsiMapping; LEGACY_IRQ_COUNT]> =
    LazyLock::new(create_irq_gsi_mapping_table);

fn legacy_irq_to_wired_source(legacy_irq: u8) -> Option<WiredSource> {
    let gsi_num: u32;
    let polarity: bool;
    let latched: bool;
    if let Some(mapping) = LEGACY_IRQ_TO_GSI_MAPPING.get(legacy_irq as usize) {
        gsi_num = mapping.gsi;
        polarity = mapping.polarity;
        latched = mapping.latched;
    } else {
        gsi_num = legacy_irq as u32;
        polarity = false;
        latched = false;
    };
    for (ioapic_id, ioapic) in IOAPIC_LIST.read().iter() {
        if let Some(source_num) = ioapic.lock().try_get_gsi_input(gsi_num) {
            return Some(WiredSource {
                wired_ic_id: *ioapic_id,
                source_num,
                polarity,
                latched,
            });
        }
    }
    None
}

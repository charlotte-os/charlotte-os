use spin::LazyLock;

use crate::device_manager::adapters::platform_devices::wired_int_ctlr::WiredIntCtlrCp;
use crate::device_manager::adapters::platform_devices::wired_int_ctlr::ioapic::IOAPIC_LIST;
use crate::device_manager::interrupt_routing::WiredSource;
use crate::environment::acpi::sdt::madt::interface::{IrqGsiMapping, create_irq_gsi_mapping_table};

pub const LEGACY_IRQ_COUNT: usize = 16;

static LEGACY_IRQ_TO_GSI_MAPPING: LazyLock<[IrqGsiMapping; LEGACY_IRQ_COUNT]> =
    LazyLock::new(create_irq_gsi_mapping_table);

pub(super) fn legacy_irq_to_wired_source(legacy_irq: u8) -> Option<WiredSource> {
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
    for ioapic in IOAPIC_LIST.read().values() {
        let ioapic = ioapic.lock();
        if let Some(source_num) = ioapic.try_get_gsi_input(gsi_num) {
            return Some(WiredSource {
                wired_ic_id: ioapic.id(),
                source_num: source_num.try_into().ok()?,
                active_polarity: polarity,
                latched,
            });
        }
    }
    None
}

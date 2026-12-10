core::arch::global_asm!(include_str!("../../../common/macros.inc.asm"), include_str!("ipis.asm"));
use crate::cpu::multiprocessor::ipi;

unsafe extern "custom" {
    pub fn isr_ipi_doorbell();
}

#[unsafe(no_mangle)]
pub extern "C" fn ih_ipi_doorbell() {
    while let Some(ipi_rpc) = ipi::pop_local() {
        ipi_rpc.process();
    }
}

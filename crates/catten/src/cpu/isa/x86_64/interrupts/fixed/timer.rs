use crate::cpu::isa::lp::ops::get_local_data;

unsafe extern "custom" {
    pub unsafe fn isr_lapic_timer();
}
core::arch::global_asm!(include_str!("../../common/macros.inc.asm"), include_str!("timer.asm"));

#[unsafe(no_mangle)]
pub extern "C" fn process_events() {
    get_local_data().timer_queue.lock().process_events()
}

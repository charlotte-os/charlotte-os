use crate::cpu::isa::interface::timers::LpTimerIfce;
use crate::cpu::isa::timers::LpTimer;
use crate::cpu::scheduler::system_scheduler;
mod pcie;
pub use pcie::*;

use crate::cpu::isa::constants::msrs::TSC_AUX;
use crate::cpu::isa::interface::interrupts::LocalIntCtlrIfce;
use crate::cpu::isa::interrupts::lapic::Lapic;
use crate::cpu::multiprocessor::local::LpLocalData;

pub unsafe fn set_local_data(addr: &LpLocalData) {
    unsafe {
        core::arch::asm! {
            "wrgsbase {}",
            in(reg) addr
        }
    }
}

pub fn get_local_data() -> &'static LpLocalData {
    let ptr: *const LpLocalData;
    unsafe {
        core::arch::asm! {
            "rdgsbase {}",
            out(reg) ptr
        }
    }
    unsafe { ptr.as_ref() }.unwrap()
}

pub fn init_lp_state() {
    unsafe {
        core::arch::asm! {
            "mov rax, cr4",
            "or rax, 1<<16", // Set the bit to enable FSGSBASE instructions
            "mov cr4, rax",
            out("rax") _,
        }
    }
}

#[rustfmt::skip]
#[macro_export]
macro_rules! await_interrupt {
    () => {{
        crate::cpu::isa::lp::ops::get_local_data().lp.lock().is_idle = true;
        loop {
            unsafe {
                core::arch::asm!(
                    "sti",
                    "hlt", 
                    options(nomem, nostack, preserves_flags)
                );
            }
        }
    }};
}
#[rustfmt::skip]
pub use await_interrupt;

#[inline(always)]
pub fn get_int_state() -> bool {
    let rflags: u64;
    unsafe {
        core::arch::asm!(
            "pushfq",
            "pop {}",
            out(reg) rflags,
            options(nomem, nostack, preserves_flags)
        );
    }
    rflags & (1 << rflags::INTERRUPT_FLAG_SHIFT) != 0
}

#[rustfmt::skip]
#[macro_export]
macro_rules! mask_interrupts {
    () => {
        unsafe {
            core::arch::asm!("cli", options(nomem, nostack));
        }
    };
}
#[rustfmt::skip]
pub use mask_interrupts;

#[rustfmt::skip]
#[macro_export]
macro_rules! unmask_interrupts {
    () => {
        unsafe {
            core::arch::asm!("sti", options(nomem, nostack));
        }
    };
}
#[rustfmt::skip]
pub use unmask_interrupts;

#[inline(always)]
pub fn get_lic_id() -> u32 {
    Lapic::get_lic_id()
}

use core::arch::{asm, naked_asm};

use super::LpId;
use crate::cpu::isa::constants::*;

#[inline(always)]
pub fn store_lp_id(id: LpId) {
    unsafe {
        msrs::write(TSC_AUX, id as u64);
    }
}

#[inline(always)]
pub fn get_lp_id() -> LpId {
    unsafe { msrs::read(TSC_AUX) as LpId }
}

use crate::cpu::scheduler::threads::{THREAD_DIRECTORY, ThreadTable};
use crate::memory::VirtualAddress;

#[inline]
pub extern "C" fn get_lp_local_base() -> VirtualAddress {
    let ret: u64;
    unsafe {
        core::arch::asm!(
            "rdgsbase {}",
            out(reg) ret,
            options(nomem, nostack, preserves_flags)
        );
    }
    VirtualAddress::from(ret)
}

#[inline]
pub extern "C" fn set_lp_local_base(base: VirtualAddress) {
    unsafe {
        core::arch::asm!(
            "wrgsbase {}",
            in(reg) <VirtualAddress as Into<u64>>::into(base),
            options(nomem, nostack, preserves_flags)
        )
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cond_yield_lp() {
    let interrupts_were_enabled = get_int_state();
    mask_interrupts!();
    loop {
        // No scheduler/table guard may survive a switch or the idle instruction.
        let mut idle = false;
        let switch_params = get_ctx_switch_params(&mut idle);
        if let Some((current, next)) = switch_params {
            switch_ctx(current.cast::<u64>(), next.cast::<u64>());
        } else if !idle {
            break;
        } else {
            await_interrupt!()
        }
    }
    if interrupts_were_enabled {
        unmask_interrupts!();
    }
}

fn get_ctx_switch_params(idle: &mut bool) -> Option<(*mut VirtualAddress, *const VirtualAddress)> {
    let mut lsched = get_local_data().local_sched.lock();
    if !lsched.get_thread_timer_tracker_mut().ctx_switch_pending {
        None
    } else {
        let current = lsched.get_tid();
        match lsched.next() {
            Ok(next) => {
                lsched.get_thread_timer_tracker_mut().ctx_switch_pending = false;
                if current == Some(next) {
                    // Next thread is the same as the current one
                    *idle = false;
                    None
                } else {
                    // Next thread is different from the current one, so we need to perform a
                    // context switch
                    let saved_stack = current.map_or(core::ptr::null_mut(), |tid| {
                        &raw mut THREAD_DIRECTORY
                            .write()
                            .get_mut(tid)
                            .unwrap()
                            .context
                            .kernel_stack_buf
                            .curr_sp
                    });
                    let next_stack = &raw const THREAD_DIRECTORY
                        .write()
                        .get(next)
                        .unwrap()
                        .context
                        .kernel_stack_buf
                        .curr_sp;
                    *idle = false;
                    Some((saved_stack, next_stack))
                }
            }
            Err(_) => {
                // No next thread is available, so the current processor will enter the idle state
                // and wait for interrupts
                unsafe { lsched.get_thread_timer_tracker_mut().stop_and_update(LpTimer::now()) };
                *idle = true;
                None
            }
        }
    }
}

#[unsafe(no_mangle)]
#[unsafe(naked)]
pub extern "C" fn switch_ctx(curr_rsp0_ptr: *mut u64, next_rsp0_ptr: *const u64) {
    naked_asm!(
        // if `curr_rsp0_ptr` is null, then we are yielding from a non-thread context (e.g., the initial kernel thread context after boot) and thus we don't need to save the current context
        "cmp rdi, 0",
        "je skip_save",
        // save caller-saved registers
        "push rbx",
        "push rbp",
        "push r12",
        "push r13",
        "push r14",
        "push r15",
        "pushfq",
        "mov rax, cr3",
        "push rax",
        // compute the stack pointer offset in the thread context and save it to the current thread context
        "mov [rdi], rsp",
        "skip_save:",
        // load the stack pointer from the next thread context
        "mov rsp, [rsi]",
        // restore caller-saved registers
        "pop rax",
        "mov cr3, rax",
        "pop rax",
        "pop r15",
        "pop r14",
        "pop r13",
        "pop r12",
        "pop rbp",
        "pop rbx",
        "push rax",
        "popfq",
        // return to the next thread
        "ret",
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn signal_eoi() {
    Lapic::signal_eoi();
}

#[unsafe(no_mangle)]
#[unsafe(naked)]
pub unsafe extern "C" fn user_trampoline() -> ! {
    // Safety: This function should only be entered by returning from `yield_lp` after having
    // switched to a new user thread. The caller is responsible for ensuring that the stack is
    // properly set up with a `UserEntryFrames` struct, and that the CPU is in the correct state for
    // executing this trampoline (e.g., interrupts disabled, correct segment selectors, etc.).
    naked_asm!(
        // Set the current stack pointer as the one to use for the kernel stack in the TSS
        "mov rdi, rsp",
        "call update_tss_rsp0",
        // Switch to the userspace value for GS.BASE, saving the kernel value in the MSR
        "swapgs",
        // `iretq` to the user entry point
        "iretq",
    );
}

#[unsafe(no_mangle)]
#[unsafe(naked)]
pub unsafe extern "C" fn kernel_thread_trampoline() -> ! {
    naked_asm!(
        "sti",
        "sub rsp, 8",
        "call r12",
        "call finish_kernel_thread",
        "ud2",
    );
}

/// A completed kernel thread parks permanently. Its stack is retained because
/// reclaiming the stack currently executing this function would be unsafe.
#[unsafe(no_mangle)]
pub extern "C" fn exit_kernel_thread() -> ! {
    let tid = crate::cpu::scheduler::system_scheduler::get_thread_id().unwrap();
    let _registration = system_scheduler::prepare_to_block(tid).unwrap();
    THREAD_DIRECTORY
        .write()
        .get_mut(tid)
        .expect("Failed to get thread directory entry for the current thread")
        .mark_exited();
    crate::cpu::scheduler::yield_lp();
    unreachable!("A completed kernel thread was resumed")
}

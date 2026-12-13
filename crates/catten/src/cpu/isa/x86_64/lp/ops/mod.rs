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
use core::sync::atomic::{AtomicBool, Ordering};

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

use crate::cpu::scheduler::threads::THREAD_DIRECTORY;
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
    // An interrupt that ends the idle wait below returns into that wait, which runs the scheduler
    // again itself. Scheduling from the interrupt would nest a new wait on every interrupt.
    if !get_local_data().lp.lock().is_idle {
        loop {
            // No scheduler/table guard may survive a switch or the idle instruction.
            let mut idle = false;
            let switch_params = get_ctx_switch_params(&mut idle);
            if let Some((current, next, current_stack_in_use)) = switch_params {
                switch_ctx(current.cast::<u64>(), next.cast::<u64>(), current_stack_in_use);
            } else if !idle {
                break;
            } else {
                await_next_interrupt();
            }
        }
    }
    if interrupts_were_enabled {
        unmask_interrupts!();
    }
}

/// Halts until an interrupt has been handled. Interrupts must be masked on entry so that a wakeup
/// sent after this LP published `is_idle` stays pending until `hlt` instead of being lost.
fn await_next_interrupt() {
    unsafe {
        asm!("sti", "hlt", "cli", options(nomem, nostack));
    }
    get_local_data().lp.lock().is_idle = false;
}

type CtxSwitchParams = (*mut VirtualAddress, *const VirtualAddress, *const AtomicBool);

fn get_ctx_switch_params(idle: &mut bool) -> Option<CtxSwitchParams> {
    /* The thread directory is always locked before any scheduler locks to prevent deadlocks. */
    let mut threads = THREAD_DIRECTORY.write();
    let mut lsched = get_local_data().local_sched.lock();
    if !lsched.get_thread_timer_tracker_mut().ctx_switch_pending {
        None
    } else {
        let current = lsched.get_tid();
        if current.is_none() && !lsched.get_thread_time_tracker().yield_requested {
            // This is the LP's boot context, which cannot be saved, so a preemption waits for
            // its explicit yield.
            return None;
        }
        match lsched.next(&mut threads) {
            Ok(next) => {
                // Every dispatch, including keeping the current thread, starts a fresh quantum.
                let tracker = lsched.get_thread_timer_tracker_mut();
                let quantum = tracker.quantum;
                unsafe { tracker.reset_and_track(quantum, LpTimer::now()) };
                if current == Some(next) {
                    // Next thread is the same as the current one
                    *idle = false;
                    None
                } else {
                    // Next thread is different from the current one, so we need to perform a
                    // context switch. Both threads stay marked as using their stacks until
                    // `switch_ctx` is done with the outgoing one, so neither can be reclaimed.
                    let (saved_stack, saved_stack_in_use) =
                        current.map_or((core::ptr::null_mut(), core::ptr::null()), |tid| {
                            let thread = threads.get_mut(tid).unwrap();
                            (
                                &raw mut thread.context.kernel_stack_buf.curr_sp,
                                &raw const thread.stack_in_use,
                            )
                        });
                    let next_thread = threads.get(next).unwrap();
                    next_thread.stack_in_use.store(true, Ordering::Release);
                    let next_stack = &raw const next_thread.context.kernel_stack_buf.curr_sp;
                    *idle = false;
                    Some((saved_stack, next_stack, saved_stack_in_use))
                }
            }
            Err(_) => {
                // No next thread is available, so the current processor will enter the idle state
                // and wait for interrupts. Publishing that under the scheduler lock ensures that
                // anyone adding a thread here afterwards sees it and sends a wakeup IPI.
                lsched.get_thread_timer_tracker_mut().stop_tracking(LpTimer::now());
                get_local_data().lp.lock().is_idle = true;
                *idle = true;
                None
            }
        }
    }
}

#[unsafe(no_mangle)]
#[unsafe(naked)]
pub extern "C" fn switch_ctx(
    curr_rsp0_ptr: *mut u64,
    next_rsp0_ptr: *const u64,
    curr_stack_in_use: *const AtomicBool,
) {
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
        // the previous stack is no longer in use so its thread may now be reclaimed if it exited
        "test rdx, rdx",
        "jz 2f",
        "mov byte ptr [rdx], 0",
        "2:",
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
        "call exit_kernel_thread",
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

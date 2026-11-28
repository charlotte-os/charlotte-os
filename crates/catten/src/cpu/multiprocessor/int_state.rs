use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::cpu::isa::lp::ops::{get_int_state, mask_interrupts, unmask_interrupts};

#[derive(Debug, Default)]
pub struct InterruptState {
    raw_lock: AtomicBool,
    spinlocks_held: UnsafeCell<u32>,
    saved_interrupt_state: UnsafeCell<Option<bool>>,
}

impl InterruptState {
    pub fn save_int(&self) {
        let int_state = get_int_state();
        mask_interrupts!();
        while let Err(_) =
            self.raw_lock.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        {
            core::hint::spin_loop();
        }
        if unsafe { *self.spinlocks_held.get() } == 0 {
            unsafe {
                *self.saved_interrupt_state.get() = Some(int_state);
            }
        }
        unsafe {
            *self.spinlocks_held.get() += 1;
        }
        self.raw_lock.store(false, Ordering::Release);
    }

    pub fn restore_int(&self) {
        mask_interrupts!();
        while let Err(_) =
            self.raw_lock.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        {
            core::hint::spin_loop();
        }
        unsafe {
            *self.spinlocks_held.get() = (*self.spinlocks_held.get()).saturating_sub(1);
        }
        let mut enable_ints = false;
        if unsafe { *self.spinlocks_held.get() } == 0 {
            if unsafe { *self.saved_interrupt_state.get() } == Some(true) {
                enable_ints = true;
            }
            unsafe {
                *self.saved_interrupt_state.get() = None;
            }
        }
        self.raw_lock.store(false, Ordering::Release);
        if enable_ints {
            unmask_interrupts!();
        }
    }
}

/* The raw lock ensures mutual exclusion for accessing and modifying the spinlocks_held and
 * saved_interrupt_state fields. */
unsafe impl Send for InterruptState {}
unsafe impl Sync for InterruptState {}

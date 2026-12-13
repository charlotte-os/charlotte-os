use alloc::boxed::Box;
use alloc::sync::{Arc, Weak};
use alloc::vec::Vec;

use hashbrown::HashSet;

use crate::cpu::isa::constants::interrupt_vectors::LAPIC_TIMER_VECTOR;
use crate::cpu::isa::interface::interrupts::LocalIntCtlrIfce;
use crate::cpu::isa::interrupts::LocalIntCtlr;
use crate::cpu::isa::lp::LpId;
use crate::cpu::isa::lp::ops::{get_local_data, get_lp_id};
use crate::cpu::multiprocessor::local::LOCAL_DATA_TABLE;
use crate::cpu::scheduler::threads::{THREAD_DIRECTORY, ThreadId, ThreadState, waker};
use crate::memory::AddressSpaceId;

#[derive(Debug)]
pub enum Error {
    InvalidThread,
    AlreadyBlocked,
    ThreadTerminated,
    EmptyAllowedLpSet,
}

pub fn submit_ready_thread(tid: ThreadId) -> Result<LpId, Error> {
    /* The thread directory is always locked before any scheduler locks to prevent deadlocks. */
    let mut threads = THREAD_DIRECTORY.write();
    let target = {
        let thread = threads.get(tid).map_err(|_| Error::InvalidThread)?;
        match thread.allowed_lps {
            Some(ref allowed_lps) => get_least_loaded_allowed_lp(allowed_lps)?,
            None => get_least_loaded_lp(),
        }
    };
    let ldtab_lk = LOCAL_DATA_TABLE.read();
    let mut scheduler = ldtab_lk[&target].local_sched.lock();
    scheduler.add_thread(tid, &mut threads).map_err(|_| Error::InvalidThread)?;
    let lp_id = scheduler.get_lp_id();
    scheduler.get_thread_timer_tracker_mut().ctx_switch_pending = true;
    // An LP publishes that it is idle under its scheduler lock, so this cannot miss one about to
    // halt without having seen the thread just added.
    let was_idle = ldtab_lk[&target].lp.lock().is_idle;
    drop(scheduler);
    drop(ldtab_lk);
    drop(threads);
    if was_idle && lp_id != get_lp_id() {
        let _ = LocalIntCtlr::send_unicast_ipi(lp_id, LAPIC_TIMER_VECTOR);
    }
    Ok(lp_id)
}

/// Mark the current thread blocked, retaining its current handle until the
/// context switch saves its stack. The caller must serialize registration
/// with its condition, release all locks, and then call `yield_lp`.
pub fn prepare_to_block(tid: ThreadId) -> Result<Arc<waker::Waker>, Error> {
    let lp_id = get_lp_id();
    let ldtab_lk = LOCAL_DATA_TABLE.read();
    /* The thread directory is always locked before any scheduler locks to prevent deadlocks. */
    let mut tdlk = THREAD_DIRECTORY.write();
    let mut scheduler = ldtab_lk[&lp_id].local_sched.lock();
    if scheduler.get_tid() != Some(tid) {
        return Err(Error::InvalidThread);
    }
    let thread = tdlk.get_mut(tid).map_err(|_| Error::InvalidThread)?;
    if !matches!(thread.state, ThreadState::Running(_)) {
        return Err(Error::AlreadyBlocked);
    }
    let waker = Arc::new(waker::Waker::new(tid, lp_id));
    thread.state = ThreadState::Blocked(waker.clone());
    scheduler.get_thread_timer_tracker_mut().ctx_switch_pending = true;
    Ok(waker)
}

/// Wake only this registration, and resume on the processor that saved the
/// context. A remote processor must not run a stack that is still executing.
pub fn wake_thread(wake: &Arc<waker::Waker>) {
    /* The thread directory is always locked before any scheduler locks to prevent deadlocks. */
    let mut threads = THREAD_DIRECTORY.write();
    let ldtab_lk = LOCAL_DATA_TABLE.read();
    let mut scheduler = ldtab_lk[&wake.lp_id].local_sched.lock();
    let Ok(thread) = threads.get_mut(wake.thread_id) else {
        return;
    };
    if !matches!(&thread.state, ThreadState::Blocked(active) if Arc::ptr_eq(active, wake)) {
        return;
    }
    if scheduler.get_tid() == Some(wake.thread_id) {
        // Notification raced with parking; this context is still current.
        thread.state = ThreadState::Running(wake.lp_id);
    } else {
        thread.state = ThreadState::NeedsLpAssignment;
        scheduler
            .add_thread(wake.thread_id, &mut threads)
            .expect("Failed to resume blocked thread");
    }
    scheduler.get_thread_timer_tracker_mut().ctx_switch_pending = true;
    let was_idle = ldtab_lk[&wake.lp_id].lp.lock().is_idle;
    drop(scheduler);
    drop(ldtab_lk);
    drop(threads);
    if was_idle && wake.lp_id != get_lp_id() {
        let _ = LocalIntCtlr::send_unicast_ipi(wake.lp_id, LAPIC_TIMER_VECTOR);
    }
}

/// Register a wait while the event's condition is locked. Callers must yield
/// after dropping their condition and scheduler guards.
pub fn block_thread(
    tid: ThreadId,
    event: &dyn crate::klib::observer::Observable,
) -> Result<(), Error> {
    let waker = prepare_to_block(tid)?;
    event.register_observer(Arc::downgrade(&waker) as Weak<dyn crate::klib::observer::Observer>);
    Ok(())
}

pub fn abort_thread(tid: ThreadId) -> Result<ThreadId, Error> {
    let mut td_lk = THREAD_DIRECTORY.write();
    let thread = td_lk.get_mut(tid).map_err(|_| Error::InvalidThread)?;
    let running_on =
        match thread.state {
            ThreadState::Ready(lp_id) => {
                LOCAL_DATA_TABLE.read()[&lp_id].local_sched.lock().remove_thread(tid).expect(
                    "Error removing thread from LP scheduler while aborting its execution.",
                );
                None
            }
            // Its LP is executing on its stack, so it stays that LP's current thread until the LP
            // switches away from it, which also saves its context and releases the stack.
            ThreadState::Running(lp_id) => Some(lp_id),
            _ => None,
        };
    thread.mark_exited();
    if let Some(lp_id) = running_on {
        LOCAL_DATA_TABLE.read()[&lp_id]
            .local_sched
            .lock()
            .get_thread_timer_tracker_mut()
            .ctx_switch_pending = true;
        drop(td_lk);
        if lp_id != get_lp_id() {
            let _ = LocalIntCtlr::send_unicast_ipi(lp_id, LAPIC_TIMER_VECTOR);
        }
    }
    Ok(tid)
}

pub fn abort_as_threads(asid: AddressSpaceId) {
    let mut threads_to_abort = Vec::new();
    for (id, thread) in THREAD_DIRECTORY.read().iter().enumerate() {
        if let Some(thread) = thread {
            if thread.asid == asid {
                threads_to_abort.push(id);
            }
        }
    }
    for tid in threads_to_abort {
        abort_thread(tid).expect("Error aborting thread by ASID");
    }
}

fn get_least_loaded_lp<'a>() -> LpId {
    lp_load_order()[0]
}

fn get_least_loaded_allowed_lp(allowed_lps: &HashSet<LpId>) -> Result<LpId, Error> {
    for lp_id in lp_load_order() {
        if allowed_lps.contains(&lp_id) {
            return Ok(lp_id);
        }
    }
    Err(Error::EmptyAllowedLpSet)
}

/// Returns the logical processors sorted by their current load in ascending order
fn lp_load_order() -> Box<[LpId]> {
    let mut lps: Vec<LpId> = LOCAL_DATA_TABLE.read().keys().copied().collect();
    lps.sort_by_key(|lp_id| LOCAL_DATA_TABLE.read()[lp_id].local_sched.lock().thread_count());
    lps.into_boxed_slice()
}

pub fn get_thread_id() -> Option<ThreadId> {
    get_local_data().local_sched.lock().get_tid()
}

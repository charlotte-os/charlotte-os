pub mod round_robin;
use alloc::fmt::Debug;
use alloc::sync::Arc;

use spin::LazyLock;

use crate::cpu::isa::interface::timers::LpTimerIfce;
use crate::cpu::isa::lp::LpId;
use crate::cpu::isa::lp::ops::get_local_data;
use crate::cpu::isa::timers::LpTimer;
use crate::cpu::scheduler::threads::{ThreadCount, ThreadId, ThreadTable};
use crate::klib::observer::{CallOnNotify, Observable, Observer};
use crate::klib::time::duration::ExtDuration;
use crate::timers::{TimerEvent, Timestamp};

static EMPTY_TIMER_CB: LazyLock<Arc<dyn Observer>> =
    LazyLock::new(|| CallOnNotify::new(|| {}) as Arc<dyn Observer>);

/// Methods that update thread states take the thread directory from the caller because it must
/// always be locked before any LP scheduler.
pub trait LpScheduler: Debug + Send {
    fn get_lp_id(&self) -> LpId;
    fn get_tid(&self) -> Option<ThreadId>;
    fn get_thread_time_tracker(&self) -> &ThreadTimeTracker;
    fn get_thread_timer_tracker_mut(&mut self) -> &mut ThreadTimeTracker;
    fn next(&mut self, threads: &mut ThreadTable) -> Result<ThreadId, Error>;
    fn add_thread(&mut self, tid: ThreadId, threads: &mut ThreadTable) -> Result<(), Error>;
    fn remove_thread(&mut self, tid: ThreadId) -> Result<(), Error>;
    fn thread_count(&self) -> ThreadCount;
}

#[derive(Debug)]
pub enum Error {
    NoRunnableThreads,
    ThreadAlreadyAssignedToLp,
    ThreadNotAssignedToThisLp,
}

#[derive(Debug)]
pub struct ThreadTimeTracker {
    pub quantum: ExtDuration,
    pub ctx_switch_pending: bool,
    /// Set by `yield_lp`. An LP's boot context is not a thread and cannot be resumed once left,
    /// so only an explicit yield may switch away from it.
    pub yield_requested: bool,
    pub thread_time_used: ExtDuration,
    pub last_start_time: Timestamp,
    /// A thread has been dispatched and not replaced by the idle wait.
    has_thread: bool,
    /// Time since `last_start_time` is being charged, i.e. not paused by an interrupt.
    is_tracking: bool,
    timer_deadline: Option<Timestamp>,
}

impl ThreadTimeTracker {
    pub fn new(quantum: ExtDuration) -> Self {
        Self {
            quantum,
            ctx_switch_pending: false,
            yield_requested: false,
            thread_time_used: ExtDuration::default(),
            last_start_time: Timestamp::default(),
            has_thread: false,
            is_tracking: false,
            timer_deadline: None,
        }
    }

    fn set_next_timer_event(&mut self) {
        // Paused time only pushes the end of the quantum later, so an event that has not fired
        // yet is never late. When it fires early, this re-arms on that interrupt's exit.
        if self.timer_deadline.is_some_and(|deadline| deadline > self.last_start_time) {
            return;
        }
        let remaining = ExtDuration::from_picos(
            self.quantum.as_picos().saturating_sub(self.thread_time_used.as_picos()),
        );
        let timer_event = TimerEvent::from(remaining);
        self.timer_deadline = Some(timer_event.get_deadline());
        timer_event
            .register_observer(Arc::downgrade(&EMPTY_TIMER_CB) as alloc::sync::Weak<dyn Observer>);
        get_local_data().timer_queue.lock().add_event(timer_event);
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn stop_and_update(&mut self, stop_time: Timestamp) {
        if !self.is_tracking {
            return;
        }
        self.is_tracking = false;
        self.thread_time_used += stop_time.saturating_sub(self.last_start_time) as u128
            * LpTimer::get_ts_cycle_period().as_picos();
        if self.thread_time_used >= self.quantum {
            self.ctx_switch_pending = true;
        }
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn track(&mut self, start_time: Timestamp) {
        if !self.has_thread || self.is_tracking {
            return;
        }
        self.is_tracking = true;
        self.last_start_time = start_time;
        self.set_next_timer_event();
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn reset_and_track(
        &mut self,
        quantum: ExtDuration,
        start_time: Timestamp,
    ) {
        self.quantum = quantum;
        self.ctx_switch_pending = false;
        self.yield_requested = false;
        self.thread_time_used = ExtDuration::default();
        self.has_thread = true;
        self.is_tracking = false;
        unsafe {
            self.track(start_time);
        }
    }

    /// Stops charging time when the LP goes idle, until the next dispatch.
    pub fn stop_tracking(&mut self, stop_time: Timestamp) {
        unsafe { self.stop_and_update(stop_time) };
        self.has_thread = false;
    }
}

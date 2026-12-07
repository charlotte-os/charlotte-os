pub mod round_robin;
use alloc::fmt::Debug;
use alloc::sync::Arc;

use spin::LazyLock;

use crate::cpu::isa::interface::timers::LpTimerIfce;
use crate::cpu::isa::lp::LpId;
use crate::cpu::isa::lp::ops::get_local_data;
use crate::cpu::isa::timers::LpTimer;
use crate::cpu::scheduler::threads::{ThreadCount, ThreadId};
use crate::klib::observer::{CallOnNotify, Observable, Observer};
use crate::klib::time::duration::ExtDuration;
use crate::timers::{TimerEvent, Timestamp};

static EMPTY_TIMER_CB: LazyLock<Arc<dyn Observer>> =
    LazyLock::new(|| CallOnNotify::new(|| {}) as Arc<dyn Observer>);

pub trait LpScheduler: Debug + Send {
    fn get_lp_id(&self) -> LpId;
    fn get_tid(&self) -> Option<ThreadId>;
    fn get_thread_time_tracker(&self) -> &ThreadTimeTracker;
    fn get_thread_timer_tracker_mut(&mut self) -> &mut ThreadTimeTracker;
    fn next(&mut self) -> Result<ThreadId, Error>;
    fn add_thread(&mut self, tid: ThreadId) -> Result<(), Error>;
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
    pub thread_time_used: ExtDuration,
    pub last_start_time: Timestamp,
}

impl ThreadTimeTracker {
    pub fn new(quantum: ExtDuration) -> Self {
        Self {
            quantum,
            ctx_switch_pending: false,
            thread_time_used: ExtDuration::default(),
            last_start_time: Timestamp::default(),
        }
    }

    fn set_next_timer_event(&self) {
        let timer_event = TimerEvent::from(self.quantum);
        timer_event
            .register_observer(Arc::downgrade(&EMPTY_TIMER_CB) as alloc::sync::Weak<dyn Observer>);
        get_local_data().timer_queue.lock().add_event(timer_event);
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn stop_and_update(&mut self, stop_time: Timestamp) {
        self.thread_time_used +=
            (stop_time - self.last_start_time) as u128 * LpTimer::get_ts_cycle_period().as_picos();
        if self.thread_time_used >= self.quantum {
            self.ctx_switch_pending = true;
        }
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn track(&mut self, start_time: Timestamp) {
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
        self.thread_time_used = ExtDuration::default();
        unsafe {
            self.track(start_time);
        }
    }
}

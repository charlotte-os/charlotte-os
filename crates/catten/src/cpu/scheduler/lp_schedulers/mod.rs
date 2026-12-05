pub mod round_robin;
use alloc::fmt::Debug;
use alloc::sync::Arc;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, Ordering};

use lock_api::RawMutex;

use crate::cpu::isa::interface::timers::LpTimerIfce;
use crate::cpu::isa::lp::LpId;
use crate::cpu::isa::timers::LpTimer;
use crate::cpu::multiprocessor::spin::mutex::{Mutex, MutexCore};
use crate::cpu::scheduler::threads::{ThreadCount, ThreadId};
use crate::klib::observer::Observer;
use crate::klib::time::duration::ExtDuration;
use crate::timers::Timestamp;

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

    pub fn stop_and_update(&mut self, stop_time: Timestamp) {
        self.thread_time_used +=
            (stop_time - self.last_start_time) as u128 * LpTimer::get_ts_cycle_period().as_picos();
        if self.thread_time_used >= self.quantum {
            self.ctx_switch_pending = true;
        }
    }

    pub fn track(&mut self, start_time: Timestamp) {
        self.last_start_time = start_time;
    }

    pub fn reset(&mut self, quantum: ExtDuration) {
        self.quantum = quantum;
        self.ctx_switch_pending = false;
        self.thread_time_used = ExtDuration::default();
        self.last_start_time = Timestamp::default();
    }
}

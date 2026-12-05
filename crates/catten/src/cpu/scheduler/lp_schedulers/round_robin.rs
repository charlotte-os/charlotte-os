use alloc::collections::vec_deque::VecDeque;
use alloc::sync::Arc;

use spin::LazyLock;

use crate::cpu::isa::interface::timers::LpTimerIfce;
use crate::cpu::isa::lp::LpId;
use crate::cpu::isa::lp::ops::get_local_data;
use crate::cpu::isa::timers::LpTimer;
use crate::cpu::scheduler::lp_schedulers::{Error, LpScheduler, ThreadTimeTracker};
use crate::cpu::scheduler::threads::{THREAD_DIRECTORY, ThreadCount, ThreadId, ThreadState};
use crate::klib::observer::{CallOnNotify, Observable, Observer};
use crate::klib::time::duration::ExtDuration;
use crate::timers::TimerEvent;

static TIMER_CB: LazyLock<Arc<dyn Observer>> = LazyLock::new(|| {
    CallOnNotify::new(|| {
        let stop_time = LpTimer::now();
        let mut sched = get_local_data().local_sched.lock();
        sched.get_thread_timer_tracker_mut().stop_and_update(stop_time);
    }) as Arc<dyn Observer>
});

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ThreadHandle(ThreadId);
impl PartialOrd for ThreadHandle {
    fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
        let tt_guard = THREAD_DIRECTORY.read();
        let self_as = unsafe { tt_guard.get(self.0).as_ref().unwrap_unchecked().asid };
        let other_as = unsafe { tt_guard.get(other.0).as_ref().unwrap_unchecked().asid };
        // Sort first by AddressSpaceId then by ThreadId
        if self_as != other_as {
            self_as.partial_cmp(&other_as)
        } else {
            self.0.partial_cmp(&other.0)
        }
    }
}
impl Ord for ThreadHandle {
    fn cmp(&self, other: &Self) -> core::cmp::Ordering {
        unsafe { self.partial_cmp(other).unwrap_unchecked() }
    }
}

#[derive(Debug)]
pub struct RoundRobin {
    lp_id: LpId,
    pub thread_time_tracker: ThreadTimeTracker,
    run_queue: VecDeque<ThreadHandle>,
    current_handle: Option<ThreadHandle>,
}

impl RoundRobin {
    pub fn new(lp_id: LpId, quantum: ExtDuration) -> Self {
        Self {
            lp_id,
            thread_time_tracker: ThreadTimeTracker::new(quantum),
            run_queue: VecDeque::new(),
            current_handle: None,
        }
    }

    fn set_next_timer_event(&self) {
        let timer_event = TimerEvent::from(self.thread_time_tracker.quantum);
        timer_event.register_observer(Arc::downgrade(&TIMER_CB) as alloc::sync::Weak<dyn Observer>);
        get_local_data().timer_queue.lock().add_event(timer_event);
    }
}

impl LpScheduler for RoundRobin {
    fn get_lp_id(&self) -> crate::cpu::isa::lp::LpId {
        self.lp_id
    }

    fn get_tid(&self) -> Option<ThreadId> {
        if let Some(th) = self.current_handle {
            Some(th.0)
        } else {
            None
        }
    }

    fn get_thread_time_tracker(&self) -> &ThreadTimeTracker {
        &self.thread_time_tracker
    }

    fn get_thread_timer_tracker_mut(&mut self) -> &mut ThreadTimeTracker {
        &mut self.thread_time_tracker
    }

    fn next(&mut self) -> Result<ThreadId, Error> {
        let mut threads = THREAD_DIRECTORY.write();
        let previous = self.current_handle;
        let previous_is_runnable = previous.is_some_and(|handle| {
            threads
                .get(handle.0)
                .is_ok_and(|thread| matches!(thread.state, ThreadState::Running(_)))
        });
        if self.run_queue.is_empty() {
            return if previous_is_runnable {
                Ok(previous.unwrap().0)
            } else {
                Err(Error::NoRunnableThreads)
            };
        }
        if previous_is_runnable {
            let previous = previous.unwrap();
            threads.get_mut(previous.0).unwrap().state = ThreadState::Ready(self.lp_id);
            self.run_queue.push_back(previous);
        }
        let next = self.run_queue.pop_front().unwrap();
        self.current_handle = Some(next);
        threads.get_mut(next.0).unwrap().state = ThreadState::Running(self.lp_id);
        self.thread_time_tracker.reset(self.thread_time_tracker.quantum);
        Ok(next.0)
    }

    fn add_thread(&mut self, tid: ThreadId) -> Result<(), Error> {
        let thread_already_assigned = {
            let tt_guard = THREAD_DIRECTORY.read();
            matches!(
                tt_guard.get(tid).as_ref().unwrap().state,
                ThreadState::Running(_) | ThreadState::Ready(_)
            )
        };

        if thread_already_assigned {
            Err(Error::ThreadAlreadyAssignedToLp)
        } else {
            let new_handle = ThreadHandle(tid);
            self.run_queue.push_back(new_handle);
            THREAD_DIRECTORY.write().get_mut(tid).as_mut().unwrap().state =
                ThreadState::Ready(self.lp_id);
            Ok(())
        }
    }

    fn remove_thread(&mut self, tid: ThreadId) -> Result<(), Error> {
        let handle = ThreadHandle(tid);

        if self.current_handle == Some(handle) {
            self.current_handle = None;
            Ok(())
        } else {
            match self.run_queue.iter().position(|queued| *queued == handle) {
                Some(idx) => {
                    self.run_queue.remove(idx);
                    Ok(())
                }
                None => Err(Error::ThreadNotAssignedToThisLp),
            }
        }
    }

    fn thread_count(&self) -> ThreadCount {
        self.run_queue.len()
            + if self.current_handle.is_some() {
                1
            } else {
                0
            }
    }
}

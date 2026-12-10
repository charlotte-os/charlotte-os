use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use core::mem::offset_of;
use core::sync::atomic::AtomicU16;

use concurrent_queue::ConcurrentQueue;
use spin::RwLock;

use crate::cpu::isa::lp::LpId;
use crate::cpu::multiprocessor::LogicalProcessor;
use crate::cpu::multiprocessor::int_state::InterruptState;
use crate::cpu::multiprocessor::ipi::IpiRpc;
use crate::cpu::multiprocessor::spin::mutex::Mutex;
use crate::cpu::scheduler::lp_schedulers::LpScheduler;
use crate::timers::TimerQueue;

/// Each LP's GS base points into its entry, so entries are boxed to keep them at a fixed address
/// while the map moves its own nodes around. An entry must never be removed while its LP runs.
pub static LOCAL_DATA_TABLE: RwLock<BTreeMap<LpId, Box<LpLocalData>>> =
    RwLock::new(BTreeMap::new());
pub struct LpLocalData {
    pub lp: Mutex<LogicalProcessor>,
    pub interrupt_depth: AtomicU16,
    pub interrupt_state: InterruptState,
    pub ipi_cmd_queue: ConcurrentQueue<IpiRpc>,
    pub timer_queue: Mutex<TimerQueue>,
    pub local_sched: Mutex<Box<dyn LpScheduler>>,
}
#[unsafe(no_mangle)]
pub static INTERRUPT_DEPTH_OFFSET: usize = offset_of!(LpLocalData, interrupt_depth);

impl LpLocalData {
    pub fn new(id: LpId, sched: Box<dyn LpScheduler>) -> LpLocalData {
        LpLocalData {
            lp: Mutex::new(LogicalProcessor::new(id)),
            interrupt_depth: AtomicU16::new(0),
            interrupt_state: InterruptState::default(),
            ipi_cmd_queue: ConcurrentQueue::unbounded(),
            timer_queue: Mutex::new(TimerQueue::default()),
            local_sched: Mutex::new(sched),
        }
    }
}

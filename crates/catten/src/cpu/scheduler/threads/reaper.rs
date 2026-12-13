use alloc::vec::Vec;

use crate::klib::time::duration::ExtDuration;

pub extern "C" fn run_reaper() {
    loop {
        crate::cpu::scheduler::sleep(ExtDuration::from_secs(60));
        reap_exited_threads();
    }
}

fn reap_exited_threads() {
    let mut thread_table = crate::cpu::scheduler::threads::THREAD_DIRECTORY.write();
    let mut rm_list = Vec::new();
    for (idx, elem) in thread_table.iter().enumerate() {
        if let Some(thread) = elem {
            // An LP keeps running on an exited thread's stack until it switches away from it.
            if let crate::cpu::scheduler::threads::ThreadState::Exited = thread.state
                && !thread.stack_in_use.load(core::sync::atomic::Ordering::Acquire)
            {
                rm_list.push(idx);
            }
        }
    }
    for idx in rm_list {
        crate::log::logln!("[Reaper] Reclaiming resources from exited thread with ID = {idx}.");
        let _ = thread_table.remove(idx);
    }
}

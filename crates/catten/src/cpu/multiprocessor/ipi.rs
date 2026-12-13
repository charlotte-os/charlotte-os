//! # Inter-Processor Interrupts (IPIs)
//!
//! The Catten IPI protocol is designed to work using remote procedure calls (RPCs).
//! This allows for a flexible and extensible way to send IPIs between processors.
//! The protocol uses unicast IPIs exculusively to avoid having to overcomplicate the
//! implementation which is also kept as architecture indepent as possible.

use alloc::format;
use alloc::vec::Vec;

use concurrent_queue::ConcurrentQueue;

use crate::cpu::isa::constants::interrupt_vectors::IPI_DOORBELL_VECTOR;
use crate::cpu::isa::interface::interrupts::LocalIntCtlrIfce;
use crate::cpu::isa::interrupts::LocalIntCtlr;
use crate::cpu::isa::lp::LpId;
use crate::cpu::isa::lp::ops::{get_local_data, get_lp_id};
use crate::cpu::isa::memory::tlb;
use crate::cpu::multiprocessor::get_lp_count;
use crate::cpu::multiprocessor::local::LOCAL_DATA_TABLE;
use crate::memory::linear::VirtualAddress;
use crate::memory::{AddressSpaceId, KERNEL_ASID, get_current_asid};
pub enum Error {
    InvalidLp,
    FailedToSubmit,
}

#[inline(always)]
pub fn send_doorbell_ipi(target_lp: LpId) {
    LocalIntCtlr::send_unicast_ipi(target_lp, IPI_DOORBELL_VECTOR)
        .expect(&format!("Failed to send an IPI from LP {} to LP {target_lp}", get_lp_id()));
}

#[inline(always)]
pub fn send_multicast_doorbell_ipi(lps: &[LpId]) {
    for &lp in lps {
        send_doorbell_ipi(lp);
    }
}

pub fn push_to(target_lp: LpId, ipi: IpiRpc) -> Result<(), Error> {
    LOCAL_DATA_TABLE
        .read()
        .get(&target_lp)
        .ok_or(Error::InvalidLp)?
        .ipi_cmd_queue
        .push(ipi)
        .map_err(|_| Error::FailedToSubmit)?;
    Ok(())
}

pub fn push_to_multiple(lps: &[LpId], ipi: IpiRpc) -> Result<(), Error> {
    for &lp in lps {
        push_to(lp, ipi.clone())?;
    }
    Ok(())
}

pub fn pop_local() -> Option<IpiRpc> {
    get_local_data().ipi_cmd_queue.pop().ok()
}

#[derive(Debug, Clone)]
pub enum IpiRpc {
    VMemInval(AddressSpaceId, VirtualAddress, usize),
    Wakeup,
}

impl IpiRpc {
    pub fn process(self) {
        match self {
            IpiRpc::VMemInval(asid, base, size) => {
                if get_current_asid() == asid || asid == KERNEL_ASID {
                    tlb::inval_range(base, size);
                }
            }
            IpiRpc::Wakeup => {
                // The switch happens on the interrupt exit path, or in the idle loop if this LP
                // was idle.
                get_local_data()
                    .local_sched
                    .lock()
                    .get_thread_timer_tracker_mut()
                    .ctx_switch_pending = true;
            }
        }
    }
}

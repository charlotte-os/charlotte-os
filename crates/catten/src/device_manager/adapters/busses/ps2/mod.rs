use crate::device_manager::adapters::busses::BusControlPlane;

pub mod i8042;

pub enum PS2CtlrError {
    SelfTestFailed(u8),
}

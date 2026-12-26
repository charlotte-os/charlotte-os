use crate::device_manager::drivers::busses::BusControlPlane;

pub mod i8042;

pub enum PS2CtlrError {
    SelfTestFailed(u8),
    InitializationFailed,
}

pub trait PS2CtlrCp: BusControlPlane {
    fn initialize(&self) -> Result<(), PS2CtlrError>;
    fn readb_c1(&self) -> u8;
    fn writeb_c1(&self, value: u8);
    fn readb_c2(&self) -> u8;
    fn writeb_c2(&self, value: u8);
}

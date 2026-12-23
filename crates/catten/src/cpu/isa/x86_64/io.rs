use core::fmt::LowerHex;

#[derive(Debug, Clone, Copy)]
pub struct IoPortAddr(u16);

impl IoPortAddr {
    pub fn new(addr: u16) -> Self {
        Self(addr)
    }

    #[inline(always)]
    pub unsafe fn in8(&self) -> u8 {
        let val: u8;
        unsafe {
            core::arch::asm!("in al, dx", in("dx") self.0, out("al") val);
        }
        val
    }

    #[inline(always)]
    pub unsafe fn in16(&self) -> u16 {
        let val: u16;
        unsafe {
            core::arch::asm!("in ax, dx", in("dx") self.0, out("ax") val);
        }
        val
    }

    #[inline(always)]
    pub unsafe fn in32(&self) -> u32 {
        let val: u32;
        unsafe {
            core::arch::asm!("in eax, dx", in("dx") self.0, out("eax") val);
        }
        val
    }

    #[inline(always)]
    pub unsafe fn out8(&self, val: u8) {
        unsafe {
            core::arch::asm!("out dx, al", in("dx") self.0, in("al") val);
        }
    }

    #[inline(always)]
    pub unsafe fn out16(&self, val: u16) {
        unsafe {
            core::arch::asm!("out dx, ax", in("dx") self.0, in("ax") val);
        }
    }

    #[inline(always)]
    pub unsafe fn out32(&self, val: u32) {
        unsafe {
            core::arch::asm!("out dx, eax", in("dx") self.0, in("eax") val);
        }
    }
}

impl LowerHex for IoPortAddr {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{:x}", self.0)
    }
}

//! # Early Log Console Backend for x86-64
//!
//! The legacy COM1–COM4 UARTs have conventional I/O port addresses, so they can be probed without
//! enumeration from the kernel's first instruction. Log bytes are sent to every port that answers
//! the loopback test; machines without legacy UARTs simply have no serial output here.

use core::arch::asm;
use core::sync::atomic::{AtomicU8, Ordering};

/// Conventional base I/O ports for COM1, COM2, COM3 and COM4, in that order.
const COM_PORTS: [u16; 4] = [0x3f8, 0x2f8, 0x3e8, 0x2e8];

/* Register offsets from the base port. The first two change meaning when DLAB is set in the line
 * control register, at which point they address the two halves of the baud rate divisor. */
const DATA: u16 = 0;
const INT_ENABLE: u16 = 1;
const FIFO_CTRL: u16 = 2;
const LINE_CTRL: u16 = 3;
const MODEM_CTRL: u16 = 4;
const LINE_STATUS: u16 = 5;

/// Line control: the divisor latch access bit, which remaps the first two registers.
const LCR_DLAB: u8 = 1 << 7;
/// Line control: eight data bits, no parity, one stop bit.
const LCR_8N1: u8 = 0b11;
/// FIFO control: enable both FIFOs, clear them, and trigger the receiver at fourteen bytes.
const FCR_ENABLE_CLEAR: u8 = 0xc7;
/// Modem control: assert data terminal ready and request to send.
const MCR_DTR_RTS: u8 = 0b11;
/// Modem control: loop the transmitter back to the receiver, for the presence test.
const MCR_LOOPBACK: u8 = 0x1e;
/// Line status: the transmit holding register is empty and will accept another byte.
const LSR_THR_EMPTY: u8 = 1 << 5;
/// Line status: a received byte is waiting in the receive buffer.
const LSR_DATA_READY: u8 = 1 << 0;

/// Arbitrary byte sent through the loopback to see whether anything is listening.
const PRESENCE_TEST_BYTE: u8 = 0xae;

/// How many times to poll a status register before giving up on the port.
///
/// Nothing here can be allowed to spin forever on hardware that never answers, and the count is
/// large enough that a real UART at the slowest sane baud rate will always win the race.
const POLL_LIMIT: u32 = 100_000;

/// One bit per entry in `COM_PORTS`, set if that UART answered the loopback test.
static PRESENT: AtomicU8 = AtomicU8::new(0);

#[inline]
unsafe fn outb(port: u16, value: u8) {
    unsafe {
        asm!(
            "out dx, al",
            in("dx") port,
            in("al") value,
            options(nomem, nostack, preserves_flags)
        );
    }
}

#[inline]
unsafe fn inb(port: u16) -> u8 {
    let value: u8;
    unsafe {
        asm!(
            "in al, dx",
            in("dx") port,
            out("al") value,
            options(nomem, nostack, preserves_flags)
        );
    }
    value
}

pub(super) fn init() {
    let mut present = 0;
    for (index, base) in COM_PORTS.into_iter().enumerate() {
        unsafe {
            outb(base + INT_ENABLE, 0x00);
            outb(base + LINE_CTRL, LCR_DLAB);
            // Divisor one over the 115200 Hz base clock, so 115200 baud.
            outb(base + DATA, 0x01);
            outb(base + INT_ENABLE, 0x00);
            outb(base + LINE_CTRL, LCR_8N1);
            outb(base + FIFO_CTRL, FCR_ENABLE_CLEAR);
        }

        if is_present(base) {
            present |= 1 << index;
        }

        // SAFETY: plain port I/O. Leave the port in its normal, non-looped state even when the
        // test failed, since a port that is merely late is better left configured than looped.
        unsafe {
            outb(base + MODEM_CTRL, MCR_DTR_RTS);
        }
    }
    PRESENT.store(present, Ordering::Relaxed);
}

/// Reports whether a UART answers at `base`, by looping the transmitter back to the receiver and
/// seeing whether a byte survives the round trip.
///
/// An address with no UART usually floats the bus and reads back `0xff`, but some chipsets
/// answer `0x00` instead, and that pattern would otherwise make every log byte burn the full poll
/// budget waiting on a transmitter that does not exist.
fn is_present(base: u16) -> bool {
    unsafe {
        outb(base + MODEM_CTRL, MCR_LOOPBACK);
        outb(base + DATA, PRESENCE_TEST_BYTE);

        for _ in 0..POLL_LIMIT {
            if inb(base + LINE_STATUS) & LSR_DATA_READY != 0 {
                return inb(base + DATA) == PRESENCE_TEST_BYTE;
            }
            core::hint::spin_loop();
        }
    }

    false
}

pub(super) fn write_byte(byte: u8) {
    let present = PRESENT.load(Ordering::Relaxed);
    for (index, base) in COM_PORTS.into_iter().enumerate() {
        if present & (1 << index) == 0 {
            continue;
        }

        unsafe {
            for _ in 0..POLL_LIMIT {
                if inb(base + LINE_STATUS) & LSR_THR_EMPTY != 0 {
                    outb(base + DATA, byte);
                    break;
                }
                core::hint::spin_loop();
            }
        }
    }
}

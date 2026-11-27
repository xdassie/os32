// Serial port (UART 16550) output module

use core::sync::atomic::{AtomicBool, Ordering};

static UART_INITIALIZED: AtomicBool = AtomicBool::new(false);

/// Initialize serial port at COM1 (0x3F8)
pub fn init_serial() {
    if UART_INITIALIZED.swap(true, Ordering::SeqCst) {
        return;
    }
    
    // Serial port is ready to use - we just use direct register access
}

/// Write a single character to serial port
#[inline]
pub fn serial_write_char(c: u8) {
    if !UART_INITIALIZED.load(Ordering::SeqCst) {
        return;
    }
    
    unsafe {
        // Direct register access for speed
        // Wait for THR (Transmitter Holding Register) to be empty
        loop {
            let status = core::ptr::read_volatile(0x3F9 as *const u8);
            if status & 0x20 != 0 {
                break;
            }
        }
        // Write to THR (same address as DLL)
        core::ptr::write_volatile(0x3F8 as *mut u8, c);
    }
}

/// Write a single byte character to serial port (alias for serial_write_char)
#[inline]
pub fn serial_write_byte(c: u8) {
    serial_write_char(c);
}

/// Write a null-terminated byte string to serial port
#[inline]
pub fn serial_write_str(s: &[u8]) {
    for &c in s {
        if c == 0 {
            break;
        }
        serial_write_char(c);
    }
}

/// Write a newline to serial port
#[inline]
pub fn serial_write_newline() {
    serial_write_char(b'\r');
    serial_write_char(b'\n');
}

/// Write a 32-bit value in hexadecimal to serial port
pub fn serial_write_hex32(val: u32) {
    for i in 0..8 {
        let shift = (7 - i) * 4;
        let digit = (val >> shift) & 0xF;
        let c = if digit < 10 { b'0' + digit as u8 } else { b'A' + (digit - 10) as u8 };
        serial_write_char(c);
    }
}

/// Write a 16-bit value in hexadecimal to serial port
pub fn serial_write_hex16(val: u16) {
    for i in 0..4 {
        let shift = (3 - i) * 4;
        let digit = (val >> shift) & 0xF;
        let c = if digit < 10 { b'0' + digit as u8 } else { b'A' + (digit - 10) as u8 };
        serial_write_char(c);
    }
}

/// Write an 8-bit value in hexadecimal to serial port
pub fn serial_write_hex8(val: u8) {
    for i in 0..2 {
        let shift = (1 - i) * 4;
        let digit = (val >> shift) & 0xF;
        let c = if digit < 10 { b'0' + digit as u8 } else { b'A' + (digit - 10) as u8 };
        serial_write_char(c);
    }
}

/// Write a decimal number to serial port
pub fn serial_write_dec(val: u32) {
    if val == 0 {
        serial_write_char(b'0');
        return;
    }
    
    let mut digits = [b'0'; 10];
    let mut pos = 10;
    let mut v = val;
    
    while v > 0 && pos > 0 {
        pos -= 1;
        digits[pos] = b'0' + (v % 10) as u8;
        v /= 10;
    }
    
    for i in pos..10 {
        serial_write_char(digits[i]);
    }
}

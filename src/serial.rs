// Serial port (UART 16550) output module using uart_16550 crate

use uart_16550::SerialPort;
use spin::Once;
use core::cell::UnsafeCell;

// Wrapper to make UnsafeCell Sync (safe in single-threaded kernel context)
struct SyncUnsafeCell<T>(UnsafeCell<T>);

unsafe impl<T> Sync for SyncUnsafeCell<T> {}

impl<T> SyncUnsafeCell<T> {
    fn new(val: T) -> Self {
        SyncUnsafeCell(UnsafeCell::new(val))
    }
    
    fn get(&self) -> *mut T {
        self.0.get()
    }
}

static SERIAL_PORT: Once<SyncUnsafeCell<SerialPort>> = Once::new();

/// Initialize serial port at COM1 (0x3F8)
pub fn init_serial() {
    SERIAL_PORT.call_once(|| {
        let port = unsafe { SerialPort::new(0x3F8) };
        let port = SyncUnsafeCell::new(port);
        // Initialize the port
        unsafe { (*port.get()).init(); }
        port
    });
}

/// Get serial port reference for writing
#[inline]
pub fn get_serial() -> &'static mut SerialPort {
    unsafe {
        let cell = SERIAL_PORT.get().expect("Serial port not initialized");
        &mut *cell.get()
    }
}

/// Write a single character to serial port
#[inline]
pub fn serial_write_char(c: u8) {
    let serial = get_serial();
    serial.send(c);
}

/// Write a single byte character to serial port (alias for serial_write_char)
#[inline]
pub fn serial_write_byte(c: u8) {
    serial_write_char(c);
}

/// Write a byte string to serial port
#[inline]
pub fn serial_write_str(s: &[u8]) {
    let serial = get_serial();
    for &c in s {
        if c == 0 {
            break;
        }
        serial.send(c);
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

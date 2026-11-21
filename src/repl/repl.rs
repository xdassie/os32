// REPL module: PS/2 keyboard driver + shell for ring 0 debugging
use core::cell::RefCell;
use pc_keyboard::{layouts::Us104Key, DecodedKey, HandleControl, ScancodeSet1};
use spin::Mutex;
use uart_16550::{Config, Uart16550};

const MAX_INPUT: usize = 256;

pub struct PS2Keyboard {
    decoder: RefCell<pc_keyboard::PS2Keyboard<Us104Key, ScancodeSet1>>,
}

impl PS2Keyboard {
    pub fn new() -> Self {
        PS2Keyboard {
            decoder: RefCell::new(pc_keyboard::PS2Keyboard::new(
                ScancodeSet1::new(),
                Us104Key,
                HandleControl::MapLettersToUnicode,
            )),
        }
    }

    pub fn process_byte(&self, byte: u8) -> Option<DecodedKey> {
        let mut decoder = self.decoder.borrow_mut();
        match decoder.add_byte(byte) {
            Ok(Some(event)) => decoder.process_keyevent(event),
            Ok(None) => None,
            Err(_) => {
                decoder.clear();
                None
            }
        }
    }
}

pub static KEYBOARD: spin::Lazy<Mutex<PS2Keyboard>> = spin::Lazy::new(|| Mutex::new(PS2Keyboard::new()));

fn process_scancode(byte: u8) -> Option<char> {
    let keyboard = KEYBOARD.lock();
    match keyboard.process_byte(byte) {
        Some(DecodedKey::Unicode(c)) => Some(c),
        Some(DecodedKey::RawKey(pc_keyboard::KeyCode::Backspace)) => Some('\x08'),
        Some(DecodedKey::RawKey(pc_keyboard::KeyCode::Return)) => Some('\n'),
        _ => None,
    }
}

fn poll_keyboard() -> Option<char> {
    unsafe {
        let status: u8;
        core::arch::asm!(
            "in al, dx",
            out("al") status,
            in("dx") 0x64u16,
            options(nostack, preserves_flags)
        );

        if status & 0x01 != 0 {
            let scancode: u8;
            core::arch::asm!(
                "in al, dx",
                out("al") scancode,
                in("dx") 0x60u16,
                options(nostack, preserves_flags)
            );
            process_scancode(scancode)
        } else {
            None
        }
    }
}

fn is_ascii_printable(c: char) -> bool {
    c >= ' ' && c <= '~'
}

// External references to kernel statics
extern "C" {
    static GDT_BASE: u32;
    static GDT_LIMIT: u16;
    static IDT_BASE: u32;
    static IDT_LIMIT: u16;
    static TSS_SELECTOR: u16;
    static TSS_ESP0: u32;
    static TSS_SS0: u16;
    static USABLE_MEMORY_START: u32;
    static USABLE_MEMORY_END: u32;
    static MEMORY_MAP_BUFFER: *const u8;
}

/// Convert a u8 to hex digit character
fn to_hex_digit(n: u8) -> u8 {
    if n < 10 {
        b'0' + n
    } else {
        b'A' + (n - 10)
    }
}

/// Write a 32-bit hex value to serial
fn serial_write_hex32(uart: &mut Uart16550, val: u32) {
    let digits: [u8; 8] = [
        to_hex_digit(((val >> 28) & 0xF) as u8),
        to_hex_digit(((val >> 24) & 0xF) as u8),
        to_hex_digit(((val >> 20) & 0xF) as u8),
        to_hex_digit(((val >> 16) & 0xF) as u8),
        to_hex_digit(((val >> 12) & 0xF) as u8),
        to_hex_digit(((val >> 8) & 0xF) as u8),
        to_hex_digit(((val >> 4) & 0xF) as u8),
        to_hex_digit((val & 0xF) as u8),
    ];
    uart.send_bytes_exact(&digits);
}

/// Write a 16-bit hex value to serial
fn serial_write_hex16(uart: &mut Uart16550, val: u16) {
    let digits: [u8; 4] = [
        to_hex_digit(((val >> 12) & 0xF) as u8),
        to_hex_digit(((val >> 8) & 0xF) as u8),
        to_hex_digit(((val >> 4) & 0xF) as u8),
        to_hex_digit((val & 0xF) as u8),
    ];
    uart.send_bytes_exact(&digits);
}

/// Parse a hex string to u32
fn parse_hex(s: &str) -> Option<u32> {
    let s = s.trim();
    let s = if s.starts_with("0x") || s.starts_with("0X") {
        &s[2..]
    } else {
        s
    };
    if s.is_empty() {
        return Some(0);
    }
    u32::from_str_radix(s, 16).ok()
}

/// Parse arguments from command string
fn parse_args(cmd: &str) -> Vec<&str> {
    cmd.split_whitespace().collect()
}


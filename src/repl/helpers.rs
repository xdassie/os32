// Helper utilities for REPL commands (VGA-only)

// Re-export VGA functions from the main vga module
pub use crate::vga::*;

/// Parse a hex string to u32
pub fn parse_hex(s: &str) -> Option<u32> {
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

/// Parse arguments from command string (returns up to 8 args)
pub fn parse_args<'a>(cmd: &'a str, out: &mut [&'a str; 8]) -> usize {
    let mut count = 0;
    for part in cmd.split_whitespace() {
        if count < 8 {
            out[count] = part;
            count += 1;
        }
    }
    count
}

/// Convert u32 to decimal string (max 10 digits)
pub fn u32_to_dec(val: u32, buf: &mut [u8; 10]) -> usize {
    if val == 0 {
        buf[0] = b'0';
        return 1;
    }
    let mut pos = 0;
    let mut v = val;
    while v > 0 {
        pos += 1;
        buf[10 - pos] = b'0' + (v % 10) as u8;
        v /= 10;
    }
    pos
}

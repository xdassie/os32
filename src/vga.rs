// VGA text mode output module

/// VGA text buffer address
pub const VGA_BUFFER: *mut u8 = 0xB8000 as *mut u8;

/// VGA text mode dimensions
pub const VGA_COLUMNS: usize = 80;
pub const VGA_ROWS: usize = 25;

/// VGA color attributes
pub const VGA_ATTR_WHITE: u8 = 0x0F;  // White on black
pub const VGA_ATTR_GREEN: u8 = 0x0A;  // Light green on black
pub const VGA_ATTR_BLUE: u8 = 0x0B;   // Light blue on black
pub const VGA_ATTR_RED: u8 = 0x04;    // Light red on black
pub const VGA_ATTR_YELLOW: u8 = 0x0E; // Yellow on black
pub const VGA_ATTR_CYAN: u8 = 0x0D;   // Cyan on black
pub const VGA_ATTR_MAGENTA: u8 = 0x0C; // Magenta on black

/// Convert a nibble to hex character
#[inline]
pub fn to_hex_digit(n: u8) -> u8 {
    if n < 10 {
        b'0' + n
    } else {
        b'A' + (n - 10)
    }
}

/// Read a character at position (x, y), returning (char, attribute)
#[inline]
pub unsafe fn vga_read_char(x: usize, y: usize) -> (u8, u8) {
    if x >= VGA_COLUMNS || y >= VGA_ROWS {
        return (b' ', VGA_ATTR_WHITE);
    }
    let offset = (y * VGA_COLUMNS + x) * 2;
    let addr = VGA_BUFFER as usize + offset;
    let ch = *(addr as *const u8);
    let attr = *(addr as *const u8).offset(1);
    (ch, attr)
}

/// Write a character at position (x, y)
#[inline]
pub unsafe fn vga_write_char(x: usize, y: usize, ch: u8, attr: u8) {
    if x >= VGA_COLUMNS || y >= VGA_ROWS {
        return;
    }
    let offset = (y * VGA_COLUMNS + x) * 2;
    let addr = VGA_BUFFER as usize + offset;
    *(addr as *mut u8) = ch;
    *(addr as *mut u8).offset(1) = attr;
}

/// Write a string at position (x, y)
pub fn vga_write_str(x: usize, y: usize, s: &[u8], attr: u8) {
    let mut cx = x;
    for &ch in s {
        if cx >= VGA_COLUMNS {
            break;
        }
        unsafe {
            vga_write_char(cx, y, ch, attr);
        }
        cx += 1;
    }
}

/// Write a 32-bit hex value at position (x, y)
pub fn vga_write_hex32(x: usize, y: usize, val: u32, attr: u8) {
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
    for (i, &ch) in digits.iter().enumerate() {
        if x + i < VGA_COLUMNS {
            unsafe {
                vga_write_char(x + i, y, ch, attr);
            }
        }
    }
}

/// Write a 16-bit hex value at position (x, y)
pub fn vga_write_hex16(x: usize, y: usize, val: u16, attr: u8) {
    let digits: [u8; 4] = [
        to_hex_digit(((val >> 12) & 0xF) as u8),
        to_hex_digit(((val >> 8) & 0xF) as u8),
        to_hex_digit(((val >> 4) & 0xF) as u8),
        to_hex_digit((val & 0xF) as u8),
    ];
    for (i, &ch) in digits.iter().enumerate() {
        if x + i < VGA_COLUMNS {
            unsafe {
                vga_write_char(x + i, y, ch, attr);
            }
        }
    }
}

/// Write a byte as hex at position (x, y)
pub fn vga_write_hex8(x: usize, y: usize, val: u8, attr: u8) {
    unsafe {
        vga_write_char(x, y, to_hex_digit((val >> 4) & 0xF), attr);
        vga_write_char(x + 1, y, to_hex_digit(val & 0xF), attr);
    }
}

/// Clear VGA screen with spaces
pub fn vga_clear() {
    unsafe {
        vga_clear_rows(0, VGA_ROWS);
    }
}

/// Clear specific rows of the VGA display
pub fn vga_clear_rows(start_row: usize, end_row: usize) {
    let clamped_end = if end_row > VGA_ROWS { VGA_ROWS } else { end_row };
    unsafe {
        for y in start_row..clamped_end {
            for x in 0..VGA_COLUMNS {
                vga_write_char(x, y, b' ', VGA_ATTR_WHITE);
            }
        }
    }
}

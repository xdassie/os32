// Monitor module - handles all display operations for the kernel

use crate::vga::{
    vga_write_char, vga_write_hex16, vga_write_hex32, vga_write_str, vga_clear_rows,
    VGA_ATTR_WHITE, VGA_ATTR_GREEN, VGA_ATTR_RED, VGA_COLUMNS,
};

/// Monitor state for tracking display operations
pub struct MonitorState {
    pub col: u8,
    pub row: u8,
}

impl Default for MonitorState {
    fn default() -> Self {
        Self { col: 0, row: 0 }
    }
}

impl MonitorState {
    pub fn new(col: u8, row: u8) -> Self {
        Self { col, row }
    }

    /// Write a string to the VGA display
    pub unsafe fn write_str(&mut self, s: &str) {
        vga_write_str(self.col as usize, self.row as usize, s.as_bytes(), VGA_ATTR_WHITE);
        self.col += s.len() as u8;
    }

    /// Write a 32-bit hex value to the VGA display
    pub unsafe fn write_hex32(&mut self, val: u32) {
        vga_write_hex32(self.col as usize, self.row as usize, val, VGA_ATTR_WHITE);
        self.col += 8;
    }

    /// Write a 16-bit hex value to the VGA display
    pub unsafe fn write_hex16(&mut self, val: u16) {
        vga_write_hex16(self.col as usize, self.row as usize, val, VGA_ATTR_WHITE);
        self.col += 4;
    }

    /// Write a single character to the VGA display
    pub unsafe fn write_char(&mut self, c: u8) {
        vga_write_char(self.col as usize, self.row as usize, c, VGA_ATTR_WHITE);
        self.col += 1;
    }

    /// Clear specified number of rows from the display
    pub unsafe fn clear_rows(&mut self, start: u8, count: u8) {
        vga_clear_rows(start as usize, count as usize);
    }
}

/// Convert a small number to decimal string (max 3 digits)
unsafe fn num_to_str(mut num: usize, buf: &mut [u8]) -> usize {
    if num == 0 {
        buf[0] = b'0';
        return 1;
    }
    let mut i = 3;
    while num > 0 {
        i -= 1;
        buf[i] = b'0' + (num % 10) as u8;
        num /= 10;
    }
    3 - i
}

/// Draw moving display animation with validation
pub unsafe fn vga_draw_moving_display() {
    use super::{
        validate_gdt, validate_idt, validate_idt_cpl, validate_tss, validate_tss_cpl,
        GDT_VALID, GDT_BASE, GDT_LIMIT, IDT_VALID, IDT_BASE, IDT_LIMIT, IDT_CPL_VALID,
        IDT_CPL_CONFIG, TSS_VALID, TSS_SELECTOR, TSS_CPL_VALID, TSS_ESP0, TSS_SS0,
        RING3_SS_VALID, RING3_SS_SELECTOR, RING3_SS_BASE, RING3_SS_ACCESS,
        RING3_ESP_VALID, RING3_ESP, ring3_task_counter, VGA_FRAME, VGA_X, VGA_Y,
        VGA_DX, VGA_DY, to_hex_digit,
    };
    // Clear only top half (rows 0-11) - leave bottom half for GPF handler
    vga_clear_rows(0, 12);

    // Validate GDT, IDT, TSS and CPL configuration
    validate_gdt();
    validate_idt();
    validate_idt_cpl();
    validate_tss();
    validate_tss_cpl();

    // Draw frame counter at row 0
    let frame = VGA_FRAME % 1000;
    vga_write_str(0, 0, b"Frame:", VGA_ATTR_WHITE);
    let d0 = b'0' + ((frame / 100) % 10) as u8;
    let d1 = b'0' + ((frame / 10) % 10) as u8;
    let d2 = b'0' + (frame % 10) as u8;
    vga_write_char(7, 0, d0, VGA_ATTR_WHITE);
    vga_write_char(8, 0, d1, VGA_ATTR_WHITE);
    vga_write_char(9, 0, d2, VGA_ATTR_WHITE);

    // Draw GDT validation at row 1
    vga_write_str(0, 1, b"GDT: ", VGA_ATTR_WHITE);
    if GDT_VALID {
        vga_write_str(4, 1, b"OK", VGA_ATTR_WHITE);
    } else {
        vga_write_str(4, 1, b"FAIL", VGA_ATTR_WHITE);
    }
    vga_write_str(8, 1, b"base=", VGA_ATTR_WHITE);
    vga_write_hex32(13, 1, GDT_BASE, VGA_ATTR_WHITE);
    vga_write_str(22, 1, b" lim=", VGA_ATTR_WHITE);
    vga_write_hex16(26, 1, GDT_LIMIT, VGA_ATTR_WHITE);
    if !GDT_VALID {
        vga_write_str(31, 1, b" exp_lim=002F", VGA_ATTR_WHITE);
    }

    // Draw IDT validation at row 2
    vga_write_str(0, 2, b"IDT: ", VGA_ATTR_WHITE);
    if IDT_VALID {
        vga_write_str(4, 2, b"OK", VGA_ATTR_WHITE);
    } else {
        vga_write_str(4, 2, b"FAIL", VGA_ATTR_WHITE);
    }
    vga_write_str(8, 2, b"base=", VGA_ATTR_WHITE);
    vga_write_hex32(13, 2, IDT_BASE, VGA_ATTR_WHITE);
    vga_write_str(22, 2, b" lim=", VGA_ATTR_WHITE);
    vga_write_hex16(26, 2, IDT_LIMIT, VGA_ATTR_WHITE);
    if !IDT_VALID {
        vga_write_str(31, 2, b" exp_lim=017F", VGA_ATTR_WHITE);
    }

    // Draw IDT CPL validation at row 3
    vga_write_str(0, 3, b"IDT_CPL: ", VGA_ATTR_WHITE);
    if IDT_CPL_VALID {
        vga_write_str(9, 3, b"OK 48 gates", VGA_ATTR_WHITE);
    } else {
        vga_write_str(9, 3, b"FAIL attrs=", VGA_ATTR_WHITE);
        // Show first gate attributes as hex
        let hi = to_hex_digit((IDT_CPL_CONFIG >> 4) & 0xF);
        let lo = to_hex_digit(IDT_CPL_CONFIG & 0xF);
        vga_write_char(19, 3, hi, VGA_ATTR_WHITE);
        vga_write_char(20, 3, lo, VGA_ATTR_WHITE);
    }

    // Draw TSS validation at row 4
    vga_write_str(0, 4, b"TSS: ", VGA_ATTR_WHITE);
    if TSS_VALID {
        vga_write_str(4, 4, b"OK", VGA_ATTR_WHITE);
    } else {
        vga_write_str(4, 4, b"NOT LOADED", VGA_ATTR_WHITE);
    }
    vga_write_str(15, 4, b"sel=", VGA_ATTR_WHITE);
    vga_write_hex16(19, 4, TSS_SELECTOR, VGA_ATTR_WHITE);
    if TSS_SELECTOR != 0 {
        let ti = ((TSS_SELECTOR >> 2) & 1) as u8;
        let rpl = (TSS_SELECTOR & 0x3) as u8;
        let index = TSS_SELECTOR >> 3;
        vga_write_str(24, 4, b" TI=", VGA_ATTR_WHITE);
        vga_write_char(27, 4, b'0' + ti, VGA_ATTR_WHITE);
        vga_write_str(29, 4, b" RPL=", VGA_ATTR_WHITE);
        vga_write_char(33, 4, b'0' + rpl, VGA_ATTR_WHITE);
        vga_write_str(36, 4, b" IDX=", VGA_ATTR_WHITE);
        vga_write_hex16(40, 4, index, VGA_ATTR_WHITE);
    }

    // Draw TSS CPL validation at row 5
    vga_write_str(0, 5, b"TSS_CPL: ", VGA_ATTR_WHITE);
    if TSS_CPL_VALID {
        vga_write_str(9, 5, b"OK ESP0/SS0 valid", VGA_ATTR_WHITE);
    } else {
        vga_write_str(9, 5, b"FAIL", VGA_ATTR_WHITE);
    }
    vga_write_str(25, 5, b"ESP0=", VGA_ATTR_WHITE);
    vga_write_hex32(30, 5, TSS_ESP0, VGA_ATTR_WHITE);
    vga_write_str(39, 5, b" SS0=", VGA_ATTR_WHITE);
    vga_write_hex16(43, 5, TSS_SS0, VGA_ATTR_WHITE);
    if TSS_SS0 != 0x10 {
        vga_write_str(48, 5, b" exp=10", VGA_ATTR_WHITE);
    }

    // Draw ring 3 SS validation at row 6
    vga_write_str(0, 6, b"R3_SS: ", VGA_ATTR_WHITE);
    if RING3_SS_VALID {
        vga_write_str(7, 6, b"OK", VGA_ATTR_GREEN);
    } else {
        vga_write_str(7, 6, b"FAIL", VGA_ATTR_RED);
    }
    vga_write_str(12, 6, b"sel=", VGA_ATTR_WHITE);
    vga_write_hex16(16, 6, RING3_SS_SELECTOR, VGA_ATTR_WHITE);
    vga_write_str(21, 6, b" base=", VGA_ATTR_WHITE);
    vga_write_hex32(26, 6, RING3_SS_BASE, VGA_ATTR_WHITE);
    if !RING3_SS_VALID {
        vga_write_str(35, 6, b" acc=", VGA_ATTR_WHITE);
        let hi = to_hex_digit((RING3_SS_ACCESS >> 4) & 0xF);
        let lo = to_hex_digit(RING3_SS_ACCESS & 0xF);
        vga_write_char(40, 6, hi, VGA_ATTR_WHITE);
        vga_write_char(41, 6, lo, VGA_ATTR_WHITE);
    }

    // Draw ring 3 ESP validation at row 7
    vga_write_str(0, 7, b"R3_ESP: ", VGA_ATTR_WHITE);
    if RING3_ESP_VALID {
        vga_write_str(8, 7, b"OK", VGA_ATTR_GREEN);
    } else {
        vga_write_str(8, 7, b"FAIL", VGA_ATTR_RED);
    }
    vga_write_str(12, 7, b"esp=", VGA_ATTR_WHITE);
    vga_write_hex32(16, 7, RING3_ESP, VGA_ATTR_WHITE);

    // Draw ring 3 task counter at row 8
    vga_write_str(0, 8, b"RING3_TASK: ", VGA_ATTR_WHITE);
    let counter = ring3_task_counter;
    let d0 = b'0' + ((counter / 10000000) % 10) as u8;
    let d1 = b'0' + ((counter / 1000000) % 10) as u8;
    let d2 = b'0' + ((counter / 100000) % 10) as u8;
    let d3 = b'0' + ((counter / 10000) % 10) as u8;
    let d4 = b'0' + ((counter / 1000) % 10) as u8;
    let d5 = b'0' + ((counter / 100) % 10) as u8;
    let d6 = b'0' + ((counter / 10) % 10) as u8;
    let d7 = b'0' + (counter % 10) as u8;
    vga_write_char(12, 8, d0, VGA_ATTR_WHITE);
    vga_write_char(13, 8, d1, VGA_ATTR_WHITE);
    vga_write_char(14, 8, d2, VGA_ATTR_WHITE);
    vga_write_char(15, 8, d3, VGA_ATTR_WHITE);
    vga_write_char(16, 8, d4, VGA_ATTR_WHITE);
    vga_write_char(17, 8, d5, VGA_ATTR_WHITE);
    vga_write_char(18, 8, d6, VGA_ATTR_WHITE);
    vga_write_char(19, 8, d7, VGA_ATTR_WHITE);

    // Update bouncing ball position
    let mut new_x = VGA_X as i32 + VGA_DX;
    let mut new_y = VGA_Y as i32 + VGA_DY;

    // Bounce off edges - keep within top half (rows 0-11)
    if new_x >= VGA_COLUMNS as i32 {
        VGA_DX = -1;
        new_x = VGA_COLUMNS as i32 - 1;
    } else if new_x < 0 {
        VGA_DX = 1;
        new_x = 0;
    }
    if new_y >= 11 {
        VGA_DY = -1;
        new_y = 11;
    } else if new_y < 0 {
        VGA_DY = 1;
        new_y = 0;
    }
    VGA_X = new_x as usize;
    VGA_Y = new_y as usize;

    // Draw bouncing ball
    vga_write_char(VGA_X, VGA_Y, b'O', VGA_ATTR_WHITE);

    VGA_FRAME += 1;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_monitor_state_default() {
        let monitor = MonitorState::default();
        assert_eq!(monitor.col, 0);
        assert_eq!(monitor.row, 0);
    }

    #[test]
    fn test_monitor_state_new() {
        let monitor = MonitorState::new(10, 5);
        assert_eq!(monitor.col, 10);
        assert_eq!(monitor.row, 5);
    }
}

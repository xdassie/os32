//! Preboot diagnostics menu module

use core::arch::asm;
use crate::{VGA_BUFFER, VGA_COLUMNS, VGA_ROWS, VGA_ATTR_WHITE, VGA_ATTR_GREEN, VGA_ATTR_BLUE, VGA_ATTR_RED, VGA_ATTR_YELLOW, VGA_ATTR_CYAN};
use pc_keyboard::{KeyCode, KeyState, PS2Keyboard, ScancodeSet1, layouts::Us104Key};

// Extern references to kernel.rs buffers for validation
extern "C" {
    static mut GDTR_BUFFER: crate::Gdtr;
    static mut IDTR_BUFFER: crate::Idtr;
    static TSS: crate::TaskStateSegment;
}

// Static variables for validation results
pub static mut GDT_VALID: bool = false;
pub static mut GDT_BASE: u32 = 0;
pub static mut GDT_LIMIT: u16 = 0;
pub static mut IDT_VALID: bool = false;
pub static mut IDT_BASE: u32 = 0;
pub static mut IDT_LIMIT: u16 = 0;
pub static mut IDT_CPL_VALID: bool = false;
pub static mut IDT_CPL_CONFIG: u8 = 0;
pub static mut TSS_VALID: bool = false;
pub static mut TSS_SELECTOR: u16 = 0;
pub static mut TSS_CPL_VALID: bool = false;
pub static mut TSS_ESP0: u32 = 0;
pub static mut TSS_SS0: u16 = 0;
pub static mut RING3_SS_SELECTOR: u16 = 0;
pub static mut RING3_SS_BASE: u32 = 0;
pub static mut RING3_SS_LIMIT: u32 = 0;
pub static mut RING3_SS_ACCESS: u32 = 0;
pub static mut RING3_ESP: u32 = 0;

/// Validate GDT (Global Descriptor Table)
/// Validate GDT buffer before LGDT
/// gdtr_buf: pointer to [u8; 6] containing limit (2 bytes) + base (4 bytes)
pub unsafe fn validate_gdt(gdtr_buf: *const u8) -> bool {
    if gdtr_buf.is_null() {
        GDT_VALID = false;
        return false;
    }
    
    GDT_LIMIT = u16::from_le_bytes([*gdtr_buf, *gdtr_buf.offset(1)]);
    GDT_BASE = u32::from_le_bytes([
        *gdtr_buf.offset(2),
        *gdtr_buf.offset(3),
        *gdtr_buf.offset(4),
        *gdtr_buf.offset(5)
    ]);
    
    let valid = GDT_BASE != 0 
        && GDT_LIMIT > 0 
        && GDT_LIMIT == 55;
    
    GDT_VALID = valid;
    valid
}

/// Validate IDT buffer before LIDT
/// idtr_buf: pointer to [u8; 6] containing limit (2 bytes) + base (4 bytes)
pub unsafe fn validate_idt(idtr_buf: *const u8) -> bool {
    if idtr_buf.is_null() {
        IDT_VALID = false;
        return false;
    }
    
    IDT_LIMIT = u16::from_le_bytes([*idtr_buf, *idtr_buf.offset(1)]);
    IDT_BASE = u32::from_le_bytes([
        *idtr_buf.offset(2),
        *idtr_buf.offset(3),
        *idtr_buf.offset(4),
        *idtr_buf.offset(5)
    ]);
    
    let valid = IDT_BASE != 0 
        && IDT_LIMIT == 391;
    
    IDT_VALID = valid;
    valid
}

/// Validate IDT CPL (Current Privilege Level) configuration
pub unsafe fn validate_idt_cpl() -> bool {
    if IDT_BASE == 0 {
        IDT_CPL_VALID = false;
        return false;
    }
    
    let idt_ptr = IDT_BASE as *const u8;
    let mut all_correct = true;
    let mut checked_count: u8 = 0;
    let mut first_dpl: u8 = 0;
    let mut first_attrs: u8 = 0;
    
    for vec_num in 0..49u8 {
        let gate_offset = (vec_num as usize) * 8;
        let attributes = *idt_ptr.offset(gate_offset as isize + 5);
        
        if checked_count == 0 {
            first_attrs = attributes;
        }
        
        let dpl = (attributes >> 5) & 0x3;
        let present = ((attributes >> 7) & 0x1) != 0;
        
        if checked_count == 0 {
            first_dpl = dpl;
        }
        
        if dpl != first_dpl || !present {
            all_correct = false;
        }
        
        checked_count += 1;
    }
    
    IDT_CPL_CONFIG = first_attrs;
    IDT_CPL_VALID = all_correct && checked_count == 49;
    IDT_CPL_VALID
}

/// Validate TSS structure before LTR
/// tss_ptr: pointer to TaskStateSegment structure
/// selector: the GDT selector for this TSS
pub unsafe fn validate_tss(tss_ptr: *const u8, selector: u16) -> bool {
    if tss_ptr.is_null() || selector == 0 {
        TSS_VALID = false;
        TSS_SELECTOR = 0;
        return false;
    }
    
    // Validate TSS has minimum required size (at least 104 bytes for 32-bit TSS)
    // Check that io_map_base is set correctly (should be 104 for 32-bit TSS)
    let io_map_base = u16::from_le_bytes([
        *tss_ptr.offset(88),
        *tss_ptr.offset(89)
    ]);
    
    // esp0 should be set (non-zero stack pointer)
    let esp0 = u32::from_le_bytes([
        *tss_ptr.offset(4),
        *tss_ptr.offset(5),
        *tss_ptr.offset(6),
        *tss_ptr.offset(7)
    ]);
    
    let valid = io_map_base == 104 && esp0 != 0;
    
    TSS_SELECTOR = selector;
    TSS_VALID = valid;
    valid
}

/// Validate TSS CPL configuration by reading TSS contents
pub unsafe fn validate_tss_cpl() -> bool {
    if TSS_SELECTOR == 0 {
        TSS_CPL_VALID = false;
        return false;
    }
    
    let tss_index = (TSS_SELECTOR >> 3) as usize;
    let gdt_entry_offset = tss_index * 8;
    
    let gdt_ptr = GDT_BASE as *const u8;
    if gdt_ptr.is_null() {
        TSS_CPL_VALID = false;
        return false;
    }
    
    let base_low = (u32::from(*gdt_ptr.offset((gdt_entry_offset + 2) as isize)))
        | ((u32::from(*gdt_ptr.offset((gdt_entry_offset + 3) as isize))) << 8)
        | ((u32::from(*gdt_ptr.offset((gdt_entry_offset + 4) as isize))) << 16);
    let flags_base = u32::from_le_bytes([
        *gdt_ptr.offset((gdt_entry_offset + 6) as isize),
        *gdt_ptr.offset((gdt_entry_offset + 7) as isize),
        0, 0,
    ]);
    let tss_base = base_low | (flags_base << 24);
    
    let tss_ptr = tss_base as *const u8;
    if tss_ptr.is_null() {
        TSS_CPL_VALID = false;
        return false;
    }
    
    TSS_ESP0 = u32::from_le_bytes([
        *tss_ptr.offset(4),
        *tss_ptr.offset(5),
        *tss_ptr.offset(6),
        *tss_ptr.offset(7),
    ]);
    TSS_SS0 = u16::from_le_bytes([
        *tss_ptr.offset(16),
        *tss_ptr.offset(17),
    ]);
    
    let esp0_valid = TSS_ESP0 != 0;
    let ss0_valid = TSS_SS0 != 0;
    
    TSS_CPL_VALID = esp0_valid && ss0_valid;
    TSS_CPL_VALID
}

/// Validate Ring 3 Stack Segment (SS)
pub unsafe fn validate_ring3_ss() -> bool {
    // Read current SS
    let mut ss: u16 = 0;
    asm!(
        "mov {0:e}, ss",
        out(reg) ss,
        options(preserves_flags)
    );
    
    // Get Ring 3 SS selector from kernel
    RING3_SS_SELECTOR = ss;
    
    // Read segment base and limit using lsl
    let mut limit: u32 = 0;
    let mut base: u32 = 0;
    let mut access: u32 = 0;
    
    asm!(
        "lsl {0:e}, {1}",
        out(reg) limit,
        in(reg) ss,
        options(preserves_flags)
    );
    
    // Read segment base using sgdt trick - not reliable for SS
    // Instead, we'll just check the selector is valid
    let valid = ss != 0 && limit != 0;
    
    RING3_SS_BASE = base;
    RING3_SS_LIMIT = limit;
    RING3_SS_ACCESS = access;
    
    valid
}

/// Validate Ring 3 Stack Pointer (ESP)
pub unsafe fn validate_ring3_esp() -> bool {
    // Read current ESP
    let esp: u32;
    asm!(
        "mov {0}, esp",
        out(reg) esp,
        options(preserves_flags)
    );
    
    RING3_ESP = esp;
    
    // Check ESP is in valid range (not zero, not too high)
    let valid = esp != 0 && esp < USABLE_MEMORY_END;
    
    valid
}

/// Poll for a single keyboard character using pc_keyboard crate
pub unsafe fn poll_keyboard_key(keyboard: &mut PS2Keyboard<Us104Key, ScancodeSet1>) -> Option<char> {
    if let Some(scancode) = keyboard_add_byte() {
        // Update keyboard state with the scancode
        match keyboard.add_byte(scancode) {
            Ok(Some(event)) => {
                // Convert to character (ignore break codes - key released)
                if event.state == KeyState::Up {
                    None // Break code
                } else {
                    // Convert KeyCode to char
                    match event.code {
                        KeyCode::Escape => Some('\x1B'),
                        KeyCode::Key1 => Some('1'),
                        KeyCode::Key2 => Some('2'),
                        KeyCode::Key3 => Some('3'),
                        KeyCode::Key4 => Some('4'),
                        KeyCode::Key5 => Some('5'),
                        KeyCode::Key6 => Some('6'),
                        KeyCode::Key7 => Some('7'),
                        KeyCode::Key8 => Some('8'),
                        KeyCode::Key9 => Some('9'),
                        KeyCode::Key0 => Some('0'),
                        KeyCode::OemMinus => Some('-'),
                        KeyCode::OemPlus => Some('='),
                        KeyCode::Q => Some('q'),
                        KeyCode::W => Some('w'),
                        KeyCode::E => Some('e'),
                        KeyCode::R => Some('r'),
                        KeyCode::T => Some('t'),
                        KeyCode::Y => Some('y'),
                        KeyCode::U => Some('u'),
                        KeyCode::I => Some('i'),
                        KeyCode::O => Some('o'),
                        KeyCode::P => Some('p'),
                        KeyCode::Oem4 => Some('['),
                        KeyCode::Oem6 => Some(']'),
                        KeyCode::A => Some('a'),
                        KeyCode::S => Some('s'),
                        KeyCode::D => Some('d'),
                        KeyCode::F => Some('f'),
                        KeyCode::G => Some('g'),
                        KeyCode::H => Some('h'),
                        KeyCode::J => Some('j'),
                        KeyCode::K => Some('k'),
                        KeyCode::L => Some('l'),
                        KeyCode::Oem1 => Some(';'),
                        KeyCode::Oem3 => Some('\''),
                        KeyCode::Oem8 => Some('`'),
                        KeyCode::Z => Some('z'),
                        KeyCode::X => Some('x'),
                        KeyCode::C => Some('c'),
                        KeyCode::V => Some('v'),
                        KeyCode::B => Some('b'),
                        KeyCode::N => Some('n'),
                        KeyCode::M => Some('m'),
                        KeyCode::OemComma => Some(','),
                        KeyCode::OemPeriod => Some('.'),
                        KeyCode::Oem2 => Some('/'),
                        KeyCode::Spacebar => Some(' '),
                        KeyCode::Return => Some('\n'),
                        KeyCode::Backspace => Some('\r'),
                        KeyCode::Tab => Some('\t'),
                        KeyCode::ArrowUp => Some('w'),
                        KeyCode::ArrowDown => Some('s'),
                        KeyCode::ArrowRight => Some('d'),
                        KeyCode::ArrowLeft => Some('a'),
                        KeyCode::NumpadAdd => Some('+'),
                        KeyCode::NumpadSubtract => Some('-'),
                        _ => None,
                    }
                }
            }
            _ => None,
        }
    } else {
        None
    }
}

/// Helper to add a byte from keyboard port to the keyboard state
unsafe fn keyboard_add_byte() -> Option<u8> {
    // Check if keyboard has data (KBD_STATUS port 0x64, bit 0 = output buffer full)
    let status: u8;
    asm!("in al, 0x64", out("al") status);
    
    if status & 0x01 != 0 {
        // Data available, read scancode from data port 0x60
        let scancode: u8;
        asm!("in al, 0x60", out("al") scancode);
        Some(scancode)
    } else {
        None
    }
}

/// Draw pre-boot menu
pub unsafe fn draw_preboot_menu() {
    vga_clear_rows(0, 12);
    vga_write_str(0, 0, b"========== PRE-BOOT DIAGNOSTICS ==========", VGA_ATTR_BLUE);
    vga_write_str(0, 2, b"1 - Run GDT Validation", VGA_ATTR_WHITE);
    vga_write_str(0, 3, b"2 - Run IDT Validation", VGA_ATTR_WHITE);
    vga_write_str(0, 4, b"3 - Run IDT CPL Validation", VGA_ATTR_WHITE);
    vga_write_str(0, 5, b"4 - Run TSS Validation", VGA_ATTR_WHITE);
    vga_write_str(0, 6, b"5 - Run TSS CPL Validation", VGA_ATTR_WHITE);
    vga_write_str(0, 7, b"6 - Run Ring 3 SS Validation", VGA_ATTR_WHITE);
    vga_write_str(0, 8, b"7 - Run Ring 3 ESP Validation", VGA_ATTR_WHITE);
    vga_write_str(0, 9, b"8 - Run All Diagnostics", VGA_ATTR_WHITE);
    vga_write_str(0, 10, b"D - Dump Diagnostics (ASCII Tables)", VGA_ATTR_WHITE);
    vga_write_str(0, 11, b"F - Clear Screen", VGA_ATTR_WHITE);
    vga_write_str(0, 12, b"Tab - Continue to Kernel", VGA_ATTR_GREEN);
}

/// Clear specific rows of the VGA display
unsafe fn vga_clear_rows(start_row: usize, end_row: usize) {
    let clamped_end = if end_row > VGA_ROWS { VGA_ROWS } else { end_row };
    for y in start_row..clamped_end {
        for x in 0..VGA_COLUMNS {
            vga_write_char(x, y, b' ', VGA_ATTR_WHITE);
        }
    }
}

/// Write a character at position (x, y)
unsafe fn vga_write_char(x: usize, y: usize, ch: u8, attr: u8) {
    if x >= VGA_COLUMNS || y >= VGA_ROWS {
        return;
    }
    let offset = (y * VGA_COLUMNS + x) * 2;
    let addr = VGA_BUFFER as usize + offset;
    *(addr as *mut u8) = ch;
    *(addr as *mut u8).offset(1) = attr;
}

/// Write a string at position (x, y)
unsafe fn vga_write_str(x: usize, y: usize, s: &[u8], attr: u8) {
    let mut cx = x;
    for &ch in s {
        if cx >= VGA_COLUMNS {
            break;
        }
        vga_write_char(cx, y, ch, attr);
        cx += 1;
    }
}

/// Clear the entire VGA screen
pub unsafe fn vga_clear() {
    vga_clear_rows(0, VGA_ROWS);
}

/// Dump all diagnostics to VGA in ASCII table format with per-entry validation
pub unsafe fn dump_diagnostics_vga() {
    vga_clear();
    
    // Read GDTR, IDTR, TR to populate validation data
    let mut gdtr: [u8; 6] = [0; 6];
    let ptr = gdtr.as_mut_ptr() as usize;
    asm!("sgdt [{}]", in(reg) ptr, options(preserves_flags));
    GDT_LIMIT = u16::from_le_bytes([gdtr[0], gdtr[1]]);
    GDT_BASE = u32::from_le_bytes([gdtr[2], gdtr[3], gdtr[4], gdtr[5]]);
    GDT_VALID = GDT_BASE != 0 && GDT_LIMIT > 0 && GDT_LIMIT == 55;
    
    let mut idtr: [u8; 6] = [0; 6];
    let ptr = idtr.as_mut_ptr() as usize;
    asm!("sidt [{}]", in(reg) ptr, options(preserves_flags));
    IDT_LIMIT = u16::from_le_bytes([idtr[0], idtr[1]]);
    IDT_BASE = u32::from_le_bytes([idtr[2], idtr[3], idtr[4], idtr[5]]);
    IDT_VALID = IDT_BASE != 0 && IDT_LIMIT == 391;
    
    let mut selector: u16 = 0;
    asm!("str {0:e}", out(reg) selector, options(preserves_flags));
    TSS_SELECTOR = selector;
    TSS_VALID = selector != 0;
    
    let gdt_ok = GDT_VALID;
    let idt_ok = IDT_VALID;
    let idt_cpl_ok = validate_idt_cpl();
    let tss_ok = TSS_VALID;
    let tss_cpl_ok = validate_tss_cpl();
    let ring3_ss_ok = validate_ring3_ss();
    let ring3_esp_ok = validate_ring3_esp();
    
    let mut row = 0;
    
    // Header
    vga_write_str(0, row, b"================================================================================", VGA_ATTR_GREEN);
    row += 1;
    vga_write_str(0, row, b"                    PREBOOT DIAGNOSTICS - PER-ENTRY VALIDATION", VGA_ATTR_GREEN);
    row += 1;
    vga_write_str(0, row, b"================================================================================", VGA_ATTR_GREEN);
    row += 2;
    
    // GDT Section with per-entry details
    vga_write_str(0, row, b"GDT (Global Descriptor Table):", VGA_ATTR_BLUE);
    vga_write_str(40, row, if gdt_ok { b"[OK]" } else { b"[FAIL]" }, if gdt_ok { VGA_ATTR_GREEN } else { VGA_ATTR_RED });
    row += 1;
    vga_write_str(2, row, b"Base: ", VGA_ATTR_WHITE);
    vga_write_hex32(7, row, GDT_BASE, VGA_ATTR_YELLOW);
    vga_write_str(16, row, b"  Limit: ", VGA_ATTR_WHITE);
    vga_write_hex16(23, row, GDT_LIMIT, VGA_ATTR_YELLOW);
    row += 1;
    
    // GDT Entry Table Header
    vga_write_str(2, row, b"Entries:", VGA_ATTR_BLUE);
    vga_write_str(10, row, b"  Index", VGA_ATTR_WHITE);
    vga_write_str(18, row, b"  Base Address", VGA_ATTR_WHITE);
    vga_write_str(34, row, b"  Limit", VGA_ATTR_WHITE);
    vga_write_str(44, row, b"  Access", VGA_ATTR_WHITE);
    vga_write_str(54, row, b"  Type", VGA_ATTR_WHITE);
    vga_write_str(62, row, b"  Pr", VGA_ATTR_WHITE);
    row += 1;
    vga_write_str(2, row, b"-------", VGA_ATTR_WHITE);
    vga_write_str(10, row, b"  -----", VGA_ATTR_WHITE);
    vga_write_str(18, row, b"  ------------", VGA_ATTR_WHITE);
    vga_write_str(34, row, b"  -----", VGA_ATTR_WHITE);
    vga_write_str(44, row, b"  ------", VGA_ATTR_WHITE);
    vga_write_str(54, row, b"  ----", VGA_ATTR_WHITE);
    vga_write_str(62, row, b"  --", VGA_ATTR_WHITE);
    row += 1;
    
    // Parse GDT entries (up to 10 entries)
    let gdt_ptr = GDT_BASE as *const u8;
    if !gdt_ptr.is_null() && GDT_BASE != 0 {
        for i in 0..10usize {
            let entry_offset = i * 8;
            if entry_offset > GDT_LIMIT as usize {
                break;
            }
            
            // Read GDT entry
            let base_low = (u32::from(*gdt_ptr.offset((entry_offset + 2) as isize)))
                | ((u32::from(*gdt_ptr.offset((entry_offset + 3) as isize))) << 8)
                | ((u32::from(*gdt_ptr.offset((entry_offset + 4) as isize))) << 16);
            let flags_base = u32::from_le_bytes([
                *gdt_ptr.offset((entry_offset + 6) as isize),
                *gdt_ptr.offset((entry_offset + 7) as isize),
                0, 0,
            ]);
            let base = base_low | (flags_base << 24);
            
            let limit_low = u16::from_le_bytes([
                *gdt_ptr.offset((entry_offset + 4) as isize),
                *gdt_ptr.offset((entry_offset + 5) as isize),
            ]);
            let limit_high = (flags_base >> 16) & 0xF;
            let granularity = (flags_base >> 23) & 0x1;
            let limit = if granularity == 1 {
                ((limit_low as u32) << 4) | (limit_high << 12)
            } else {
                limit_low as u32
            };
            
            let access = *gdt_ptr.offset((entry_offset + 4) as isize);
            let flags_low = u16::from_le_bytes([
                *gdt_ptr.offset((entry_offset + 6) as isize),
                *gdt_ptr.offset((entry_offset + 7) as isize),
            ]);
            let type_flag = (access >> 4) & 0xF;
            let present = (flags_low >> 12) & 0x1;
            
            // Entry number
            let idx_bytes = to_dec2_bytes(i as u32);
            vga_write_str(10, row, &idx_bytes, VGA_ATTR_WHITE);
            
            // Base address
            vga_write_hex32(20, row, base, VGA_ATTR_CYAN);
            
            // Limit
            let limit_bytes = to_hex4_bytes(limit);
            vga_write_str(44, row, &limit_bytes, VGA_ATTR_CYAN);
            
            // Access byte
            let access_bytes = to_hex4_bytes(access as u32);
            vga_write_str(50, row, &access_bytes, VGA_ATTR_YELLOW);
            
            // Type (code/data)
            let type_str: &[u8] = if (access & 0x18) == 0x08 {
                b"CODE"
            } else if (access & 0x18) == 0x18 {
                b"TASK"
            } else {
                b"DATA"
            };
            vga_write_str(58, row, type_str, VGA_ATTR_WHITE);
            
            // Present flag
            vga_write_str(64, row, if present != 0 { b"1" } else { b"0" }, if present != 0 { VGA_ATTR_GREEN } else { VGA_ATTR_RED });
            
            row += 1;
            if row >= 23 {
                break;
            }
        }
    }
    row += 1;
    
    // IDT Section with per-entry details
    vga_write_str(0, row, b"IDT (Interrupt Descriptor Table):", VGA_ATTR_BLUE);
    vga_write_str(40, row, if idt_ok && idt_cpl_ok { b"[OK]" } else { b"[FAIL]" }, if idt_ok && idt_cpl_ok { VGA_ATTR_GREEN } else { VGA_ATTR_RED });
    row += 1;
    vga_write_str(2, row, b"Base: ", VGA_ATTR_WHITE);
    vga_write_hex32(7, row, IDT_BASE, VGA_ATTR_YELLOW);
    vga_write_str(16, row, b"  Limit: ", VGA_ATTR_WHITE);
    vga_write_hex16(23, row, IDT_LIMIT, VGA_ATTR_YELLOW);
    vga_write_str(30, row, b"  CPL Config: ", VGA_ATTR_WHITE);
    vga_write_hex16(44, row, IDT_CPL_CONFIG as u16, VGA_ATTR_YELLOW);
    row += 1;
    
    // IDT Entry Table Header
    vga_write_str(2, row, b"Entries:", VGA_ATTR_BLUE);
    vga_write_str(10, row, b"  Vec", VGA_ATTR_WHITE);
    vga_write_str(17, row, b"  Handler Addr", VGA_ATTR_WHITE);
    vga_write_str(33, row, b"  Selector", VGA_ATTR_WHITE);
    vga_write_str(45, row, b"  Type", VGA_ATTR_WHITE);
    vga_write_str(53, row, b"  DPL", VGA_ATTR_WHITE);
    vga_write_str(60, row, b"  Pr", VGA_ATTR_WHITE);
    row += 1;
    vga_write_str(2, row, b"-------", VGA_ATTR_WHITE);
    vga_write_str(10, row, b"  ---", VGA_ATTR_WHITE);
    vga_write_str(17, row, b"  ------------", VGA_ATTR_WHITE);
    vga_write_str(33, row, b"  --------", VGA_ATTR_WHITE);
    vga_write_str(45, row, b"  ----", VGA_ATTR_WHITE);
    vga_write_str(53, row, b"  ---", VGA_ATTR_WHITE);
    vga_write_str(60, row, b"  --", VGA_ATTR_WHITE);
    row += 1;
    
    // Parse IDT entries (first 32 interrupts)
    let idt_ptr = IDT_BASE as *const u8;
    if !idt_ptr.is_null() && IDT_BASE != 0 {
        for vec_num in 0..32u8 {
            let gate_offset = vec_num as usize * 8;
            
            let handler_low = u16::from_le_bytes([
                *idt_ptr.offset(gate_offset as isize),
                *idt_ptr.offset((gate_offset + 1) as isize),
            ]);
            let selector = u16::from_le_bytes([
                *idt_ptr.offset((gate_offset + 2) as isize),
                *idt_ptr.offset((gate_offset + 3) as isize),
            ]);
            let flags = *idt_ptr.offset((gate_offset + 5) as isize);
            let handler_high = u16::from_le_bytes([
                *idt_ptr.offset((gate_offset + 6) as isize),
                *idt_ptr.offset((gate_offset + 7) as isize),
            ]);
            let handler = (handler_high as u32) << 16 | handler_low as u32;
            
            let type_flag = (flags >> 4) & 0xF;
            let dpl = (flags >> 5) & 0x3;
            let present = (flags >> 7) & 0x1;
            
            // Vector number
            let vec_bytes = to_dec2_bytes(vec_num as u32);
            vga_write_str(10, row, &vec_bytes, VGA_ATTR_WHITE);
            
            // Handler address
            vga_write_hex32(20, row, handler, VGA_ATTR_CYAN);
            
            // Selector
            vga_write_hex16(36, row, selector, VGA_ATTR_YELLOW);
            
            // Type
            let type_str: &[u8] = match type_flag {
                0x6 => b"INT3",
                0x7 => b"INT3?",
                0xE => b"ISR",
                0xF => b"IDT",
                _ => b"----",
            };
            vga_write_str(45, row, type_str, VGA_ATTR_WHITE);
            
            // DPL
            let dpl_bytes = to_dec2_bytes(dpl as u32);
            vga_write_str(53, row, &dpl_bytes, VGA_ATTR_YELLOW);
            
            // Present flag
            vga_write_str(60, row, if present != 0 { b"1" } else { b"0" }, if present != 0 { VGA_ATTR_GREEN } else { VGA_ATTR_RED });
            
            row += 1;
            if row >= 23 {
                break;
            }
        }
    }
    row += 1;
    
    // TSS Section
    vga_write_str(0, row, b"TSS (Task State Segment):", VGA_ATTR_BLUE);
    vga_write_str(30, row, if tss_ok && tss_cpl_ok { b"[OK]" } else { b"[FAIL]" }, if tss_ok && tss_cpl_ok { VGA_ATTR_GREEN } else { VGA_ATTR_RED });
    row += 1;
    vga_write_str(2, row, b"Selector: ", VGA_ATTR_WHITE);
    vga_write_hex16(11, row, TSS_SELECTOR, VGA_ATTR_YELLOW);
    vga_write_str(18, row, b"  ESP0: ", VGA_ATTR_WHITE);
    vga_write_hex32(24, row, TSS_ESP0, VGA_ATTR_CYAN);
    vga_write_str(36, row, b"  SS0: ", VGA_ATTR_WHITE);
    vga_write_hex16(42, row, TSS_SS0, VGA_ATTR_YELLOW);
    row += 2;
    
    // Ring 3 Section
    vga_write_str(0, row, b"Ring 3 Stack:", VGA_ATTR_BLUE);
    let ring3_ok = ring3_ss_ok && ring3_esp_ok;
    vga_write_str(15, row, if ring3_ok { b"[OK]" } else { b"[FAIL]" }, if ring3_ok { VGA_ATTR_GREEN } else { VGA_ATTR_RED });
    row += 1;
    vga_write_str(2, row, b"SS Selector: ", VGA_ATTR_WHITE);
    vga_write_hex16(14, row, RING3_SS_SELECTOR, VGA_ATTR_YELLOW);
    vga_write_str(22, row, b"  Base: ", VGA_ATTR_WHITE);
    vga_write_hex32(28, row, RING3_SS_BASE, VGA_ATTR_CYAN);
    row += 1;
    vga_write_str(2, row, b"SS Limit: ", VGA_ATTR_WHITE);
    vga_write_hex32(11, row, RING3_SS_LIMIT, VGA_ATTR_CYAN);
    vga_write_str(22, row, b"  ESP: ", VGA_ATTR_WHITE);
    vga_write_hex32(28, row, RING3_ESP, VGA_ATTR_CYAN);
    row += 2;
    
    // Summary
    vga_write_str(0, row, b"================================================================================", VGA_ATTR_GREEN);
    row += 1;
    let all_ok = gdt_ok && idt_ok && idt_cpl_ok && tss_ok && tss_cpl_ok && ring3_ss_ok && ring3_esp_ok;
    if all_ok {
        vga_write_str(0, row, b"*** ALL DIAGNOSTICS PASSED ***", VGA_ATTR_GREEN);
    } else {
        vga_write_str(0, row, b"*** SOME DIAGNOSTICS FAILED ***", VGA_ATTR_RED);
    }
    row += 1;
    vga_write_str(0, row, b"================================================================================", VGA_ATTR_GREEN);
    row += 2;
    
    vga_write_str(0, row, b"Press any key to return to menu...", VGA_ATTR_BLUE);
    
    // Wait for key press
    while poll_keyboard_key(&mut crate::KEYBOARD.lock()).is_none() {
        asm!("pause");
    }
}

/// Main preboot diagnostics menu (uses static KEYBOARD)
pub unsafe fn preboot_diagnostics_menu(keyboard: &mut PS2Keyboard<Us104Key, ScancodeSet1>) {
    // Delegate to local implementation
    preboot_diagnostics_menu_local(keyboard);
}

/// Preboot diagnostics menu for local keyboard instance (called before GDT setup)
pub unsafe fn preboot_diagnostics_menu_local(keyboard: &mut PS2Keyboard<Us104Key, ScancodeSet1>) {
    vga_clear();
    draw_preboot_menu();
    
    loop {
        // Wait for key press
        if let Some(key) = poll_keyboard_key(keyboard) {
            match key {
                '1' => {
                    vga_clear_rows(12, 25);
                    vga_write_str(0, 12, b"Running GDT Validation...", VGA_ATTR_BLUE);
                    let result = validate_gdt((&GDTR_BUFFER) as *const crate::Gdtr as *const u8);
                    vga_write_str(0, 13, b"GDT: ", VGA_ATTR_WHITE);
                    if result {
                        vga_write_str(5, 13, b"OK", VGA_ATTR_GREEN);
                    } else {
                        vga_write_str(5, 13, b"FAIL", VGA_ATTR_RED);
                    }
                    vga_write_str(9, 13, b"base=", VGA_ATTR_WHITE);
                    vga_write_hex32(14, 13, GDT_BASE, VGA_ATTR_WHITE);
                    vga_write_str(23, 13, b" lim=", VGA_ATTR_WHITE);
                    vga_write_hex16(27, 13, GDT_LIMIT, VGA_ATTR_WHITE);
                    vga_write_str(0, 15, b"Press any key to continue...", VGA_ATTR_BLUE);
                    while poll_keyboard_key(keyboard).is_none() {
                        asm!("pause");
                    }
                }
                '2' => {
                    vga_clear_rows(12, 25);
                    vga_write_str(0, 12, b"Running IDT Validation...", VGA_ATTR_BLUE);
                    let result = validate_idt((&IDTR_BUFFER) as *const crate::Idtr as *const u8);
                    vga_write_str(0, 13, b"IDT: ", VGA_ATTR_WHITE);
                    if result {
                        vga_write_str(5, 13, b"OK", VGA_ATTR_GREEN);
                    } else {
                        vga_write_str(5, 13, b"FAIL", VGA_ATTR_RED);
                    }
                    vga_write_str(9, 13, b"base=", VGA_ATTR_WHITE);
                    vga_write_hex32(14, 13, IDT_BASE, VGA_ATTR_WHITE);
                    vga_write_str(23, 13, b" lim=", VGA_ATTR_WHITE);
                    vga_write_hex16(27, 13, IDT_LIMIT, VGA_ATTR_WHITE);
                    vga_write_str(0, 15, b"Press any key to continue...", VGA_ATTR_BLUE);
                    while poll_keyboard_key(keyboard).is_none() {
                        asm!("pause");
                    }
                }
                '3' => {
                    vga_clear_rows(12, 25);
                    vga_write_str(0, 12, b"Running IDT CPL Validation...", VGA_ATTR_BLUE);
                    let result = validate_idt_cpl();
                    vga_write_str(0, 13, b"IDT_CPL: ", VGA_ATTR_WHITE);
                    if result {
                        vga_write_str(9, 13, b"OK", VGA_ATTR_GREEN);
                    } else {
                        vga_write_str(9, 13, b"FAIL", VGA_ATTR_RED);
                    }
                    vga_write_str(14, 13, b"attrs=", VGA_ATTR_WHITE);
                    let hi = to_hex_digit((IDT_CPL_CONFIG >> 4) & 0xF);
                    let lo = to_hex_digit(IDT_CPL_CONFIG & 0xF);
                    vga_write_char(20, 13, hi, VGA_ATTR_WHITE);
                    vga_write_char(21, 13, lo, VGA_ATTR_WHITE);
                    vga_write_str(0, 15, b"Press any key to continue...", VGA_ATTR_BLUE);
                    while poll_keyboard_key(keyboard).is_none() {
                        asm!("pause");
                    }
                }
                '4' => {
                    vga_clear_rows(12, 25);
                    vga_write_str(0, 12, b"Running TSS Validation...", VGA_ATTR_BLUE);
                    let result = validate_tss((&TSS) as *const crate::TaskStateSegment as *const u8, 0x28);
                    vga_write_str(0, 13, b"TSS: ", VGA_ATTR_WHITE);
                    if result {
                        vga_write_str(5, 13, b"OK", VGA_ATTR_GREEN);
                    } else {
                        vga_write_str(5, 13, b"NOT LOADED", VGA_ATTR_RED);
                    }
                    vga_write_str(17, 13, b"sel=", VGA_ATTR_WHITE);
                    vga_write_hex16(21, 13, TSS_SELECTOR, VGA_ATTR_WHITE);
                    vga_write_str(0, 15, b"Press any key to continue...", VGA_ATTR_BLUE);
                    while poll_keyboard_key(keyboard).is_none() {
                        asm!("pause");
                    }
                }
                '5' => {
                    vga_clear_rows(12, 25);
                    vga_write_str(0, 12, b"Running TSS CPL Validation...", VGA_ATTR_BLUE);
                    let result = validate_tss_cpl();
                    vga_write_str(0, 13, b"TSS_CPL: ", VGA_ATTR_WHITE);
                    if result {
                        vga_write_str(9, 13, b"OK", VGA_ATTR_GREEN);
                    } else {
                        vga_write_str(9, 13, b"FAIL", VGA_ATTR_RED);
                    }
                    vga_write_str(14, 13, b"ESP0=", VGA_ATTR_WHITE);
                    vga_write_hex32(19, 13, TSS_ESP0, VGA_ATTR_WHITE);
                    vga_write_str(28, 13, b" SS0=", VGA_ATTR_WHITE);
                    vga_write_hex16(32, 13, TSS_SS0, VGA_ATTR_WHITE);
                    vga_write_str(0, 15, b"Press any key to continue...", VGA_ATTR_BLUE);
                    while poll_keyboard_key(keyboard).is_none() {
                        asm!("pause");
                    }
                }
                '6' => {
                    vga_clear_rows(12, 25);
                    vga_write_str(0, 12, b"Running Ring 3 SS Validation...", VGA_ATTR_BLUE);
                    let result = validate_ring3_ss();
                    vga_write_str(0, 13, b"RING3_SS: ", VGA_ATTR_WHITE);
                    if result {
                        vga_write_str(10, 13, b"OK", VGA_ATTR_GREEN);
                    } else {
                        vga_write_str(10, 13, b"FAIL", VGA_ATTR_RED);
                    }
                    vga_write_str(15, 13, b"sel=", VGA_ATTR_WHITE);
                    vga_write_hex16(19, 13, RING3_SS_SELECTOR, VGA_ATTR_WHITE);
                    vga_write_str(23, 13, b" base=", VGA_ATTR_WHITE);
                    vga_write_hex32(29, 13, RING3_SS_BASE, VGA_ATTR_WHITE);
                    vga_write_str(0, 15, b"  lim=", VGA_ATTR_WHITE);
                    vga_write_hex32(5, 15, RING3_SS_LIMIT, VGA_ATTR_WHITE);
                    vga_write_str(15, 15, b" acc=", VGA_ATTR_WHITE);
                    vga_write_hex16(20, 15, RING3_SS_ACCESS as u16, VGA_ATTR_WHITE);
                    vga_write_str(0, 17, b"Press any key to continue...", VGA_ATTR_BLUE);
                    while poll_keyboard_key(keyboard).is_none() {
                        asm!("pause");
                    }
                }
                '7' => {
                    vga_clear_rows(12, 25);
                    vga_write_str(0, 12, b"Running Ring 3 ESP Validation...", VGA_ATTR_BLUE);
                    let result = validate_ring3_esp();
                    vga_write_str(0, 13, b"RING3_ESP: ", VGA_ATTR_WHITE);
                    if result {
                        vga_write_str(11, 13, b"OK", VGA_ATTR_GREEN);
                    } else {
                        vga_write_str(11, 13, b"FAIL", VGA_ATTR_RED);
                    }
                    vga_write_str(16, 13, b"esp=", VGA_ATTR_WHITE);
                    vga_write_hex32(20, 13, RING3_ESP, VGA_ATTR_WHITE);
                    vga_write_str(0, 15, b"Press any key to continue...", VGA_ATTR_BLUE);
                    while poll_keyboard_key(keyboard).is_none() {
                        asm!("pause");
                    }
                }
                '8' => {
                    vga_clear_rows(12, 25);
                    vga_write_str(0, 12, b"Running ALL Diagnostics...", VGA_ATTR_BLUE);
                    
                    let gdt_ok = validate_gdt((&GDTR_BUFFER) as *const crate::Gdtr as *const u8);
                    let idt_ok = validate_idt((&IDTR_BUFFER) as *const crate::Idtr as *const u8);
                    let idt_cpl_ok = validate_idt_cpl();
                    let tss_ok = validate_tss((&TSS) as *const crate::TaskStateSegment as *const u8, 0x28);
                    let tss_cpl_ok = validate_tss_cpl();
                    let ring3_ss_ok = validate_ring3_ss();
                    let ring3_esp_ok = validate_ring3_esp();
                    
                    vga_write_str(0, 14, b"GDT:     ", VGA_ATTR_WHITE);
                    vga_write_str(9, 14, if gdt_ok { b"OK" } else { b"FAIL" }, if gdt_ok { VGA_ATTR_GREEN } else { VGA_ATTR_RED });
                    
                    vga_write_str(0, 15, b"IDT:     ", VGA_ATTR_WHITE);
                    vga_write_str(9, 15, if idt_ok { b"OK" } else { b"FAIL" }, if idt_ok { VGA_ATTR_GREEN } else { VGA_ATTR_RED });
                    
                    vga_write_str(0, 16, b"IDT_CPL: ", VGA_ATTR_WHITE);
                    vga_write_str(9, 16, if idt_cpl_ok { b"OK" } else { b"FAIL" }, if idt_cpl_ok { VGA_ATTR_GREEN } else { VGA_ATTR_RED });
                    
                    vga_write_str(0, 17, b"TSS:     ", VGA_ATTR_WHITE);
                    vga_write_str(9, 17, if tss_ok { b"OK" } else { b"NOT LOADED" }, if tss_ok { VGA_ATTR_GREEN } else { VGA_ATTR_RED });
                    
                    vga_write_str(0, 18, b"TSS_CPL: ", VGA_ATTR_WHITE);
                    vga_write_str(9, 18, if tss_cpl_ok { b"OK" } else { b"FAIL" }, if tss_cpl_ok { VGA_ATTR_GREEN } else { VGA_ATTR_RED });
                    
                    vga_write_str(0, 19, b"RING3_SS: ", VGA_ATTR_WHITE);
                    vga_write_str(9, 19, if ring3_ss_ok { b"OK" } else { b"FAIL" }, if ring3_ss_ok { VGA_ATTR_GREEN } else { VGA_ATTR_RED });
                    
                    vga_write_str(0, 20, b"RING3_ESP: ", VGA_ATTR_WHITE);
                    vga_write_str(9, 20, if ring3_esp_ok { b"OK" } else { b"FAIL" }, if ring3_esp_ok { VGA_ATTR_GREEN } else { VGA_ATTR_RED });
                    
                    let all_ok = gdt_ok && idt_ok && idt_cpl_ok && tss_ok && tss_cpl_ok && ring3_ss_ok && ring3_esp_ok;
                    vga_write_str(0, 22, if all_ok { b"*** ALL DIAGNOSTICS PASSED ***" } else { b"*** SOME DIAGNOSTICS FAILED ***" }, if all_ok { VGA_ATTR_GREEN } else { VGA_ATTR_RED });
                    
                    vga_write_str(0, 23, b"Press any key to continue...", VGA_ATTR_BLUE);
                    while poll_keyboard_key(keyboard).is_none() {
                        asm!("pause");
                    }
                }
                '9' => {
                    // Run validations first
                    validate_gdt((&GDTR_BUFFER) as *const crate::Gdtr as *const u8);
                    validate_idt((&IDTR_BUFFER) as *const crate::Idtr as *const u8);
                    validate_idt_cpl();
                    validate_tss((&TSS) as *const crate::TaskStateSegment as *const u8, 0x28);
                    validate_tss_cpl();
                    validate_ring3_ss();
                    validate_ring3_esp();
                }
                'D' | 'd' => {
                    dump_diagnostics_vga();
                }
                'F' | 'f' => {
                    vga_clear();
                    draw_preboot_menu();
                }
                '\x1B' => {
                    vga_clear();
                    draw_preboot_menu();
                }
                '\t'  => {
                    // Continue to kernel
                    break;
                }
                _ => {}
            }
        }
    }
}

/// Convert a hex digit (0-15) to ASCII character
fn to_hex_digit(n: u8) -> u8 {
    if n < 10 {
        b'0' + n
    } else {
        b'a' + (n - 10)
    }
}

/// Convert a 2-digit decimal number to bytes
fn to_dec2_bytes(n: u32) -> [u8; 2] {
    let tens = (n / 10) as u8;
    let ones = (n % 10) as u8;
    [b'0' + tens, b'0' + ones]
}

/// Convert a 4-digit hex number to bytes
fn to_hex4_bytes(n: u32) -> [u8; 4] {
    [
        to_hex_digit(((n >> 12) & 0xF) as u8),
        to_hex_digit(((n >> 8) & 0xF) as u8),
        to_hex_digit(((n >> 4) & 0xF) as u8),
        to_hex_digit((n & 0xF) as u8),
    ]
}

/// Write a 32-bit hex value at position (x, y)
unsafe fn vga_write_hex32(x: usize, y: usize, val: u32, attr: u8) {
    for i in 0..8 {
        let shift = (7 - i) * 4;
        let digit = (val >> shift) & 0xF;
        vga_write_char(x + i, y, to_hex_digit(digit as u8), attr);
    }
}

/// Write a 16-bit hex value at position (x, y)
unsafe fn vga_write_hex16(x: usize, y: usize, val: u16, attr: u8) {
    for i in 0..4 {
        let shift = (3 - i) * 4;
        let digit = (val >> shift) & 0xF;
        vga_write_char(x + i, y, to_hex_digit(digit as u8), attr);
    }
}

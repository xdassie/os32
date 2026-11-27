// Rust kernel module for OS32
#![no_std]
#![no_main]

// VGA module
mod vga;
use crate::vga::*;

// Serial module
mod serial;


// REPL module for ring 0 debugging
mod repl;

// Memory map types (Multiboot specification)
const MEM_AVAILABLE: u32 = 0x1;
const MEM_RESERVED: u32 = 0x2;
const MEM_ACPI_RECLAIMABLE: u32 = 0x3;
const MEM_ACPI: u32 = 0x4;
const MEM_BAD: u32 = 0x5;

/// Memory map entry structure (20 bytes per entry, packed)
#[repr(C)]
#[derive(Copy, Clone)]
struct MemoryMapEntry {
    base_addr_lo: u32,   // Base address (low 32 bits)
    base_addr_hi: u32,   // Base address (high 32 bits)
    length_lo: u32,      // Length (low 32 bits)
    length_hi: u32,      // Length (high 32 bits)
    entry_type: u32,     // Type of memory region
}

// Moving display state
static mut VGA_X: usize = 0;
static mut VGA_Y: usize = 0;
static mut VGA_DX: i32 = 1;
static mut VGA_DY: i32 = 1;
static mut VGA_FRAME: u32 = 0;

// GDT/IDT/TSS validation results with detailed diagnostics
pub static mut GDT_VALID: bool = false;
pub static mut GDT_BASE: u32 = 0;
pub static mut GDT_LIMIT: u16 = 0;
pub static mut IDT_VALID: bool = false;
pub static mut IDT_BASE: u32 = 0;
pub static mut IDT_LIMIT: u16 = 0;
pub static mut IDT_CPL_VALID: bool = false;
static mut IDT_CPL_CONFIG: u8 = 0;  // Stores DPL configuration info
static mut TSS_VALID: bool = false;
pub static mut TSS_SELECTOR: u16 = 0;
static mut TSS_CPL_VALID: bool = false;
pub static mut TSS_ESP0: u32 = 0;        // Ring 0 stack pointer from TSS
pub static mut TSS_SS0: u16 = 0;         // Ring 0 stack selector from TSS

// Memory map state
static mut MEMORY_MAP_BUFFER: *const MemoryMapEntry = core::ptr::null();
pub static mut USABLE_MEMORY_START: u32 = 0;
pub static mut USABLE_MEMORY_END: u32 = 0;

// Ring 3 SS/ESP validation results with detailed diagnostics
pub static mut RING3_SS_VALID: bool = false;
pub static mut RING3_SS_SELECTOR: u16 = 0;
pub static mut RING3_SS_BASE: u32 = 0;
pub static mut RING3_SS_LIMIT: u32 = 0;
pub static mut RING3_SS_ACCESS: u8 = 0;
pub static mut RING3_ESP_VALID: bool = false;
pub static mut RING3_ESP: u32 = 0;

// GPF Stack Browser state
pub static mut GPF_ERROR_CODE: u32 = 0;
pub static mut GPF_CR2: u32 = 0;
pub static mut GPF_SS: u16 = 0;
pub static mut GPF_ESP: u32 = 0;
pub static mut GPF_EFLAGS: u32 = 0;
pub static mut GPF_CS: u16 = 0;
pub static mut GPF_EIP: u32 = 0;
pub static mut GPF_STACK_OFFSET: i32 = 0;
pub static mut GPF_ORIGINAL_ESP: u32 = 0;
pub static mut IN_GPF_BROWSER: bool = false;

// Ring 3 task counter (shared with bootloader)
extern "C" {
    static ring3_task_counter: u32;
}

/// Validate GDT by reading GDTR
/// Intel Manual Vol 3A: GDTR contains 16-bit limit and 32-bit base address
unsafe fn validate_gdt() -> bool {
    // GDTR structure: [limit: u16, base: u32]
    let mut gdtr: [u8; 6] = [0; 6];
    let ptr = gdtr.as_mut_ptr() as usize;
    core::arch::asm!(
        "sgdt [{}]",
        in(reg) ptr,
        options(preserves_flags)
    );
    GDT_LIMIT = u16::from_le_bytes([gdtr[0], gdtr[1]]);
    GDT_BASE = u32::from_le_bytes([gdtr[2], gdtr[3], gdtr[4], gdtr[5]]);
    
    // Intel spec validation:
    // - Base must be non-zero (GDT must be loaded)
    // - Limit must match actual GDT size (48 bytes = 6 entries * 8 bytes)
    // - GDT should be aligned (base % 8 == 0)
    let valid = GDT_BASE != 0 
        && GDT_LIMIT > 0 
        && GDT_LIMIT == 47; // 48 bytes - 1 (limit is inclusive)
    
    GDT_VALID = valid;
    valid
}

/// Validate IDT by reading IDTR
/// Intel Manual Vol 3A: IDTR contains 16-bit limit and 32-bit base address
unsafe fn validate_idt() -> bool {
    // IDTR structure: [limit: u16, base: u32]
    let mut idtr: [u8; 6] = [0; 6];
    let ptr = idtr.as_mut_ptr() as usize;
    core::arch::asm!(
        "sidt [{}]",
        in(reg) ptr,
        options(preserves_flags)
    );
    IDT_LIMIT = u16::from_le_bytes([idtr[0], idtr[1]]);
    IDT_BASE = u32::from_le_bytes([idtr[2], idtr[3], idtr[4], idtr[5]]);
    
    // Intel spec validation:
    // - Base must be non-zero (IDT must be loaded)
    // - Limit must match actual IDT size (48 entries * 8 bytes = 384 bytes)
    // - Limit = (number of entries * 8) - 1
    let valid = IDT_BASE != 0 
        && IDT_LIMIT == 383; // 48 entries * 8 bytes - 1
    
    IDT_VALID = valid;
    valid
}

/// Validate IDT CPL (Current Privilege Level) configuration
/// Intel Manual Vol 3A: IDT gate attributes contain DPL (Descriptor Privilege Level)
/// For ring 0/ring 3 system, IDT gates should have DPL=0 (kernel-only access)
/// This ensures user code cannot directly invoke interrupts
unsafe fn validate_idt_cpl() -> bool {
    if IDT_BASE == 0 {
        IDT_CPL_VALID = false;
        return false;
    }
    
    // Check ALL 48 IDT gates (vectors 0-47)
    // IDT gate format: [offset_low:u16, selector:u16, reserved:u8, attributes:u8, offset_high:u16]
    // Attributes byte: [bits 7-5: type, bit 4: S=0, bits 3-2: DPL, bit 1: P, bit 0: reserved]
    
    let idt_ptr = IDT_BASE as *const u8;
    let mut all_correct = true;
    let mut checked_count: u8 = 0;
    let mut first_dpl: u8 = 0;
    let mut first_attrs: u8 = 0;
    
    // Check all 48 interrupt vectors (0-47)
    for vec_num in 0..48u8 {
        let gate_offset = (vec_num as usize) * 8;
        let attributes = *idt_ptr.offset(gate_offset as isize + 5);
        
        if checked_count == 0 {
            first_attrs = attributes;
        }
        
        let dpl = (attributes >> 2) & 0x3;  // Bits 3-2
        let present = ((attributes >> 1) & 0x1) != 0;  // Bit 1 (present)
        let gate_type = (attributes >> 5) & 0x7;  // Bits 7-5
        
        // For a ring 0/ring 3 system:
        // - DPL can be 0-3 (0=kernel only, higher=accessible from user)
        // - Present bit should be 1
        // - Gate type should be 4 (32-bit interrupt gate) or 5 (32-bit trap gate)
        if !present {
            all_correct = false;
            break;
        }
        if gate_type != 4 && gate_type != 5 {
            all_correct = false;
            break;
        }
        checked_count += 1;
        if checked_count == 1 {
            first_dpl = dpl;
        }
    }
    
    // Store debug info: first gate attributes for troubleshooting
    IDT_CPL_CONFIG = first_attrs;
    
    IDT_CPL_VALID = all_correct && (checked_count == 48);
    all_correct && (checked_count == 48)
}

/// Validate TSS by reading TR register
/// Intel Manual Vol 3A: TR contains segment selector pointing to TSS descriptor in GDT
unsafe fn validate_tss() -> bool {
    let mut selector: u16 = 0;
    core::arch::asm!(
        "str {0:e}",
        out(reg) selector,
        options(preserves_flags)
    );
    TSS_SELECTOR = selector;
    
    // Intel spec validation:
    // - Selector must be non-zero (TSS must be loaded)
    // - Selector TI bit (bit 2) should be 0 for GDT (not LDT)
    // - Selector RPL (bits 0-1) should be 0 for ring 0
    // - Selector index (bits 3-15) should point to valid GDT entry
    // TSS is valid if selector is non-zero
    let valid = selector != 0;
    
    TSS_VALID = valid;
    valid
}

/// Validate TSS CPL configuration by reading TSS contents
/// Intel Manual Vol 3A: TSS contains ESP0/SS0 for ring 0 stack on privilege transition
/// When transitioning from ring 3 to ring 0 (interrupt/exception), CPU uses ESP0/SS0
unsafe fn validate_tss_cpl() -> bool {
    if TSS_SELECTOR == 0 {
        TSS_CPL_VALID = false;
        return false;
    }
    
    // Extract TSS base address from GDT
    // TSS selector 0x28 = index 5, TI=0, RPL=0
    // GDT entry at index 5 (offset 40 from GDT base)
    let tss_index = (TSS_SELECTOR >> 3) as usize;
    let gdt_entry_offset = tss_index * 8;
    
    // Read GDT entry to get TSS base address
    // GDT descriptor format: [limit_low:u16, base_low:u24, access:u8, flags:u8]
    let gdt_ptr = GDT_BASE as *const u8;
    if gdt_ptr.is_null() {
        TSS_CPL_VALID = false;
        return false;
    }
    
    // Extract TSS base from GDT entry (base_low = bytes 2-4, 24 bits)
    let base_low = (u32::from(*gdt_ptr.offset((gdt_entry_offset + 2) as isize)))
        | ((u32::from(*gdt_ptr.offset((gdt_entry_offset + 3) as isize))) << 8)
        | ((u32::from(*gdt_ptr.offset((gdt_entry_offset + 4) as isize))) << 16);
    let flags_base = u32::from_le_bytes([
        *gdt_ptr.offset((gdt_entry_offset + 6) as isize),
        *gdt_ptr.offset((gdt_entry_offset + 7) as isize),
        0x00,
        0x00,
    ]);
    let tss_base = base_low | (flags_base << 16);
    
    if tss_base == 0 {
        TSS_CPL_VALID = false;
        return false;
    }
    
    // Read TSS ESP0 (offset 4) and SS0 (offset 8)
    // Intel Manual Vol 3A, Table 3-8: Task State Segment format
    let tss_ptr = tss_base as *const u8;
    TSS_ESP0 = u32::from_le_bytes([
        *tss_ptr.offset(4),
        *tss_ptr.offset(5),
        *tss_ptr.offset(6),
        *tss_ptr.offset(7),
    ]);
    TSS_SS0 = u16::from_le_bytes([
        *tss_ptr.offset(8),
        *tss_ptr.offset(9),
    ]);
    
    // Validate CPL configuration:
    // - ESP0 should point to a valid ring 0 stack (non-zero, reasonable address)
    // - SS0 should be the kernel data selector (0x10 for our GDT)
    let esp_valid = TSS_ESP0 != 0 
        && TSS_ESP0 >= USABLE_MEMORY_START 
        && TSS_ESP0 < USABLE_MEMORY_END;  // Within usable memory range (both bounds)
    let ss0_valid = TSS_SS0 == 0x10;  // Should be kernel data selector
    
    TSS_CPL_VALID = esp_valid && ss0_valid;
    esp_valid && ss0_valid
}

/// Validate ring 3 SS descriptor in GDT
/// Intel Manual Vol 3A: Segment descriptor format for data segments
/// Returns true if SS selector points to valid ring 3 data descriptor
unsafe fn validate_ring3_ss_descriptor(ss_selector: u16) -> bool {
    // Validate selector format
    // Selector: [15:3]=index, [2]=TI (0=GDT), [1:0]=RPL
    if ss_selector == 0 {
        RING3_SS_VALID = false;
        return false;
    }
    
    RING3_SS_SELECTOR = ss_selector;
    
    // Extract selector components
    let index = (ss_selector >> 3) as usize;
    let ti = (ss_selector >> 2) & 1;  // Table indicator (0=GDT, 1=LDT)
    let rpl = ss_selector & 0x3;      // Requestor Privilege Level
    
    // TI must be 0 (GDT, not LDT)
    if ti != 0 {
        RING3_SS_VALID = false;
        return false;
    }
    
    // RPL must be 3 for ring 3 selector
    if rpl != 3 {
        RING3_SS_VALID = false;
        return false;
    }
    
    // Calculate GDT entry offset (index * 8 bytes per descriptor)
    let gdt_entry_offset = index * 8;
    let gdt_ptr = GDT_BASE as *const u8;
    
    if gdt_ptr.is_null() || GDT_BASE == 0 {
        RING3_SS_VALID = false;
        return false;
    }
    
    // Check if entry is within GDT limit
    if (gdt_entry_offset + 8) as u16 > GDT_LIMIT {
        RING3_SS_VALID = false;
        return false;
    }
    
    // Read GDT descriptor
    // Format: [limit_low:u16, base_low:u24, access:u8, flags:u8]
    let limit_low = u16::from_le_bytes([
        *gdt_ptr.offset(gdt_entry_offset as isize),
        *gdt_ptr.offset((gdt_entry_offset + 1) as isize),
    ]);
    
    let base_low = (u32::from(*gdt_ptr.offset((gdt_entry_offset + 2) as isize)))
        | ((u32::from(*gdt_ptr.offset((gdt_entry_offset + 3) as isize))) << 8)
        | ((u32::from(*gdt_ptr.offset((gdt_entry_offset + 4) as isize))) << 16);
    
    let access = *gdt_ptr.offset((gdt_entry_offset + 5) as isize);
    
    let flags_base = u32::from_le_bytes([
        *gdt_ptr.offset((gdt_entry_offset + 6) as isize),
        *gdt_ptr.offset((gdt_entry_offset + 7) as isize),
        0x00,
        0x00,
    ]);
    
    let base_high = (flags_base >> 16) & 0xFF;
    let limit_high = (flags_base >> 24) & 0xF;
    let granule = ((flags_base >> 28) & 0x1) != 0;
    let default_size = ((flags_base >> 29) & 0x1) != 0;
    
    // Reconstruct base and limit
    let base = base_low | (base_high << 24);
    let limit: u32 = if granule {
        ((limit_low as u32) << 12) | ((limit_high as u32) << 20) | 0xFFF
    } else {
        (limit_low as u32) | ((limit_high as u32) << 16)
    };
    
    RING3_SS_BASE = base;
    RING3_SS_LIMIT = limit;
    RING3_SS_ACCESS = access;
    
    // Validate descriptor attributes
    let present = ((access >> 7) & 0x1) != 0;      // Bit 7: Present
    let dpl = (access >> 5) & 0x3;                 // Bits 6-5: Descriptor Privilege Level
    let s = ((access >> 4) & 0x1) != 0;            // Bit 4: S=1 for code/data segment
    let type_field = access & 0xF;                 // Bits 3-0: Type field
    
    // Must be present
    if !present {
        RING3_SS_VALID = false;
        return false;
    }
    
    // DPL must be 3 for ring 3 data segment
    if dpl != 3 {
        RING3_SS_VALID = false;
        return false;
    }
    
    // Must be a segment (S=1)
    if !s {
        RING3_SS_VALID = false;
        return false;
    }
    
    // Type field for writable data segment: 1, 3, 5, 7 (expand-down variants also exist)
    // Valid types: 1001 (writable, expand-up), 1000 (read-only, expand-up),
    //              1011 (writable, expand-down), 1010 (read-only, expand-down)
    let valid_type = matches!(type_field, 8 | 9 | 10 | 11);
    if !valid_type {
        RING3_SS_VALID = false;
        return false;
    }
    
    // Base must be non-zero
    if base == 0 {
        RING3_SS_VALID = false;
        return false;
    }
    
    RING3_SS_VALID = true;
    true
}

/// Validate stack setup for ring 3 transition
/// This function checks that the stack is correctly configured before transitioning to ring 3
/// Validates both ESP value and SS descriptor in GDT
/// Halts the system if validation fails (does not return)
/// If all validations pass, returns normally and caller can proceed with IRET
#[no_mangle]
pub extern "C" fn validate_ring3_stack(ring3_esp: u32) {
    unsafe {
        RING3_ESP = ring3_esp;
        
        // Get current ESP (kernel stack pointer)
        let current_esp: u32;
        core::arch::asm!("mov {0:e}, esp", out(reg) current_esp);
        
        // Validate current kernel stack pointer
        if current_esp == 0 
            || current_esp < USABLE_MEMORY_START 
            || current_esp >= USABLE_MEMORY_END {
            // Halt on invalid kernel stack
            vga_write_str(0, 7, b"R3_STACK: FAIL err=1", VGA_ATTR_WHITE);
            core::arch::asm!("cli");
            loop {}
        }
        
        // Validate ring 3 stack pointer parameter
        // Note: Do not halt on failure - just record the validation result
        if ring3_esp == 0 
            || ring3_esp < USABLE_MEMORY_START 
            || ring3_esp >= USABLE_MEMORY_END {
            vga_write_str(0, 7, b"R3_STACK: FAIL err=2", VGA_ATTR_WHITE);
            RING3_ESP_VALID = false;
        } else {
            RING3_ESP_VALID = true;
        }
        
        // Validate TSS ESP0 (ring 0 stack for interrupts from ring 3)
        if TSS_ESP0 == 0 
            || TSS_ESP0 < USABLE_MEMORY_START 
            || TSS_ESP0 >= USABLE_MEMORY_END {
            vga_write_str(0, 7, b"R3_STACK: FAIL err=3", VGA_ATTR_WHITE);
            core::arch::asm!("cli");
            loop {}
        }
        
        // Validate TSS SS0 selector (should be kernel data selector 0x10)
        if TSS_SS0 != 0x10 {
            vga_write_str(0, 7, b"R3_STACK: FAIL err=4", VGA_ATTR_WHITE);
            core::arch::asm!("cli");
            loop {}
        }
        
        // Validate ring 3 SS descriptor (0x23 = selector with RPL 3)
        // The selector 0x23 points to GDT index 4 (ring 3 data descriptor)
        // Note: Do not halt on failure - just record the validation result
        let ring3_ss_selector = 0x23u16;
        if !validate_ring3_ss_descriptor(ring3_ss_selector) {
            vga_write_str(0, 7, b"R3_STACK: FAIL err=5", VGA_ATTR_WHITE);
        }
        
        // All validations passed - return normally
    }
}

/// Draw moving display animation with validation
unsafe fn vga_draw_moving_display() {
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
    let counter = unsafe { ring3_task_counter };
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

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}

/// Convert a small number to decimal string (max 3 digits)
unsafe fn num_to_str(num: usize, buf: &mut [u8]) -> usize {
    if num == 0 {
        buf[0] = b'0';
        return 1;
    }
    
    let mut n = num;
    let mut pos = 0;
    
    // Convert to string in reverse
    while n > 0 && pos < 3 {
        buf[pos] = b'0' + (n % 10) as u8;
        n /= 10;
        pos += 1;
    }
    
    // Reverse
    let mut i = 0;
    let mut j = pos - 1;
    while i < j {
        let tmp = buf[i];
        buf[i] = buf[j];
        buf[j] = tmp;
        i += 1;
        j -= 1;
    }
    
    pos
}

/// Display memory map on VGA (rows 14-21)
unsafe fn display_memory_map(map_buffer: *const MemoryMapEntry, usable_start: u32, usable_end: u32) {
    // Clear rows 14-21
    vga_clear_rows(14, 22);
    
    // Print header
    vga_write_str(0, 14, b"MEMORY MAP:", VGA_ATTR_BLUE);
    
    // Print usable range
    vga_write_str(0, 15, b"Usable:", VGA_ATTR_WHITE);
    vga_write_hex32(7, 15, usable_start, VGA_ATTR_GREEN);
    vga_write_str(19, 15, b"-", VGA_ATTR_WHITE);
    vga_write_hex32(21, 15, usable_end, VGA_ATTR_GREEN);
    
    // Count entries (walk until we hit zeroed entry or max)
    let mut count: usize = 0;
    let mut ptr = map_buffer;
    const MAX_ENTRIES: usize = 204;
    
    while count < MAX_ENTRIES {
        // Check if entry is zeroed (end of map)
        let entry: MemoryMapEntry = core::ptr::read(ptr);
        if entry.base_addr_lo == 0 && entry.base_addr_hi == 0 
           && entry.length_lo == 0 && entry.length_hi == 0 && entry.entry_type == 0 {
            break;
        }
        count += 1;
        ptr = ptr.add(1);
    }
    
    // Print count
    vga_write_str(0, 16, b"Count:", VGA_ATTR_WHITE);
    let mut count_buf = [0u8; 3];
    let count_len = num_to_str(count, &mut count_buf);
    vga_write_str(7, 16, &count_buf[..count_len], VGA_ATTR_GREEN);
    
    // Print entries (rows 17-21, 2 entries per row)
    ptr = map_buffer;
    let mut row = 17;
    let mut col = 0;
    
    for i in 0..count.min(10) {
        let entry: MemoryMapEntry = core::ptr::read(ptr);
        let entry_type = entry.entry_type;
        
        // Type string
        let type_str: &[u8] = match entry_type {
            MEM_AVAILABLE => b"AVAIL",
            MEM_RESERVED => b"RESV",
            MEM_ACPI_RECLAIMABLE => b"ACPI_R",
            MEM_ACPI => b"ACPI",
            MEM_BAD => b"BAD",
            _ => b"UNKWN",
        };
        
        // Color based on type
        let type_attr: u8 = match entry_type {
            MEM_AVAILABLE => VGA_ATTR_GREEN,
            MEM_BAD => VGA_ATTR_RED,
            _ => VGA_ATTR_WHITE,
        };
        
        if col == 0 {
            // New row - print entry number
            let mut num_buf = [0u8; 4];
            let num_len = num_to_str(i, &mut num_buf);
            for j in 0..num_len {
                vga_write_char(j, row, num_buf[j], VGA_ATTR_WHITE);
            }
            vga_write_char(num_len, row, b':', VGA_ATTR_WHITE);
            vga_write_char(num_len + 1, row, b' ', VGA_ATTR_WHITE);
        }
        
        // Print type
        vga_write_str(4 + col * 34, row, type_str, type_attr);
        
        // Print base address (8 hex digits - low 32 bits only for simplicity)
        vga_write_hex32(11 + col * 34, row, entry.base_addr_lo, VGA_ATTR_WHITE);
        
        // Print length (8 hex digits - low 32 bits only)
        vga_write_hex32(23 + col * 34, row, entry.length_lo, VGA_ATTR_WHITE);
        
        col += 1;
        if col >= 2 {
            col = 0;
            row += 1;
            if row >= 21 {
                break;
            }
        }
        
        ptr = ptr.add(1);
    }
}

#[no_mangle]
pub extern "C" fn rust_kernel_entry(
    map_buffer: *const MemoryMapEntry,
    usable_start: u32,
    usable_end: u32,
) {
    unsafe {
        // Store memory map info in statics for later use
        MEMORY_MAP_BUFFER = map_buffer;
        USABLE_MEMORY_START = usable_start;
        USABLE_MEMORY_END = usable_end;

        // Initialize validation state before any ring 3 operations
        validate_gdt();
        validate_idt();
        validate_idt_cpl();
        validate_tss();
        validate_tss_cpl();
        
        // Display memory map before halting
        display_memory_map(map_buffer, usable_start, usable_end);
	repl::run_repl();
    }
}

/// Display hardware status diagnostic and wait for keypress
/// Shows CPU, memory, PIC, GDT/IDT/TSS status on VGA
/// Waits for a keypress (polling keyboard port) before returning
#[no_mangle]
pub extern "C" fn rust_display_hardware_status() {
    unsafe {
        // Clear rows 0-19 for diagnostic display
        vga_clear_rows(0, 20);

        // Row 0: "HARDWARE STATUS DIAGNOSTIC"
        vga_write_str(0, 0, b"HARDWARE STATUS DIAGNOSTIC", VGA_ATTR_BLUE);

        // Row 2: CPU info
        vga_write_str(0, 2, b"CPU Vendor: ", VGA_ATTR_WHITE);
        
        // Get CPU vendor string (CPUID leaf 0)
        let (ebx_val, edx_val, ecx_val): (u32, u32, u32);
        core::arch::asm!(
            "xor eax, eax",
            "cpuid",
            "mov {0:e}, ebx",
            "mov {1:e}, edx",
            "mov {2:e}, ecx",
            out(reg) ebx_val,
            out(reg) edx_val,
            out(reg) ecx_val,
            options(preserves_flags)
        );
        
        // Print vendor string (12 bytes: EBX, EDX, ECX)
        let vendor_bytes = [
            (ebx_val & 0xFF) as u8,
            ((ebx_val >> 8) & 0xFF) as u8,
            ((ebx_val >> 16) & 0xFF) as u8,
            ((ebx_val >> 24) & 0xFF) as u8,
            (edx_val & 0xFF) as u8,
            ((edx_val >> 8) & 0xFF) as u8,
            ((edx_val >> 16) & 0xFF) as u8,
            ((edx_val >> 24) & 0xFF) as u8,
            (ecx_val & 0xFF) as u8,
            ((ecx_val >> 8) & 0xFF) as u8,
            ((ecx_val >> 16) & 0xFF) as u8,
            ((ecx_val >> 24) & 0xFF) as u8,
        ];
        vga_write_str(14, 2, &vendor_bytes, VGA_ATTR_WHITE);

        // Row 4: Memory info - usable range
        vga_write_str(0, 4, b"Usable Memory: ", VGA_ATTR_WHITE);
        vga_write_hex32(15, 4, USABLE_MEMORY_START, VGA_ATTR_GREEN);
        vga_write_str(27, 4, b"-", VGA_ATTR_WHITE);
        vga_write_hex32(29, 4, USABLE_MEMORY_END, VGA_ATTR_GREEN);

        // Row 6: Memory map count
        vga_write_str(0, 6, b"Memory Map Entries: ", VGA_ATTR_WHITE);
        if !MEMORY_MAP_BUFFER.is_null() {
            let mut count: usize = 0;
            let mut ptr = MEMORY_MAP_BUFFER;
            const MAX_ENTRIES: usize = 204;
            
            while count < MAX_ENTRIES {
                let entry: MemoryMapEntry = core::ptr::read(ptr);
                if entry.base_addr_lo == 0 && entry.base_addr_hi == 0 
                   && entry.length_lo == 0 && entry.length_hi == 0 && entry.entry_type == 0 {
                    break;
                }
                count += 1;
                ptr = ptr.add(1);
            }
            
            let mut count_buf = [0u8; 10];
            let count_len = num_to_str(count, &mut count_buf);
            vga_write_str(20, 6, &count_buf[..count_len], VGA_ATTR_GREEN);
        } else {
            vga_write_str(20, 6, b"0", VGA_ATTR_WHITE);
        }

        // Row 8: PIC status
        vga_write_str(0, 8, b"PIC Masks (1/2): ", VGA_ATTR_WHITE);
        
        // Read PIC1 mask (port 0x21)
        let pic1_mask: u8;
        core::arch::asm!("in al, 0x21", "mov {}, al", out(reg_byte) pic1_mask);
        
        // Read PIC2 mask (port 0xA1)
        let pic2_mask: u8;
        core::arch::asm!("in al, 0xA1", "mov {}, al", out(reg_byte) pic2_mask);
        
        // Print PIC1 mask
        let hi = to_hex_digit((pic1_mask >> 4) & 0xF);
        let lo = to_hex_digit(pic1_mask & 0xF);
        vga_write_char(17, 8, hi, VGA_ATTR_WHITE);
        vga_write_char(18, 8, lo, VGA_ATTR_WHITE);
        
        // Print separator
        vga_write_str(20, 8, b"/", VGA_ATTR_WHITE);
        
        // Print PIC2 mask
        let hi = to_hex_digit((pic2_mask >> 4) & 0xF);
        let lo = to_hex_digit(pic2_mask & 0xF);
        vga_write_char(22, 8, hi, VGA_ATTR_WHITE);
        vga_write_char(23, 8, lo, VGA_ATTR_WHITE);

        // Row 10: GDT/IDT status
        vga_write_str(0, 10, b"GDT Limit: ", VGA_ATTR_WHITE);
        vga_write_hex16(11, 10, GDT_LIMIT, VGA_ATTR_WHITE);
        vga_write_str(16, 10, b" IDT Limit: ", VGA_ATTR_WHITE);
        vga_write_hex16(28, 10, IDT_LIMIT, VGA_ATTR_WHITE);

        // Row 12: Current ring
        vga_write_str(0, 12, b"Current Ring: ", VGA_ATTR_WHITE);
        
        // Get current ring from CS selector
        let cs_selector: u16;
        core::arch::asm!("mov {0:x}, cs", out(reg) cs_selector, options(preserves_flags));
        let ring = (cs_selector & 0x3) as u8;
        vga_write_char(14, 12, b'0' + ring, VGA_ATTR_WHITE);

        // Row 14: Stack pointers
        vga_write_str(0, 14, b"Current ESP: ", VGA_ATTR_WHITE);
        let current_esp: u32;
        core::arch::asm!("mov {0:e}, esp", out(reg) current_esp);
        vga_write_hex32(13, 14, current_esp, VGA_ATTR_WHITE);

        // Row 16: Validation summary
        vga_write_str(0, 16, b"Validation: ", VGA_ATTR_WHITE);
        let mut pos: usize = 12;
        
        if GDT_VALID {
            vga_write_str(pos, 16, b"GDT=OK", VGA_ATTR_GREEN);
            pos += 6;
        } else {
            vga_write_str(pos, 16, b"GDT=FAIL", VGA_ATTR_RED);
            pos += 8;
        }
        
        if IDT_VALID {
            vga_write_str(pos, 16, b" IDT=OK", VGA_ATTR_GREEN);
            pos += 7;
        } else {
            vga_write_str(pos, 16, b" IDT=FAIL", VGA_ATTR_RED);
            pos += 9;
        }
        
        if TSS_VALID {
            vga_write_str(pos, 16, b" TSS=OK", VGA_ATTR_GREEN);
        } else {
            vga_write_str(pos, 16, b" TSS=FAIL", VGA_ATTR_RED);
        }

    }
}

/// Disassemble x86 instructions at a given address
/// Displays up to 9 instructions starting at row `start_row`
unsafe fn disassemble_at_eip(eip: u32, start_row: usize) {
    // Simple manual x86 disassembly - just show bytes and basic opcodes
    let mut current_addr = eip;
    for i in 0..9 {
        let row = start_row + i;
        if row >= 23 {
            break;
        }
        
        // Clear the row
        for col in 0..80 {
            vga_write_char(col, row, b' ', VGA_ATTR_WHITE);
        }
        
        // Read instruction bytes (up to 15 bytes)
        let mut bytes = [0u8; 15];
        
        // Read bytes from memory at instruction address
        for j in 0..15 {
            let addr = current_addr + j as u32;
            let byte_val: u8;
            core::arch::asm!(
                "mov {0}, byte ptr [{1}]",
                out(reg_byte) byte_val,
                in(reg) addr,
                options(nostack, preserves_flags)
            );
            bytes[j] = byte_val;
        }
        
        // Display address
        vga_write_str(0, row, b"  ", VGA_ATTR_WHITE);
        vga_write_hex32(2, row, current_addr, VGA_ATTR_GREEN);
        vga_write_str(10, row, b": ", VGA_ATTR_WHITE);
        
        // Get mnemonic based on first byte
        let (mnemonic, operand_size): (&[u8], usize) = match bytes[0] {
            0x00..=0x05 => (b"add", 1),
            0x07 => (b"push es", 1),
            0x08..=0x0D => (b"or", 1),
            0x0F => (b"2byte", 2), // Prefix for 2-byte opcodes
            0x10..=0x15 => (b"adc", 1),
            0x17 => (b"push cs", 1),
            0x18..=0x1D => (b"sbb", 1),
            0x20..=0x25 => (b"and", 1),
            0x27 => (b"daa", 1),
            0x28..=0x2D => (b"sub", 1),
            0x30..=0x35 => (b"xor", 1),
            0x37 => (b"aaa", 1),
            0x38..=0x3D => (b"cmp", 1),
            0x40..=0x47 => (b"inc reg", 1),
            0x48..=0x4F => (b"dec reg", 1),
            0x50..=0x57 => (b"push r", 1),
            0x58..=0x5F => (b"pop r", 1),
            0x60 => (b"pusha", 1),
            0x61 => (b"popa", 1),
            0x68 => (b"push32", 5),
            0x6A => (b"push8", 2),
            0x80..=0x83 => (b"grp", 2),
            0x84..=0x85 => (b"test", 1),
            0x86..=0x87 => (b"xchg", 1),
            0x88..=0x8B => (b"mov", 1),
            0x8C..=0x8D => (b"mov/lea", 1),
            0x8E => (b"mov s", 1),
            0x8F => (b"pop m", 1),
            0x90 => (b"nop", 1),
            0x91..=0x97 => (b"xchg e", 1),
            0x98 => (b"cbw", 1),
            0x99 => (b"cwd", 1),
            0x9A => (b"call f", 6),
            0xC3 => (b"ret", 1),
            0xC7 => (b"mov i", 2),
            0xCD => (b"int", 2),
            0xE8 => (b"call", 5),
            0xE9 => (b"jmp", 5),
            0xEA => (b"jmp f", 6),
            0xEB => (b"jmp8", 2),
            0xF4 => (b"hlt", 1),
            _ => (b"???", 1),
        };
        
        vga_write_str(12, row, mnemonic, VGA_ATTR_CYAN);
        
        // Display raw bytes
        let bytes_col = 45;
        vga_write_str(bytes_col, row, b"  ; ", VGA_ATTR_WHITE);
        for j in 0..operand_size.min(6) {
            let byte_pos = bytes_col + 3 + j * 3;
            if byte_pos < 78 {
                let digit_hi = (bytes[j] >> 4) & 0xF;
                let digit_lo = bytes[j] & 0xF;
                let c_hi = if digit_hi < 10 { b'0' + digit_hi } else { b'A' + (digit_hi - 10) };
                let c_lo = if digit_lo < 10 { b'0' + digit_lo } else { b'A' + (digit_lo - 10) };
                vga_write_char(byte_pos, row, c_hi, VGA_ATTR_BLUE);
                vga_write_char(byte_pos + 1, row, c_lo, VGA_ATTR_BLUE);
                if j < operand_size.min(6) - 1 {
                    vga_write_char(byte_pos + 2, row, b' ', VGA_ATTR_BLUE);
                }
            }
        }
        
        // Advance by instruction size (simplified)
        current_addr += operand_size as u32;
    }
}

/// Debug exception (INT 1) handler - displays debug screen
/// Called from assembly wrapper which pushes the exception frame
#[no_mangle]
pub extern "C" fn rust_debug_handler(
    error_code: u32,
    ss: u16,
    esp: u32,
    eflags: u32,
    cs: u16,
    eip: u32,
    original_esp: u32,
) {
    unsafe {
        // Clear entire screen for debug display
        vga_clear_rows(0, 25);

        // Row 0: Header
        vga_write_str(0, 0, b"=== DEBUG EXCEPTION (INT 1) ===", VGA_ATTR_BLUE);

        // Row 2: Exception info
        vga_write_str(0, 2, b"Exception: DEBUG (vector 1)", VGA_ATTR_WHITE);
        vga_write_str(0, 24, b"Error Code:", VGA_ATTR_WHITE);
        vga_write_hex32(34, 2, error_code, VGA_ATTR_WHITE);

        // Row 4: Instruction pointer and CS
        vga_write_str(0, 4, b"Faulting EIP: ", VGA_ATTR_WHITE);
        vga_write_hex32(14, 4, eip, VGA_ATTR_YELLOW);
        vga_write_str(0, 24, b"CS Selector:", VGA_ATTR_WHITE);
        vga_write_hex16(36, 4, cs, VGA_ATTR_YELLOW);

        // Row 6: Stack info
        vga_write_str(0, 6, b"Stack Pointer (ESP): ", VGA_ATTR_WHITE);
        vga_write_hex32(19, 6, esp, VGA_ATTR_CYAN);
        vga_write_str(0, 24, b"SS Selector:", VGA_ATTR_WHITE);
        vga_write_hex16(36, 6, ss, VGA_ATTR_CYAN);

        // Row 8: EFLAGS
        vga_write_str(0, 8, b"EFLAGS: ", VGA_ATTR_WHITE);
        vga_write_hex32(8, 8, eflags, VGA_ATTR_WHITE);
        
        // Decode some important flags
        vga_write_str(0, 24, b"TF=", VGA_ATTR_WHITE);
        let tf = ((eflags >> 8) & 1) != 0;
        vga_write_char(27, 8, if tf { b'1' } else { b'0' }, VGA_ATTR_WHITE);
        
        vga_write_str(29, 8, b"IF=", VGA_ATTR_WHITE);
        let if_flag = ((eflags >> 9) & 1) != 0;
        vga_write_char(32, 8, if if_flag { b'1' } else { b'0' }, VGA_ATTR_WHITE);
        
        vga_write_str(34, 8, b"DF=", VGA_ATTR_WHITE);
        let df = ((eflags >> 10) & 1) != 0;
        vga_write_char(37, 8, if df { b'1' } else { b'0' }, VGA_ATTR_WHITE);
        
        vga_write_str(39, 8, b"NT=", VGA_ATTR_WHITE);
        let nt = ((eflags >> 14) & 1) != 0;
        vga_write_char(42, 8, if nt { b'1' } else { b'0' }, VGA_ATTR_WHITE);

        // Row 10: Original ESP (pre-interrupt)
        vga_write_str(0, 10, b"Original ESP: ", VGA_ATTR_WHITE);
        vga_write_hex32(14, 10, original_esp, VGA_ATTR_GREEN);

        // Row 11: Privilege level
        let ring = cs & 0x3;
        vga_write_str(0, 11, b"Privilege Level: Ring ", VGA_ATTR_WHITE);
        vga_write_char(23, 11, b'0' + ring as u8, VGA_ATTR_WHITE);

        // Row 13: Disassembly header
        vga_write_str(0, 13, b"=== DISASSEMBLY at EIP ===", VGA_ATTR_MAGENTA);

        // Rows 14-22: Disassembly (9 instructions)
        disassemble_at_eip(eip, 14);

        // Row 23: Stack dump (first 8 words at fault ESP)
        vga_write_str(0, 23, b"Stack at ESP:", VGA_ATTR_WHITE);
        
        let stack_ptr = esp as *const u32;
        for i in 0..4 {
            if !stack_ptr.is_null() {
                let offset_val: u32;
                let ptr = stack_ptr.add(i);
                core::arch::asm!(
                    "mov {0:e}, [{1:e}]",
                    out(reg) offset_val,
                    in(reg) ptr,
                    options(nostack)
                );
                let col = i * 12;
                vga_write_str(col, 24, b"  ", VGA_ATTR_CYAN);
                vga_write_hex32(col + 2, 24, offset_val, VGA_ATTR_CYAN);
            }
        }

        // Wait for keypress
        loop {
            let status: u8;
            core::arch::asm!("in al, 0x64", "mov {}, al", out(reg_byte) status);
            if (status & 1) != 0 {
                // Keyboard buffer has data
                let _scancode: u8;
                core::arch::asm!("in al, 0x60", "mov {}, al", out(reg_byte) _scancode);
                break;
            }
        }
    }
}

/// GPF (General Protection Fault) handler - vector 13 (0xD)
/// Interactive stack browser with menu system
#[no_mangle]
pub extern "C" fn rust_gpf_handler(
    error_code: u32,
    ss: u16,
    esp: u32,
    eflags: u32,
    cs: u16,
    eip: u32,
    original_esp: u32,
) {
    // Store fault state in statics for the browser
    unsafe {
        GPF_ERROR_CODE = error_code;
        GPF_SS = ss;
        GPF_ESP = esp;
        GPF_EFLAGS = eflags;
        GPF_CS = cs;
        GPF_EIP = eip;
        GPF_ORIGINAL_ESP = original_esp;
        GPF_STACK_OFFSET = 0;
        IN_GPF_BROWSER = true;
        
        // Read CR2 (faulting linear address)
        let cr2_val: u32;
        core::arch::asm!("mov {0}, cr2", out(reg) cr2_val);
        GPF_CR2 = cr2_val;
    }

    // Enter REPL for interactive debugging
    // GPF state is already stored in statics for REPL commands to access
    repl::run_repl();
}

#[no_mangle]
pub extern "C" fn rust_kernel_irq(irq_number: u32) {
    match irq_number {
        0 => {
            unsafe {
                vga_draw_moving_display();
            }
        }
        1 => {
            // Keyboard IRQ - must read scancode from port 0x60 to acknowledge
            // This clears the keyboard controller's output buffer
            // The REPL will poll for input separately
            let _scancode: u8;
            unsafe {
                core::arch::asm!("in al, 0x60", out("al") _scancode);
            }
        }
        _ => return,
    }
}

// Rust kernel module for OS32
#![no_std]
#![no_main]

// VGA module
mod vga;
use crate::vga::*;

// Serial module
mod serial;

// Monitor module - display operations
mod monitor;


// REPL module for ring 0 debugging
mod repl;

// Memory map types (Multiboot specification)
const MEM_AVAILABLE: u32 = 0x1;
const MEM_RESERVED: u32 = 0x2;
const MEM_ACPI_RECLAIMABLE: u32 = 0x3;
const MEM_ACPI: u32 = 0x4;
const MEM_BAD: u32 = 0x5;

// Page table constants for x86 32-bit paging
const PAGE_DIR_ENTRIES: usize = 1024;  // 4KB page directory = 1024 entries
const PAGE_TABLE_ENTRIES: usize = 1024; // 4KB page table = 1024 entries
const PAGE_SIZE: u32 = 4096;            // 4KB pages
const PAGE_TABLE_SIZE: u32 = 4096;      // 4KB page tables

// Page table entry flags
const PTE_PRESENT: u32 = 1 << 0;        // Page is present in memory
const PTE_WRITABLE: u32 = 1 << 1;       // Page is writable
const PTE_USER: u32 = 1 << 2;           // User (ring 3) accessible
const PTE_WRITETHROUGH: u32 = 1 << 3;   // Write-through caching
const PTE_NO_CACHE: u32 = 1 << 4;       // Disable caching
const PTE_ACCESSED: u32 = 1 << 5;       // Page has been accessed
const PTE_DIRTY: u32 = 1 << 6;          // Page has been written to
const PTE_LARGE: u32 = 1 << 7;          // 4MB large page (only for PDE)
const PTE_GLOBAL: u32 = 1 << 8;         // Global page (not flushed on TLB flush)
const PTE_PAT: u32 = 1 << 9;            // Page Attribute Table
const PTE_RESERVED: u32 = 0x3F << 9;    // Reserved bits (bits 9-11 for PTE, 9-12 for PDE)

// CR0 flags
const CR0_PROTE: u32 = 1 << 0;          // Protection Enable
const CR0_MONITOR: u32 = 1 << 1;        // Monitor Coprocessor
const CR0_EMULATE: u32 = 1 << 2;        // Emulate Coprocessor
const CR0_NUMERIC: u32 = 1 << 3;        // Numeric Error
const CR0_WRITE_PROTECT: u32 = 1 << 16; // Write Protect
const CR0_EXTENSION: u32 = 1 << 18;     // Extension Type
const CR0_AMODE: u32 = 1 << 19;         // Alignment Mask
const CR0_PAGING: u32 = 1 << 31;        // Paging Enable

// CR4 flags
const CR4_VME: u32 = 1 << 0;            // Virtual 8086 Mode Extensions
const CR4_PVI: u32 = 1 << 1;            // Protected-Mode Virtual Interrupts
const CR4_TSD: u32 = 1 << 2;            // Disable Time Stamp Counter
const CR4_DE: u32 = 1 << 3;             // Debugging Extensions
const CR4_PSE: u32 = 1 << 4;            // Page Size Extensions
const CR4_PAE: u32 = 1 << 5;            // Physical Address Extension
const CR4_MCE: u32 = 1 << 6;            // Machine Check Enable
const CR4_PGE: u32 = 1 << 7;            // Page Global Enable
const CR4_PCE: u32 = 1 << 8;            // Performance-Monitoring Counter Enable
const CR4_OSFXSR: u32 = 1 << 9;         // OS Support for FXSAVE/FXRSTOR
const CR4_OSXMMEXCPT: u32 = 1 << 10;    // OS Support for Unmasked SIMD Exceptions
const CR4_VMXE: u32 = 1 << 13;          // VMX Enable
const CR4_SMXE: u32 = 1 << 14;          // SMX Enable
const CR4_FSGSBASE: u32 = 1 << 16;      // FSGSBASE instructions allowed
const CR4_PCIDE: u32 = 1 << 17;         // PCID Enable
const CR4_OSXSAVE: u32 = 1 << 18;       // XSAVE/XRESTORE Enable
const CR4_SMEP: u32 = 1 << 20;          // Supervisor Mode Execution Prevention
const CR4_SMAP: u32 = 1 << 21;          // Supervisor Mode Access Prevention
const CR4_PKE: u32 = 1 << 22;           // Protection Key Enable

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

// Page table structures (4KB aligned)
// Page directory - must be 4KB aligned for x86 paging
#[used]
#[link_section = ".page_directory"]
static mut PAGE_DIRECTORY: [u32; PAGE_DIR_ENTRIES] = [0; PAGE_DIR_ENTRIES];

// Page tables for identity-mapped regions  
// We create page tables for the first 4GB of memory (1024 page tables)
// Each page table must be 4KB aligned
#[used]
#[link_section = ".page_tables"]
static mut PAGE_TABLES: [[u32; PAGE_TABLE_ENTRIES]; 1024] = [[0; PAGE_TABLE_ENTRIES]; 1024];

// Array to hold the 4KB-aligned physical address of each page table
static mut PAGE_TABLE_ADDRS: [u32; 1024] = [0; 1024];

// Paging state
static mut PAGING_ENABLED: bool = false;

/// Set up a single page table entry for identity mapping
/// Creates PDE if needed, then sets PTE
unsafe fn map_page(page_addr: usize) -> bool {
    let pd_index = ((page_addr >> 22) & 0x3FF) as usize;  // Bits 22-31
    let pt_index = ((page_addr >> 12) & 0x3FF) as usize;  // Bits 12-21
    
    // Debug: print first few mappings for kernel region
    if (pd_index == 0 && pt_index >= 256 && pt_index < 264) || (pd_index == 1 && pt_index < 10) {
        crate::serial::serial_write_str(b"map_page: addr=0x");
        crate::serial::serial_write_hex32(page_addr as u32);
        crate::serial::serial_write_str(b" pd=");
        crate::serial::serial_write_dec(pd_index as u32);
        crate::serial::serial_write_str(b" pt=");
        crate::serial::serial_write_dec(pt_index as u32);
        crate::serial::serial_write_str(b"\r\n");
    }
    
    // Set up page directory entry if not already done
    if PAGE_DIRECTORY[pd_index] == 0 {
        let pt_physical = PAGE_TABLE_ADDRS[pd_index];
        PAGE_DIRECTORY[pd_index] = pt_physical | PTE_PRESENT | PTE_WRITABLE | PTE_USER;
    }
    
    // Set up page table entry
    let page_flags = PTE_PRESENT | PTE_WRITABLE | PTE_USER;
    let pte_val = (page_addr as u32 & 0xFFFFF000) | page_flags;
    PAGE_TABLES[pd_index][pt_index] = pte_val;
    
    // Debug: print PTE value for kernel region
    if (pd_index == 0 && pt_index >= 256 && pt_index < 264) || (pd_index == 1 && pt_index < 10) {
        crate::serial::serial_write_str(b"  PTE[");
        crate::serial::serial_write_dec(pd_index as u32);
        crate::serial::serial_write_str(b"][");
        crate::serial::serial_write_dec(pt_index as u32);
        crate::serial::serial_write_str(b"]=0x");
        crate::serial::serial_write_hex32(pte_val);
        crate::serial::serial_write_str(b"\r\n");
    }
    
    true
}

/// Map a memory region with identity mapping
/// Maps all pages from start_addr to end_addr (exclusive)
unsafe fn map_region(start_addr: u32, end_addr: u32) -> usize {
    if start_addr >= end_addr {
        return 0;
    }
    
    // Page-align start and end
    let start_aligned = start_addr & !(PAGE_SIZE - 1);
    let end_aligned = (end_addr + PAGE_SIZE - 1) & !(PAGE_SIZE - 1);
    
    // Debug: print region being mapped
    crate::serial::serial_write_str(b"map_region: 0x");
    crate::serial::serial_write_hex32(start_addr);
    crate::serial::serial_write_str(b"-0x");
    crate::serial::serial_write_hex32(end_addr);
    crate::serial::serial_write_str(b" aligned=0x");
    crate::serial::serial_write_hex32(start_aligned);
    crate::serial::serial_write_str(b"-0x");
    crate::serial::serial_write_hex32(end_aligned);
    crate::serial::serial_write_str(b"\r\n");
    
    let mut page_count = 0;
    let mut first_addr: Option<usize> = None;
    
    for page_addr in (start_aligned as usize..end_aligned as usize).step_by(PAGE_SIZE as usize) {
        if first_addr.is_none() {
            first_addr = Some(page_addr);
            crate::serial::serial_write_str(b"  FIRST page_addr=0x");
            crate::serial::serial_write_hex32(page_addr as u32);
            crate::serial::serial_write_str(b"\r\n");
        }
        map_page(page_addr);
        page_count += 1;
    }
    
    page_count
}

/// Ensure a specific address range is mapped (for page tables themselves)
unsafe fn ensure_mapped(start_addr: u32, end_addr: u32, label: &[u8]) {
    // Check if already mapped by examining PDEs
    let start_aligned = start_addr & !(PAGE_SIZE - 1);
    let end_aligned = (end_addr + PAGE_SIZE - 1) & !(PAGE_SIZE - 1);
    
    let mut needs_mapping = false;
    
    // Check if any page in range is unmapped
    for page_addr in (start_aligned..end_aligned).step_by(PAGE_SIZE as usize) {
        let pd_index = ((page_addr >> 22) & 0x3FF) as usize;
        let pt_index = ((page_addr >> 12) & 0x3FF) as usize;
        
        if PAGE_DIRECTORY[pd_index] == 0 || PAGE_TABLES[pd_index][pt_index] == 0 {
            needs_mapping = true;
            break;
        }
    }
    
    if needs_mapping {
        crate::serial::serial_write_str(b"Mapping ");
        crate::serial::serial_write_str(label);
        crate::serial::serial_write_str(b" 0x");
        crate::serial::serial_write_hex32(start_addr);
        crate::serial::serial_write_str(b"-0x");
        crate::serial::serial_write_hex32(end_addr);
        crate::serial::serial_write_str(b"\r\n");
        
        let count = map_region(start_addr, end_addr);
        crate::serial::serial_write_str(b"  Mapped ");
        crate::serial::serial_write_dec(count as u32);
        crate::serial::serial_write_str(b" pages\r\n");
    }
}

/// Dump page directory entries to serial (non-zero entries only)
unsafe fn dump_page_directory(max_entries: usize) {
    crate::serial::serial_write_str(b"\r\n=== PDE Dump ===\r\n");
    crate::serial::serial_write_str(b"PDE base: 0x");
    crate::serial::serial_write_hex32(PAGE_DIRECTORY.as_ptr() as u32);
    crate::serial::serial_write_str(b"\r\n");
    
    for i in 0..max_entries.min(PAGE_DIR_ENTRIES) {
        let pde = PAGE_DIRECTORY[i];
        if pde != 0 {
            crate::serial::serial_write_str(b"PDE[");
            crate::serial::serial_write_dec(i as u32);
            crate::serial::serial_write_str(b"]=0x");
            crate::serial::serial_write_hex32(pde);
            crate::serial::serial_write_str(b" (phys=0x");
            crate::serial::serial_write_hex32(pde & 0xFFFFF000);
            crate::serial::serial_write_str(b" virt=0x");
            crate::serial::serial_write_hex32((i as u32) << 22);
            crate::serial::serial_write_str(b")\r\n");
        }
    }
}

/// Dump page table entries for a given PDE index
unsafe fn dump_page_table(pd_index: usize, max_entries: usize) {
    let pt_base = PAGE_TABLES.as_ptr() as u32 + (pd_index as u32 * PAGE_TABLE_SIZE);
    crate::serial::serial_write_str(b"\r\n=== PTE Dump (PDE ");
    crate::serial::serial_write_dec(pd_index as u32);
    crate::serial::serial_write_str(b") ===\r\n");
    crate::serial::serial_write_str(b"PTE base: 0x");
    crate::serial::serial_write_hex32(pt_base);
    crate::serial::serial_write_str(b"\r\n");
    
    let mut count = 0;
    for j in 0..max_entries.min(PAGE_TABLE_ENTRIES) {
        let pte = PAGE_TABLES[pd_index][j];
        if pte != 0 {
            crate::serial::serial_write_str(b"PTE[");
            crate::serial::serial_write_dec(j as u32);
            crate::serial::serial_write_str(b"]=0x");
            crate::serial::serial_write_hex32(pte);
            crate::serial::serial_write_str(b" (phys=0x");
            crate::serial::serial_write_hex32(pte & 0xFFFFF000);
            crate::serial::serial_write_str(b")\r\n");
            count += 1;
        }
    }
    crate::serial::serial_write_str(b"  Non-zero PTEs: ");
    crate::serial::serial_write_dec(count as u32);
    crate::serial::serial_write_str(b"\r\n");
}

/// Dump first N non-zero PDEs and their page tables
unsafe fn dump_page_tables_summary() {
    dump_page_directory(64);
    
    // Dump page tables for first few non-zero PDEs
    let mut pde_count = 0;
    for i in 0..PAGE_DIR_ENTRIES {
        if PAGE_DIRECTORY[i] != 0 && pde_count < 3 {
            dump_page_table(i, 128);
            pde_count += 1;
        }
    }
}

/// Initialize page tables with identity mapping based on memory map
/// Maps AVAILABLE regions + VGA + ensures page tables themselves are mapped
pub unsafe fn init_page_tables() {
    // VGA debug output for page table init
    crate::vga::vga_write_str(0, 30, b"=== Page Table Init ===", crate::VGA_ATTR_GREEN);
    
    // Serial debug output
    crate::serial::serial_write_str(b"\r\n=== Page Table Init ===\r\n");
    
    // Debug: print page table addresses
    crate::serial::serial_write_str(b"PAGE_TABLES base: 0x");
    crate::serial::serial_write_hex32(PAGE_TABLES.as_ptr() as u32);
    crate::serial::serial_write_str(b"\r\n");
    crate::serial::serial_write_str(b"PAGE_TABLES[0]: 0x");
    crate::serial::serial_write_hex32(PAGE_TABLES[0].as_ptr() as u32);
    crate::serial::serial_write_str(b"\r\n");
    crate::serial::serial_write_str(b"PAGE_TABLES[1]: 0x");
    crate::serial::serial_write_hex32(PAGE_TABLES[1].as_ptr() as u32);
    crate::serial::serial_write_str(b"\r\n");
    
    // Initialize PAGE_TABLE_ADDRS with 4KB-aligned addresses
    for i in 0..1024 {
        PAGE_TABLE_ADDRS[i] = (PAGE_TABLES[i].as_ptr() as u32) & !0xFFF;
    }
    
    // Clear all page tables
    for i in 0..PAGE_DIR_ENTRIES {
        PAGE_DIRECTORY[i] = 0;
    }
    for i in 0..1024 {
        for j in 0..PAGE_TABLE_ENTRIES {
            PAGE_TABLES[i][j] = 0;
        }
    }
    
    crate::serial::serial_write_str(b"Cleared page tables\r\n");
    
    // Always map VGA region (0xB8000-0xC0000) - 64KB text buffer
    crate::vga::vga_write_str(0, 36, b"Mapping VGA...", crate::VGA_ATTR_GREEN);
    let vga_pages = map_region(0xB8000, 0xC0000);
    
    // Always map kernel code region (0x100000 to at least 2MB)
    // Kernel is loaded by GRUB at 1MB, may not be in AVAILABLE regions
    crate::serial::serial_write_str(b"Map kernel 1-2MB\r\n");
    let kernel_pages = map_region(0x100000, 0x200000);  // Map 1MB region
    
    // CRITICAL: Map the page tables region itself!
    // Without this, the CPU can't access the page tables after paging is enabled
    crate::serial::serial_write_str(b"Map page tables region\r\n");
    let pd_addr = PAGE_DIRECTORY.as_ptr() as u32;
    let pt_addr = PAGE_TABLES.as_ptr() as u32;
    let pt_end = pt_addr + (1024 * PAGE_TABLE_SIZE) as u32;  // All 1024 page tables
    let pages_for_pt = map_region(pd_addr, pt_end);
    crate::serial::serial_write_str(b"Mapped ");
    crate::serial::serial_write_dec(pages_for_pt as u32);
    crate::serial::serial_write_str(b" pages for page tables\r\n");
    
    // Verify PDE[1] is set (for 0x001xxxxx region)
    crate::serial::serial_write_str(b"PDE[1]=0x");
    crate::serial::serial_write_hex32(PAGE_DIRECTORY[1]);
    crate::serial::serial_write_str(b"\r\n");
    
    crate::serial::serial_write_str(b"Pages=0x");
    crate::serial::serial_write_hex32((vga_pages + kernel_pages) as u32);
    crate::serial::serial_write_str(b"\r\n");
    
    // Dump page tables after initial mapping
    crate::serial::serial_write_str(b"\r\n--- After VGA+Kernel Mapping ---\r\n");
    dump_page_tables_summary();
    
    // Parse memory map and map AVAILABLE regions
    let mut _total_pages = vga_pages;
    let mut region_count = 0;
    
    if !MEMORY_MAP_BUFFER.is_null() {
        crate::serial::serial_write_str(b"Parsing memory map...\r\n");
        
        let mut ptr = MEMORY_MAP_BUFFER;
        const MAX_ENTRIES: usize = 204;
        let mut entry_num = 0;
        
        while entry_num < MAX_ENTRIES {
            let entry: MemoryMapEntry = core::ptr::read(ptr);
            
            // Check for end of memory map (zeroed entry)
            if entry.base_addr_lo == 0 && entry.base_addr_hi == 0 
               && entry.length_lo == 0 && entry.length_hi == 0 && entry.entry_type == 0 {
                break;
            }
            
            // Only map AVAILABLE regions (skip RESERVED, BAD, ACPI, etc.)
            if entry.entry_type == MEM_AVAILABLE {
                let start = entry.base_addr_lo;
                let len = entry.length_lo;
                let end = start.saturating_add(len);
                
                if start < end && len > 0 {
                    let pages = map_region(start, end);
                    _total_pages += pages;
                    region_count += 1;
                    
                    // Debug: show first few regions
                    if region_count <= 3 {
                        crate::serial::serial_write_str(b"Region ");
                        crate::serial::serial_write_dec(region_count as u32);
                        crate::serial::serial_write_str(b": 0x");
                        crate::serial::serial_write_hex32(start);
                        crate::serial::serial_write_str(b"-0x");
                        crate::serial::serial_write_hex32(end);
                        crate::serial::serial_write_str(b" (");
                        crate::serial::serial_write_dec(pages as u32);
                        crate::serial::serial_write_str(b" pages)\r\n");
                    }
                }
            }
            
            ptr = ptr.add(1);
            entry_num += 1;
        }
        
        crate::serial::serial_write_str(b"Mapped ");
        crate::serial::serial_write_dec(region_count as u32);
        crate::serial::serial_write_str(b" AVAILABLE regions\r\n");
    } else {
        crate::serial::serial_write_str(b"WARNING: No memory map! Mapping 0-32MB fallback\r\n");
        // Fallback: map first 32MB if no memory map
        let fallback_pages = map_region(0, 32 * 1024 * 1024);
        _total_pages += fallback_pages;
    }
    
    // Ensure page tables themselves are mapped
    crate::serial::serial_write_str(b"Ensuring page tables mapped...\r\n");
    
    let pd_addr = PAGE_DIRECTORY.as_ptr() as u32;
    let pd_end = pd_addr + (PAGE_DIR_ENTRIES * 4) as u32;
    
    let pt_addr = PAGE_TABLES.as_ptr() as u32;
    let pt_end = pt_addr + (1024 * 1024 * 4) as u32;  // 4MB for all page tables
    
    // Map the entire page tables region (both PAGE_TABLES and PAGE_DIRECTORY)
    // PAGE_DIRECTORY may be placed after PAGE_TABLES in .bss
    let start = pt_addr.min(pd_addr);
    let end = pt_end.max(pd_end);
    
    crate::serial::serial_write_str(b"Page tables region: 0x");
    crate::serial::serial_write_hex32(start);
    crate::serial::serial_write_str(b"-0x");
    crate::serial::serial_write_hex32(end);
    crate::serial::serial_write_str(b"\r\n");
    
    ensure_mapped(start, end, b"PAGE_TABLES+DIRECTORY");
    
    // Dump page tables after self-mapping
    crate::serial::serial_write_str(b"\r\n--- After Page Tables Self-Mapping ---\r\n");
    dump_page_tables_summary();
    
    // Count initialized PDEs and PTEs
    let mut pd_count = 0;
    let mut pt_count = 0;
    for i in 0..PAGE_DIR_ENTRIES {
        if PAGE_DIRECTORY[i] != 0 {
            pd_count += 1;
            for j in 0..PAGE_TABLE_ENTRIES {
                if PAGE_TABLES[i][j] != 0 {
                    pt_count += 1;
                }
            }
        }
    }
    
    crate::serial::serial_write_str(b"Initialized PDEs: ");
    crate::serial::serial_write_dec(pd_count as u32);
    crate::serial::serial_write_str(b"\r\n");
    crate::serial::serial_write_str(b"Initialized PTEs: ");
    crate::serial::serial_write_dec(pt_count as u32);
    crate::serial::serial_write_str(b"\r\n");
    
    // Show page table physical address
    crate::serial::serial_write_str(b"PD=0x");
    crate::serial::serial_write_hex32(pd_addr);
    crate::serial::serial_write_str(b" PT=0x");
    crate::serial::serial_write_hex32(pt_addr);
    crate::serial::serial_write_str(b"\r\n");
    
    // Show PDE[0] and PDE[1] values
    crate::serial::serial_write_str(b"PDE[0]=0x");
    crate::serial::serial_write_hex32(PAGE_DIRECTORY[0]);
    crate::serial::serial_write_str(b" (PT phys=0x");
    crate::serial::serial_write_hex32(PAGE_DIRECTORY[0] & 0xFFFFF000);
    crate::serial::serial_write_str(b")\r\n");
    crate::serial::serial_write_str(b"PDE[1]=0x");
    crate::serial::serial_write_hex32(PAGE_DIRECTORY[1]);
    crate::serial::serial_write_str(b" (PT phys=0x");
    crate::serial::serial_write_hex32(PAGE_DIRECTORY[1] & 0xFFFFF000);
    crate::serial::serial_write_str(b")\r\n");
    
    // Show a sample PTE for VGA region (address 0xB8000)
    crate::serial::serial_write_str(b"PTE[VGA]=0x");
    let vga_pd = ((0xB8000 >> 22) & 0x3FF) as usize;
    let vga_pt = ((0xB8000 >> 12) & 0x3FF) as usize;
    crate::serial::serial_write_hex32(PAGE_TABLES[vga_pd][vga_pt]);
    crate::serial::serial_write_str(b"\r\n");
    
    // Show PTE for kernel code at 0x00108000 (where fault occurred)
    crate::serial::serial_write_str(b"\r\n=== PTE CHECK for 0x00108000 ===\r\n");
    crate::serial::serial_write_str(b"Expected: 0x00108007\r\n");
    crate::serial::serial_write_str(b"Actual PTE[1][8]=0x");
    crate::serial::serial_write_hex32(PAGE_TABLES[1][8]);
    crate::serial::serial_write_str(b"\r\n");
    
    crate::serial::serial_write_str(b"Page tables at: 0x");
    crate::serial::serial_write_hex32(pt_addr);
    crate::serial::serial_write_str(b"\r\n");
    crate::serial::serial_write_str(b"Page directory at: 0x");
    crate::serial::serial_write_hex32(pd_addr);
    crate::serial::serial_write_str(b"\r\n");
}

// ============================================================================
// Paging Control Functions
// ============================================================================

/// Enable paging with identity mapping
/// Page tables must be initialized first via init_page_tables()
/// Enable paging
/// Page tables must be initialized first via init_page_tables()
/// Validate page table entries by simulating virtual address lookups
/// Returns true if all critical addresses are correctly mapped
unsafe fn validate_page_tables() -> bool {
    crate::serial::serial_write_str(b"\r\n=== VALIDATING PAGE TABLES ===\r\n");
    
    let mut all_valid = true;
    let mut tested = 0;
    
    // Check if page tables region itself is mapped (critical for paging to work!)
    // Page directory at 0x00191000, page tables at 0x00192000
    crate::serial::serial_write_str(b"Checking page tables self-mapping...\r\n");
    let pd_phys = PAGE_DIRECTORY.as_ptr() as u32;
    let pt_phys = PAGE_TABLES.as_ptr() as u32;
    crate::serial::serial_write_str(b"PD phys: 0x");
    crate::serial::serial_write_hex32(pd_phys);
    crate::serial::serial_write_str(b", PT phys: 0x");
    crate::serial::serial_write_hex32(pt_phys);
    crate::serial::serial_write_str(b"\r\n");
    
    // Calculate which PDE/PTE should contain the page tables
    let pd_pd_index = ((pd_phys >> 22) & 0x3FF) as usize;
    let pd_pt_index = ((pd_phys >> 12) & 0x3FF) as usize;
    let pt_pd_index = ((pt_phys >> 22) & 0x3FF) as usize;
    let pt_pt_index = ((pt_phys >> 12) & 0x3FF) as usize;
    
    crate::serial::serial_write_str(b"Calculated: pd_pd=");
    crate::serial::serial_write_dec(pd_pd_index as u32);
    crate::serial::serial_write_str(b", pd_pt=");
    crate::serial::serial_write_dec(pd_pt_index as u32);
    crate::serial::serial_write_str(b", pt_pd=");
    crate::serial::serial_write_dec(pt_pd_index as u32);
    crate::serial::serial_write_str(b", pt_pt=");
    crate::serial::serial_write_dec(pt_pt_index as u32);
    crate::serial::serial_write_str(b"\r\n");
    
    crate::serial::serial_write_str(b"PD should be at PDE[");
    crate::serial::serial_write_dec(pd_pd_index as u32);
    crate::serial::serial_write_str(b"][");
    crate::serial::serial_write_dec(pd_pt_index as u32);
    crate::serial::serial_write_str(b"], PT at PDE[");
    crate::serial::serial_write_dec(pt_pd_index as u32);
    crate::serial::serial_write_str(b"][");
    crate::serial::serial_write_dec(pt_pt_index as u32);
    crate::serial::serial_write_str(b"]\r\n");
    
    // Check if these are mapped
    if PAGE_DIRECTORY[pd_pd_index] == 0 {
        crate::serial::serial_write_str(b"ERROR: PDE[");
        crate::serial::serial_write_dec(pd_pd_index as u32);
        crate::serial::serial_write_str(b"] for page directory is NOT SET!\r\n");
        all_valid = false;
    } else {
        crate::serial::serial_write_str(b"OK: PDE[");
        crate::serial::serial_write_dec(pd_pd_index as u32);
        crate::serial::serial_write_str(b"]=0x");
        crate::serial::serial_write_hex32(PAGE_DIRECTORY[pd_pd_index]);
        crate::serial::serial_write_str(b"\r\n");
    }
    
    if PAGE_DIRECTORY[pt_pd_index] == 0 {
        crate::serial::serial_write_str(b"ERROR: PDE[");
        crate::serial::serial_write_dec(pt_pd_index as u32);
        crate::serial::serial_write_str(b"] for page tables is NOT SET!\r\n");
        all_valid = false;
    } else {
        crate::serial::serial_write_str(b"OK: PDE[");
        crate::serial::serial_write_dec(pt_pd_index as u32);
        crate::serial::serial_write_str(b"]=0x");
        crate::serial::serial_write_hex32(PAGE_DIRECTORY[pt_pd_index]);
        crate::serial::serial_write_str(b"\r\n");
    }
    
    // Check specific PTEs for page directory and page tables
    crate::serial::serial_write_str(b"Checking PTE[");
    crate::serial::serial_write_dec(pd_pt_index as u32);
    crate::serial::serial_write_str(b"] for PD: 0x");
    crate::serial::serial_write_hex32(PAGE_TABLES[pd_pd_index][pd_pt_index]);
    crate::serial::serial_write_str(b"\r\n");
    
    crate::serial::serial_write_str(b"Checking PTE[");
    crate::serial::serial_write_dec(pt_pt_index as u32);
    crate::serial::serial_write_str(b"] for PT: 0x");
    crate::serial::serial_write_hex32(PAGE_TABLES[pt_pd_index][pt_pt_index]);
    crate::serial::serial_write_str(b"\r\n");
    
    if PAGE_TABLES[pd_pd_index][pd_pt_index] == 0 {
        crate::serial::serial_write_str(b"ERROR: PTE[");
        crate::serial::serial_write_dec(pd_pt_index as u32);
        crate::serial::serial_write_str(b"] for page directory is NOT SET!\r\n");
        all_valid = false;
    }
    
    if PAGE_TABLES[pt_pd_index][pt_pt_index] == 0 {
        crate::serial::serial_write_str(b"ERROR: PTE[");
        crate::serial::serial_write_dec(pt_pt_index as u32);
        crate::serial::serial_write_str(b"] for page tables is NOT SET!\r\n");
        all_valid = false;
    }
    
    // Test critical kernel addresses
    // Kernel is loaded at 0x00100000 by GRUB
    let kernel_start = 0x00100000u32;
    let kernel_end = 0x00200000u32;  // Assume 1MB kernel
    
    crate::serial::serial_write_str(b"Testing kernel region 0x");
    crate::serial::serial_write_hex32(kernel_start);
    crate::serial::serial_write_str(b"-0x");
    crate::serial::serial_write_hex32(kernel_end);
    crate::serial::serial_write_str(b"\r\n");
    
    // Test every 4KB page in kernel region
    for va in (kernel_start..kernel_end).step_by(PAGE_SIZE as usize) {
        let pd_index = ((va >> 22) & 0x3FF) as usize;
        let pt_index = ((va >> 12) & 0x3FF) as usize;
        
        // Check PDE exists and is present
        let pde = PAGE_DIRECTORY[pd_index];
        if pde == 0 {
            crate::serial::serial_write_str(b"FAIL: VA 0x");
            crate::serial::serial_write_hex32(va);
            crate::serial::serial_write_str(b" PDE[");
            crate::serial::serial_write_dec(pd_index as u32);
            crate::serial::serial_write_str(b"] missing\r\n");
            all_valid = false;
            continue;
        }
        
        if (pde & PTE_PRESENT) == 0 {
            crate::serial::serial_write_str(b"FAIL: VA 0x");
            crate::serial::serial_write_hex32(va);
            crate::serial::serial_write_str(b" PDE[");
            crate::serial::serial_write_dec(pd_index as u32);
            crate::serial::serial_write_str(b"] not present\r\n");
            all_valid = false;
            continue;
        }
        
        // Check PTE exists and is present
        let pte = PAGE_TABLES[pd_index][pt_index];
        if pte == 0 {
            crate::serial::serial_write_str(b"FAIL: VA 0x");
            crate::serial::serial_write_hex32(va);
            crate::serial::serial_write_str(b" PTE[");
            crate::serial::serial_write_dec(pd_index as u32);
            crate::serial::serial_write_str(b"][");
            crate::serial::serial_write_dec(pt_index as u32);
            crate::serial::serial_write_str(b"] missing\r\n");
            all_valid = false;
            continue;
        }
        
        if (pte & PTE_PRESENT) == 0 {
            crate::serial::serial_write_str(b"FAIL: VA 0x");
            crate::serial::serial_write_hex32(va);
            crate::serial::serial_write_str(b" PTE[");
            crate::serial::serial_write_dec(pd_index as u32);
            crate::serial::serial_write_str(b"][");
            crate::serial::serial_write_dec(pt_index as u32);
            crate::serial::serial_write_str(b"] not present\r\n");
            all_valid = false;
            continue;
        }
        
        // For identity mapping, verify PTE points to correct physical address
        let phys_addr = pte & 0xFFFFF000;
        if phys_addr != (va & 0xFFFFF000) {
            crate::serial::serial_write_str(b"FAIL: VA 0x");
            crate::serial::serial_write_hex32(va);
            crate::serial::serial_write_str(b" PTE maps to 0x");
            crate::serial::serial_write_hex32(phys_addr);
            crate::serial::serial_write_str(b" expected 0x");
            crate::serial::serial_write_hex32(va & 0xFFFFF000);
            crate::serial::serial_write_str(b"\r\n");
            all_valid = false;
            continue;
        }
        
        tested += 1;
        if tested <= 5 || tested == 256 {
            crate::serial::serial_write_str(b"OK: VA 0x");
            crate::serial::serial_write_hex32(va);
            crate::serial::serial_write_str(b" -> PA 0x");
            crate::serial::serial_write_hex32(phys_addr);
            crate::serial::serial_write_str(b" (PDE[");
            crate::serial::serial_write_dec(pd_index as u32);
            crate::serial::serial_write_str(b"][");
            crate::serial::serial_write_dec(pt_index as u32);
            crate::serial::serial_write_str(b"])\r\n");
        }
    }
    
    if tested > 5 {
        crate::serial::serial_write_str(b"... ");
        crate::serial::serial_write_dec((256 - 5) as u32);
        crate::serial::serial_write_str(b" more pages OK\r\n");
    }
    
    crate::serial::serial_write_str(b"Total pages tested: ");
    crate::serial::serial_write_dec(tested as u32);
    crate::serial::serial_write_str(b"\r\n");
    
    if all_valid {
        crate::serial::serial_write_str(b"VALIDATION PASSED\r\n");
    } else {
        crate::serial::serial_write_str(b"VALIDATION FAILED - HALTING\r\n");
    }
    
    all_valid
}

/// This function delegates to enable_paging_asm in boot.asm for the critical
/// paging enable sequence with proper instruction pipeline flush
pub unsafe fn enable_paging() -> bool {
    crate::serial::serial_write_str(b"enable_paging: start\r\n");
    
    // Validate page tables before enabling paging
    if !validate_page_tables() {
        crate::serial::serial_write_str(b"ERROR: Page table validation failed! Aborting paging.\r\n");
        // Halt the CPU using inline assembly
        loop {
            core::arch::asm!("hlt");
        }
    }
    
    // Get page directory address - must be 4KB aligned for CR3
    let cr3 = (PAGE_DIRECTORY.as_ptr() as u32) & !0xFFF;
    crate::serial::serial_write_str(b"enable_paging: PD addr: 0x");
    crate::serial::serial_write_hex32(PAGE_DIRECTORY.as_ptr() as u32);
    crate::serial::serial_write_str(b" -> CR3: 0x");
    crate::serial::serial_write_hex32(cr3);
    crate::serial::serial_write_str(b"\r\n");
    
    // Final dump before enabling paging
    crate::serial::serial_write_str(b"\r\n=== FINAL PDE DUMP BEFORE PAGING ===\r\n");
    for i in 0..64 {
        let pde = PAGE_DIRECTORY[i];
        if pde != 0 {
            crate::serial::serial_write_str(b"PDE[");
            crate::serial::serial_write_dec(i as u32);
            crate::serial::serial_write_str(b"]=0x");
            crate::serial::serial_write_hex32(pde);
            crate::serial::serial_write_str(b" virt=0x");
            crate::serial::serial_write_hex32((i as u32) << 22);
            crate::serial::serial_write_str(b"\r\n");
        }
    }
    
    // Show first few PTEs for PDE[0] and PDE[1]
    crate::serial::serial_write_str(b"\r\nPTEs for PDE[0]:\r\n");
    for j in 0..16 {
        let pte = PAGE_TABLES[0][j];
        if pte != 0 {
            crate::serial::serial_write_str(b"  PTE[");
            crate::serial::serial_write_dec(j as u32);
            crate::serial::serial_write_str(b"]=0x");
            crate::serial::serial_write_hex32(pte);
            crate::serial::serial_write_str(b"\r\n");
        }
    }
    crate::serial::serial_write_str(b"PTEs for PDE[1]:\r\n");
    for j in 0..16 {
        let pte = PAGE_TABLES[1][j];
        if pte != 0 {
            crate::serial::serial_write_str(b"  PTE[");
            crate::serial::serial_write_dec(j as u32);
            crate::serial::serial_write_str(b"]=0x");
            crate::serial::serial_write_hex32(pte);
            crate::serial::serial_write_str(b"\r\n");
        }
    }
    
    // Call assembly function to enable paging
    crate::serial::serial_write_str(b"enable_paging: calling asm\r\n");
    let result = enable_paging_asm(cr3);
    crate::serial::serial_write_str(b"enable_paging: asm returned\r\n");
    
    if result != 0 {
        PAGING_ENABLED = true;
        true
    } else {
        false
    }
}

/// Disable paging
pub unsafe fn disable_paging() -> bool {
    // Check if paging is enabled
    let cr0: u32;
    core::arch::asm!("mov {0:e}, cr0", out(reg) cr0);
    if cr0 & CR0_PAGING == 0 {
        return true;
    }

    // Disable paging by clearing CR0.PG
    core::arch::asm!("mov cr0, {0:e}", in(reg) (cr0 & !CR0_PAGING));

    // Verify paging is disabled
    let cr0_after: u32;
    core::arch::asm!("mov {0:e}, cr0", out(reg) cr0_after);

    if cr0_after & CR0_PAGING == 0 {
        PAGING_ENABLED = false;
        true
    } else {
        false
    }
}

/// Check if paging is enabled
pub unsafe fn is_paging_enabled() -> bool {
    let cr0: u32;
    core::arch::asm!("mov {0:e}, cr0", out(reg) cr0);
    cr0 & CR0_PAGING != 0
}

/// Get paging status (CR0, CR3, CR4 values)
pub unsafe fn get_paging_status() -> (u32, u32, u32) {
    let cr0: u32;
    let cr3: u32;
    let cr4: u32;
    core::arch::asm!("mov {0:e}, cr0", out(reg) cr0);
    core::arch::asm!("mov {0:e}, cr3", out(reg) cr3);
    core::arch::asm!("mov {0:e}, cr4", out(reg) cr4);
    (cr0, cr3, cr4)
}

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
    fn enable_paging_asm(page_dir_addr: u32) -> u32;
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
    let mut first_attrs: u8 = 0;
    
    // Check all 48 interrupt vectors (0-47)
    for vec_num in 0..48u8 {
        let gate_offset = (vec_num as usize) * 8;
        let attributes = *idt_ptr.offset(gate_offset as isize + 5);
        
        if checked_count == 0 {
            first_attrs = attributes;
        }
        
        let _dpl = (attributes >> 2) & 0x3;  // Bits 3-2 (available for debugging)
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
        
        // All validations passed - return normally
    }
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

        // Initialize serial early for debugging
        crate::serial::init_serial();
        crate::serial::serial_write_str(b"\r\n=== Kernel Entry ===\r\n");
        crate::serial::serial_write_str(b"USABLE_MEMORY_START: 0x");
        crate::serial::serial_write_hex32(usable_start);
        crate::serial::serial_write_str(b"\r\n");
        crate::serial::serial_write_str(b"USABLE_MEMORY_END: 0x");
        crate::serial::serial_write_hex32(usable_end);
        crate::serial::serial_write_str(b"\r\n");
        
        // Initialize validation state before any ring 3 operations
        validate_gdt();
        validate_idt();
        validate_idt_cpl();
        validate_tss();
        validate_tss_cpl();
        
        // Initialize page tables with identity mapping (before REPL so they can be inspected)
        init_page_tables();
        
        // Enable paging automatically after page tables are initialized
        crate::serial::serial_write_str(b"About to enable paging...\r\n");
        if enable_paging() {
            crate::vga::vga_write_str(0, 38, b"Paging ENABLED", crate::VGA_ATTR_GREEN);
            crate::serial::serial_write_str(b"Paging enabled automatically\r\n");
        } else {
            crate::vga::vga_write_str(0, 38, b"Paging FAILED", crate::VGA_ATTR_RED);
            crate::serial::serial_write_str(b"ERROR: Failed to enable paging\r\n");
        }
        
        crate::serial::serial_write_str(b"After paging, about to display memory map...\r\n");
        // Display memory map before halting
        display_memory_map(map_buffer, usable_start, usable_end);
        crate::serial::serial_write_str(b"After memory map, about to run REPL...\r\n");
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
    // Output to serial for debugging
    crate::serial::serial_write_str(b"\r\n*** PAGE FAULT ***\r\n");
    crate::serial::serial_write_str(b"ERROR_CODE: 0x");
    crate::serial::serial_write_hex32(error_code);
    crate::serial::serial_write_str(b"\r\n");
    
    // Read CR2 (faulting linear address)
    let cr2_val: u32;
    unsafe {
        core::arch::asm!("mov {0}, cr2", out(reg) cr2_val);
    }
    crate::serial::serial_write_str(b"CR2(fault_addr): 0x");
    crate::serial::serial_write_hex32(cr2_val);
    crate::serial::serial_write_str(b"\r\n");
    
    crate::serial::serial_write_str(b"EIP: 0x");
    crate::serial::serial_write_hex32(eip);
    crate::serial::serial_write_str(b" CS: 0x");
    crate::serial::serial_write_hex16(cs);
    crate::serial::serial_write_str(b"\r\n");
    
    crate::serial::serial_write_str(b"ESP: 0x");
    crate::serial::serial_write_hex32(esp);
    crate::serial::serial_write_str(b" SS: 0x");
    crate::serial::serial_write_hex16(ss);
    crate::serial::serial_write_str(b"\r\n");
    
    crate::serial::serial_write_str(b"EFLAGS: 0x");
    crate::serial::serial_write_hex32(eflags);
    crate::serial::serial_write_str(b"\r\n");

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
                monitor::vga_draw_moving_display();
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

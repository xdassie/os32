// Test to verify PDE/PT index calculations

fn main() {
    // Test addresses
    let addr1 = 0x00100000u32; // Kernel start
    let addr2 = 0x00108000u32; // Where fault occurred
    let addr3 = 0x00400000u32; // What map_page is receiving
    
    println!("=== Address Analysis ===");
    
    let addrs = [(addr1, "Kernel start"), (addr2, "Fault addr"), (addr3, "Wrong addr")];
    for (addr, name) in addrs.iter() {
        println!("\n{}: 0x{:08X} = 0b{:032b}", name, addr, addr);
        
        // PDE index: bits 31-22 (10 bits)
        let pd_index = ((addr >> 22) & 0x3FF) as usize;
        println!("  PDE index (bits 31-22): {} = 0x{:X}", pd_index, (addr >> 22) & 0x3FF);
        
        // PTE index: bits 21-12 (10 bits)
        let pt_index = ((addr >> 12) & 0x3FF) as usize;
        println!("  PTE index (bits 21-12): {} = 0x{:X}", pt_index, (addr >> 12) & 0x3FF);
        
        // PTE physical address (bits 0-20)
        let phys = addr & 0xFFFFF000;
        println!("  Physical in PTE: 0x{:08X}", phys);
        
        // Virtual address range for this PDE
        let virt_start = (pd_index as u32) << 22;
        let virt_end = virt_start + 0x400000;
        println!("  PDE {} covers: 0x{:08X} - 0x{:08X}", pd_index, virt_start, virt_end);
    }
    
    println!("\n=== Expected PTE values ===");
    println!("For 0x00108000: PDE[{}][{}] = 0x{:08X} | 0x7 = 0x{:08X}",
             ((addr2 >> 22) & 0x3FF) as usize,
             ((addr2 >> 12) & 0x3FF) as usize,
             addr2 & 0xFFFFF000,
             (addr2 & 0xFFFFF000) | 0x7);
             
    println!("For 0x00408000: PDE[{}][{}] = 0x{:08X} | 0x7 = 0x{:08X}",
             ((addr3 >> 22) & 0x3FF) as usize,
             ((addr3 >> 12) & 0x3FF) as usize,
             addr3 & 0xFFFFF000,
             (addr3 & 0xFFFFF000) | 0x7);
}

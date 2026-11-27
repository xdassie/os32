// REPL command implementations (VGA-only)
use super::helpers::*;

/// Write a string to VGA REPL output
unsafe fn repl_write(s: &[u8]) {
    super::main_loop::vga_write_at_cursor(s);
}

/// Write a 32-bit hex value to VGA REPL output
unsafe fn repl_write_hex32(val: u32) {
    let col = super::main_loop::REPL_COL;
    let row = super::main_loop::REPL_ROW;
    vga_write_hex32(col, row, val, 0x0F);
    super::main_loop::REPL_COL += 8;
}

/// Write a 16-bit hex value to VGA REPL output
unsafe fn repl_write_hex16(val: u16) {
    let col = super::main_loop::REPL_COL;
    let row = super::main_loop::REPL_ROW;
    vga_write_hex16(col, row, val, 0x0F);
    super::main_loop::REPL_COL += 4;
}

/// Command: regs - Display all CPU registers
pub fn cmd_regs() {
    unsafe {
        repl_write(b"\r\n=== CPU REGISTERS ===\r\n");

        // Get general purpose registers (split into two asm blocks)
        let (eax, ebx, ecx, edx): (u32, u32, u32, u32);
        core::arch::asm!(
            "mov {0:e}, eax",
            "mov {1:e}, ebx",
            "mov {2:e}, ecx",
            "mov {3:e}, edx",
            out(reg) eax,
            out(reg) ebx,
            out(reg) ecx,
            out(reg) edx
        );

        let (esi, edi, ebp, esp): (u32, u32, u32, u32);
        core::arch::asm!(
            "mov {0:e}, esi",
            "mov {1:e}, edi",
            "mov {2:e}, ebp",
            "mov {3:e}, esp",
            out(reg) esi,
            out(reg) edi,
            out(reg) ebp,
            out(reg) esp
        );

        repl_write(b"EAX=");
        repl_write_hex32(eax);
        repl_write(b" EBX=");
        repl_write_hex32(ebx);
        repl_write(b"\r\n");
        repl_write(b"ECX=");
        repl_write_hex32(ecx);
        repl_write(b" EDX=");
        repl_write_hex32(edx);
        repl_write(b"\r\n");
        repl_write(b"ESI=");
        repl_write_hex32(esi);
        repl_write(b" EDI=");
        repl_write_hex32(edi);
        repl_write(b"\r\n");
        repl_write(b"EBP=");
        repl_write_hex32(ebp);
        repl_write(b" ESP=");
        repl_write_hex32(esp);
        repl_write(b"\r\n");

        // Get segment registers
        let (cs, ds, es, ss): (u16, u16, u16, u16);
        core::arch::asm!(
            "mov {0:x}, cs",
            "mov {1:x}, ds",
            "mov {2:x}, es",
            "mov {3:x}, ss",
            out(reg) cs,
            out(reg) ds,
            out(reg) es,
            out(reg) ss
        );

        repl_write(b"CS=");
        repl_write_hex16(cs);
        repl_write(b" DS=");
        repl_write_hex16(ds);
        repl_write(b" ES=");
        repl_write_hex16(es);
        repl_write(b" SS=");
        repl_write_hex16(ss);
        repl_write(b"\r\n");

        // Get control registers
        let (cr0, cr2, cr3): (u32, u32, u32);
        core::arch::asm!(
            "mov {0:e}, cr0",
            "mov {1:e}, cr2",
            "mov {2:e}, cr3",
            out(reg) cr0,
            out(reg) cr2,
            out(reg) cr3
        );

        repl_write(b"CR0=");
        repl_write_hex32(cr0);
        repl_write(b" CR2=");
        repl_write_hex32(cr2);
        repl_write(b" CR3=");
        repl_write_hex32(cr3);
        repl_write(b"\r\n");

        // Get EFLAGS
        let eflags: u32;
        core::arch::asm!(
            "pushf",
            "pop {0}",
            out(reg) eflags
        );

        repl_write(b"EFLAGS=");
        repl_write_hex32(eflags);
        repl_write(b"\r\n");
    }
}

/// Command: dump <addr> <count> - Dump memory as hex
pub fn cmd_dump(args: &[&str]) {
    if args.len() < 2 {
        unsafe {
            repl_write(b"Usage: dump <addr> <count>\r\n");
        }
        return;
    }

    let addr = match parse_hex(args[0]) {
        Some(a) => a,
        None => {
            unsafe {
                repl_write(b"Invalid address\r\n");
            }
            return;
        }
    };

    let count = match args[1].parse::<usize>() {
        Ok(c) => c.min(256),
        Err(_) => {
            unsafe {
                repl_write(b"Invalid count\r\n");
            }
            return;
        }
    };

    unsafe {
        repl_write(b"Dump at 0x");
        repl_write_hex32(addr);
        repl_write(b" (");
        let mut buf = [0u8; 10];
        let len = u32_to_dec(count as u32, &mut buf);
        repl_write(&buf[..len]);
        repl_write(b" bytes):\r\n");

        let data = addr as *const u8;
        for i in 0..count {
            if i % 16 == 0 {
                repl_write(b"\r\n0x");
                repl_write_hex32(addr + i as u32);
                repl_write(b":");
            }
            repl_write(b" ");
            let col = super::main_loop::REPL_COL;
            let row = super::main_loop::REPL_ROW;
            let byte = *data.add(i);
            vga_write_hex8(col, row, byte, 0x0F);
            super::main_loop::REPL_COL += 2;
        }
        repl_write(b"\r\n");
    }
}

/// Command: stack [count] - Dump stack at ESP
pub fn cmd_stack(args: &[&str]) {
    let count = if args.len() > 0 {
        match args[0].parse::<usize>() {
            Ok(c) => c.min(64),
            Err(_) => 16,
        }
    } else {
        16
    };

    unsafe {
        // Get ESP
        let esp: u32;
        core::arch::asm!("mov {0:e}, esp", out(reg) esp);

        repl_write(b"Stack at ESP=0x");
        repl_write_hex32(esp);
        repl_write(b"\r\n");

        let stack = esp as *const u32;
        for i in 0..count {
            if i % 4 == 0 {
                repl_write(b"\r\n");
            }
            repl_write(b"  [");
            let val = *stack.add(i);
            repl_write(b"]");
            repl_write(b"=0x");
            repl_write_hex32(val);
        }
        repl_write(b"\r\n");
    }
}

/// Command: map - Show memory map
pub fn cmd_map(_args: &[&str]) {
    unsafe {
        repl_write(b"\r\n=== MEMORY MAP ===\r\n");
        repl_write(b"Usable: 0x");
        repl_write_hex32(crate::USABLE_MEMORY_START);
        repl_write(b" - 0x");
        repl_write_hex32(crate::USABLE_MEMORY_END);
        repl_write(b"\r\n");
    }
}

/// Command: gdt - Show GDT info
pub fn cmd_gdt(_args: &[&str]) {
    unsafe {
        repl_write(b"\r\n=== GDT INFO ===\r\n");
        repl_write(b"Base: 0x");
        repl_write_hex32(crate::GDT_BASE);
        repl_write(b" Limit: 0x");
        repl_write_hex16(crate::GDT_LIMIT);
        repl_write(b"\r\n");
    }
}

/// Command: idt - Show IDT info (basic)
pub fn cmd_idt(_args: &[&str]) {
    unsafe {
        repl_write(b"\r\n=== IDT INFO ===\r\n");
        repl_write(b"Base: 0x");
        repl_write_hex32(crate::IDT_BASE);
        repl_write(b" Limit: 0x");
        repl_write_hex16(crate::IDT_LIMIT);
        repl_write(b"\r\n");
        
        // Calculate number of entries
        let num_entries = (crate::IDT_LIMIT as usize + 1) / 8;
        repl_write(b"Entries: ");
        let mut buf = [0u8; 10];
        let len = u32_to_dec(num_entries as u32, &mut buf);
        repl_write(&buf[..len]);
        repl_write(b"\r\n");
    }
}

/// Command: idtdump - Dump full IDT with gate details
/// Usage: idtdump [start_vector] [end_vector] (hex with optional 0x prefix)
pub fn cmd_idtdump(args: &[&str]) {
    unsafe {
        repl_write(b"\r\n=== IDT DUMP ===\r\n");
        repl_write(b"Base: 0x");
        repl_write_hex32(crate::IDT_BASE);
        repl_write(b" Limit: 0x");
        repl_write_hex16(crate::IDT_LIMIT);
        repl_write(b"\r\n");
        
        if crate::IDT_BASE == 0 {
            repl_write(b"Error: IDT not loaded\r\n");
            return;
        }
        
        let num_entries = (crate::IDT_LIMIT as usize + 1) / 8;
        let idt_ptr = crate::IDT_BASE as *const u8;
        
        // Optional: filter by vector number if argument provided (hex with optional 0x prefix)
        let start_vec = if args.len() > 0 {
            let arg = args[0];
            let val: usize = if arg.starts_with("0x") || arg.starts_with("0X") {
                u32::from_str_radix(&arg[2..], 16).unwrap_or(0) as usize
            } else {
                u32::from_str_radix(arg, 16).unwrap_or(0) as usize
            };
            if val >= num_entries {
                repl_write(b"Invalid vector number\r\n");
                return;
            }
            val
        } else {
            0
        };
        
        let end_vec = if args.len() > 1 {
            let arg = args[1];
            let val: usize = if arg.starts_with("0x") || arg.starts_with("0X") {
                u32::from_str_radix(&arg[2..], 16).unwrap_or(0) as usize
            } else {
                u32::from_str_radix(arg, 16).unwrap_or(0) as usize
            };
            if val >= num_entries {
                num_entries
            } else {
                val + 1
            }
        } else {
            num_entries
        };
        
        repl_write(b"\r\n");
        for vec_num in start_vec..end_vec {
            let gate_offset = vec_num * 8;
            
            // IDT gate format: [offset_low:u16, selector:u16, reserved:u8, attributes:u8, offset_high:u16]
            let offset_low = u16::from_le_bytes([
                *idt_ptr.offset(gate_offset as isize),
                *idt_ptr.offset((gate_offset + 1) as isize),
            ]);
            let selector = u16::from_le_bytes([
                *idt_ptr.offset((gate_offset + 2) as isize),
                *idt_ptr.offset((gate_offset + 3) as isize),
            ]);
            let reserved = *idt_ptr.offset((gate_offset + 4) as isize);
            let attributes = *idt_ptr.offset((gate_offset + 5) as isize);
            let offset_high = u16::from_le_bytes([
                *idt_ptr.offset((gate_offset + 6) as isize),
                *idt_ptr.offset((gate_offset + 7) as isize),
            ]);
            
            // Reconstruct full offset
            let offset = ((offset_high as u32) << 16) | (offset_low as u32);
            
            // Decode attributes (Intel Manual Vol 3A, Table 3-19)
            // Byte layout: [P:1 | DPL:2 | S:1 | Type:3 | RPL:1]
            let gate_type = (attributes >> 4) & 0x7;
            let dpl = (attributes >> 5) & 0x3;
            let present = ((attributes >> 7) & 0x1) != 0;
            
            // Vector name
            let name: &[u8] = match vec_num {
                0 => b"DIVIDE",
                1 => b"DEBUG",
                2 => b"NMI",
                3 => b"BREAK",
                4 => b"OVRFLOW",
                5 => b"BOUND",
                6 => b"INVOP",
                7 => b"DEVNUL",
                8 => b"DOUBLF",
                9 => b"RESERVED",
                10 => b"INSEGS",
                11 => b"INSEGP",
                12 => b"STACK",
                13 => b"GPFLT",
                14 => b"PGFLT",
                15 => b"RESERVED",
                16 => b"FPE",
                17 => b"ALGNM",
                18 => b"MCERR",
                19 => b"XMR",
                32 => b"SYSINT",
                _ => b"UNKNOWN",
            };
            
            // Gate type string
            let type_str: &[u8] = match gate_type {
                0 => b"--",
                1 => b"RES",
                2 => b"INT32",
                3 => b"TRAP32",
                4 => b"INTIG",
                5 => b"TRPIG",
                6 => b"INT16",
                7 => b"TRAP16",
                8 => b"CALL32",
                9 => b"TASK32",
                10 => b"INT16E",
                11 => b"TRAP16E",
                12 => b"INTIGE",
                13 => b"TRPIGE",
                14 => b"CALL16",
                15 => b"TASK16",
                _ => b"????",
            };
            
            // Present indicator
            let present_str = if present { b"P" } else { b"-" };
            
            // Print vector entry
            repl_write(b"Vec ");
            let mut buf = [0u8; 10];
            let len = u32_to_dec(vec_num as u32, &mut buf);
            if len == 1 { repl_write(b" "); }
            repl_write(&buf[..len]);
            repl_write(b": ");
            repl_write(name);
            if name.len() < 8 {
                let pads = 8 - name.len();
                for _ in 0..pads { repl_write(b" "); }
            }
            repl_write(b" ");
            repl_write(type_str);
            if type_str.len() < 5 {
                let pads = 5 - type_str.len();
                for _ in 0..pads { repl_write(b" "); }
            }
            repl_write(b" DPL=");
            repl_write(&b"0123"[dpl as usize..=dpl as usize]);
            repl_write(b" ");
            repl_write(present_str);
            repl_write(b" 0x");
            repl_write_hex32(offset);
            repl_write(b" sel=0x");
            repl_write_hex16(selector);
            if reserved != 0 {
                repl_write(b" res=0x");
                repl_write_hex16(reserved as u16);
            }
            repl_write(b"\r\n");
        }
    }
}

/// Command: tss - Show TSS info
pub fn cmd_tss(_args: &[&str]) {
    unsafe {
        repl_write(b"\r\n=== TSS INFO ===\r\n");
        repl_write(b"Selector: 0x");
        repl_write_hex16(crate::TSS_SELECTOR);
        repl_write(b"\r\n");
        repl_write(b"ESP0: 0x");
        repl_write_hex32(crate::TSS_ESP0);
        repl_write(b"\r\n");
        repl_write(b"SS0: 0x");
        repl_write_hex16(crate::TSS_SS0);
        repl_write(b"\r\n");
        repl_write(b"Valid: ");
        if crate::TSS_VALID {
            repl_write(b"yes\r\n");
        } else {
            repl_write(b"no\r\n");
        }
    }
}

/// Command: cr0 - Display CR0 control register flags
pub fn cmd_cr0(_args: &[&str]) {
    unsafe {
        repl_write(b"\r\n=== CR0 CONTROL REGISTER ===\r\n");
        
        let cr0: u32;
        core::arch::asm!("mov {0:e}, cr0", out(reg) cr0);
        
        repl_write(b"CR0 = 0x");
        repl_write_hex32(cr0);
        repl_write(b"\r\n\r\n");
        
        // Bit flags (Intel Manual Vol 3A)
        repl_write(b"Bit  0  (PE): ");
        repl_write(if (cr0 & 0x1) != 0 { b"PROTECTION ENABLED\r\n" } else { b"REAL MODE\r\n" });
        
        repl_write(b"Bit  1  (MP): ");
        repl_write(if (cr0 & 0x2) != 0 { b"MONITOR COPROCESSOR\r\n" } else { b"NO COPROCESSOR\r\n" });
        
        repl_write(b"Bit  2  (EM): ");
        repl_write(if (cr0 & 0x4) != 0 { b"EMULATION\r\n" } else { b"NO EMULATION\r\n" });
        
        repl_write(b"Bit  3  (TS): ");
        repl_write(if (cr0 & 0x8) != 0 { b"TASK SWITCHED\r\n" } else { b"NOT SWITCHED\r\n" });
        
        repl_write(b"Bit  4  (ET): ");
        repl_write(if (cr0 & 0x10) != 0 { b"EXTENDED TYPE\r\n" } else { b"STANDARD TYPE\r\n" });
        
        repl_write(b"Bit  5  (NE): ");
        repl_write(if (cr0 & 0x20) != 0 { b"NUMERIC ERRORS\r\n" } else { b"NO NUMERIC ERRORS\r\n" });
        
        repl_write(b"Bit 16  (WP): ");
        repl_write(if (cr0 & 0x10000) != 0 { b"WRITE PROTECT\r\n" } else { b"NO WRITE PROTECT\r\n" });
        
        repl_write(b"Bit 18  (AM): ");
        repl_write(if (cr0 & 0x40000) != 0 { b"ALIGNMENT MASK (AC CHECKING)\r\n" } else { b"ALIGNMENT CHECKING DISABLED\r\n" });
        
        repl_write(b"Bit 29  (PG): ");
        repl_write(if (cr0 & 0x40000000) != 0 { b"PAGING ENABLED\r\n" } else { b"PAGING DISABLED\r\n" });
    }
}

/// Command: cr4 - Display CR4 control register flags
pub fn cmd_cr4(_args: &[&str]) {
    unsafe {
        repl_write(b"\r\n=== CR4 CONTROL REGISTER ===\r\n");
        
        let cr4: u32;
        core::arch::asm!("mov {0:e}, cr4", out(reg) cr4);
        
        repl_write(b"CR4 = 0x");
        repl_write_hex32(cr4);
        repl_write(b"\r\n\r\n");
        
        // Bit flags (Intel Manual Vol 3A)
        repl_write(b"Bit  0  (DE): ");
        repl_write(if (cr4 & 0x1) != 0 { b"DEBUG EXCEPTIONS\r\n" } else { b"NO DEBUG EXCEPTIONS\r\n" });
        
        repl_write(b"Bit  1  (PSE): ");
        repl_write(if (cr4 & 0x2) != 0 { b"PAGE SIZE EXTENSIONS\r\n" } else { b"NO PAGE SIZE\r\n" });
        
        repl_write(b"Bit  2  (PAE): ");
        repl_write(if (cr4 & 0x4) != 0 { b"PHYSICAL ADDR EXTENSION\r\n" } else { b"NO PAE\r\n" });
        
        repl_write(b"Bit  3  (PGE): ");
        repl_write(if (cr4 & 0x8) != 0 { b"PAGE GLOBAL ENABLE\r\n" } else { b"NO PAGE GLOBAL\r\n" });
        
        repl_write(b"Bit  4  (PCE): ");
        repl_write(if (cr4 & 0x10) != 0 { b"PROTECTION KEY\r\n" } else { b"NO PROTECTION KEY\r\n" });
        
        repl_write(b"Bit  5  (OSFXSR): ");
        repl_write(if (cr4 & 0x20) != 0 { b"OS FXSAVE/FXRSTOR\r\n" } else { b"NO OS FXSAVE\r\n" });
        
        repl_write(b"Bit  6  (OSXMMEXCPT): ");
        repl_write(if (cr4 & 0x40) != 0 { b"OS XMM EXCEPTION\r\n" } else { b"NO XMM EXCEPTION\r\n" });
        
        repl_write(b"Bit  7  (VMXE): ");
        repl_write(if (cr4 & 0x80) != 0 { b"VMX ENABLE\r\n" } else { b"VMX DISABLED\r\n" });
        
        repl_write(b"Bit  8  (SMXE): ");
        repl_write(if (cr4 & 0x100) != 0 { b"SMX ENABLE\r\n" } else { b"SMX DISABLED\r\n" });
        
        repl_write(b"Bit  9  (FSGSBASE): ");
        repl_write(if (cr4 & 0x200) != 0 { b"FSGSBASE ACCESS\r\n" } else { b"NO FSGSBASE\r\n" });
        
        repl_write(b"Bit 10  (PCIDE): ");
        repl_write(if (cr4 & 0x400) != 0 { b"PCID ENABLE\r\n" } else { b"PCID DISABLED\r\n" });
        
        repl_write(b"Bit 11  (OSXSAVE): ");
        repl_write(if (cr4 & 0x800) != 0 { b"OS XSAVE ENABLE\r\n" } else { b"NO OS XSAVE\r\n" });
        
        repl_write(b"Bit 14  (SMAP): ");
        repl_write(if (cr4 & 0x4000) != 0 { b"SMAP ENABLE\r\n" } else { b"SMAP DISABLED\r\n" });
        
        repl_write(b"Bit 15  (SMEP): ");
        repl_write(if (cr4 & 0x8000) != 0 { b"SMEP ENABLE\r\n" } else { b"SMEP DISABLED\r\n" });
    }
}

/// Command: eflags - Display EFLAGS register flags
pub fn cmd_eflags(_args: &[&str]) {
    unsafe {
        repl_write(b"\r\n=== EFLAGS REGISTER ===\r\n");
        
        let eflags: u32;
        core::arch::asm!("pushfd", "pop {0:e}", out(reg) eflags);
        
        repl_write(b"EFLAGS = 0x");
        repl_write_hex32(eflags);
        repl_write(b"\r\n\r\n");
        
        // Status flags
        repl_write(b"Bit  0  (CF): ");
        repl_write(if (eflags & 0x1) != 0 { b"CARRY SET\r\n" } else { b"CARRY CLEAR\r\n" });
        
        repl_write(b"Bit  2  (PF): ");
        repl_write(if (eflags & 0x4) != 0 { b"PARITY EVEN\r\n" } else { b"PARITY ODD\r\n" });
        
        repl_write(b"Bit  4  (AF): ");
        repl_write(if (eflags & 0x10) != 0 { b"Auxiliary Carry\r\n" } else { b"No Aux Carry\r\n" });
        
        repl_write(b"Bit  6  (ZF): ");
        repl_write(if (eflags & 0x40) != 0 { b"ZERO\r\n" } else { b"NOT ZERO\r\n" });
        
        repl_write(b"Bit  7  (SF): ");
        repl_write(if (eflags & 0x80) != 0 { b"SIGNED\r\n" } else { b"UNSIGNED\r\n" });
        
        repl_write(b"Bit  8  (TF): ");
        repl_write(if (eflags & 0x100) != 0 { b"SINGLE STEP ENABLED\r\n" } else { b"SINGLE STEP DISABLED\r\n" });
        
        repl_write(b"Bit  9  (IF): ");
        repl_write(if (eflags & 0x200) != 0 { b"INTERRUPTS ENABLED\r\n" } else { b"INTERRUPTS DISABLED\r\n" });
        
        repl_write(b"Bit 10  (DF): ");
        repl_write(if (eflags & 0x400) != 0 { b"DIRECTION DOWN\r\n" } else { b"DIRECTION UP\r\n" });
        
        repl_write(b"Bit 11  (OF): ");
        repl_write(if (eflags & 0x800) != 0 { b"OVERFLOW\r\n" } else { b"NO OVERFLOW\r\n" });
        
        // Control flags
        repl_write(b"Bit 12-13(IOPL): ");
        let iopl = (eflags >> 12) & 0x3;
        repl_write(match iopl {
            0 => b"0 (RING 0 ONLY)\r\n",
            1 => b"1 (RING 0-1)\r\n",
            2 => b"2 (RING 0-2)\r\n",
            _ => b"3 (ALL RINGS)\r\n",
        });
        
        repl_write(b"Bit 14  (NT): ");
        repl_write(if (eflags & 0x4000) != 0 { b"NESTED TASK\r\n" } else { b"NOT NESTED\r\n" });
        
        repl_write(b"Bit 16  (RF): ");
        repl_write(if (eflags & 0x10000) != 0 { b"RESUME ACTIVE\r\n" } else { b"RESUME INACTIVE\r\n" });
        
        repl_write(b"Bit 17  (VM): ");
        repl_write(if (eflags & 0x20000) != 0 { b"V86 MODE\r\n" } else { b"REAL/PROTECTED MODE\r\n" });
        
        repl_write(b"Bit 18  (AC): ");
        repl_write(if (eflags & 0x40000) != 0 { b"ALIGNMENT CHECK ENABLED\r\n" } else { b"ALIGNMENT CHECK DISABLED\r\n" });
        
        repl_write(b"Bit 19  (VIF): ");
        repl_write(if (eflags & 0x80000) != 0 { b"VIRTUAL IF\r\n" } else { b"NO VIRTUAL IF\r\n" });
        
        repl_write(b"Bit 20  (VIP): ");
        repl_write(if (eflags & 0x100000) != 0 { b"VIRTUAL IP\r\n" } else { b"NO VIRTUAL IP\r\n" });
        
        repl_write(b"Bit 21  (ID): ");
        repl_write(if (eflags & 0x200000) != 0 { b"CPUID SUPPORT\r\n" } else { b"NO CPUID\r\n" });
    }
}

/// Command: testtss - Test TSS by reading full structure and testing privilege transition
pub fn cmd_testtss(_args: &[&str]) {
    unsafe {
        repl_write(b"\r\n=== TSS TEST ===\r\n");
        
        if crate::TSS_SELECTOR == 0 {
            repl_write(b"TSS not loaded (selector = 0)\r\n");
            return;
        }
        
        // Extract TSS base address from GDT
        let tss_index = (crate::TSS_SELECTOR >> 3) as usize;
        let gdt_entry_offset = tss_index * 8;
        
        // Read GDT entry to get TSS base address
        let gdt_ptr = crate::GDT_BASE as *const u8;
        // GDT limit is inclusive (Intel spec), so entry at offset N requires limit >= N+7
        if gdt_entry_offset + 7 > crate::GDT_LIMIT as usize {
            repl_write(b"Error: GDT entry out of bounds\r\n");
            repl_write(b" offset=");
            repl_write_hex16(gdt_entry_offset as u16);
            repl_write(b" limit=");
            repl_write_hex16(crate::GDT_LIMIT);
            repl_write(b"\r\n");
            return;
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
        
        repl_write(b"TSS Base: 0x");
        repl_write_hex32(tss_base);
        repl_write(b"\r\n");
        
        if tss_base == 0 {
            repl_write(b"Error: Invalid TSS base address\r\n");
            return;
        }
        
        // Read full TSS structure (Intel 32-bit Task State Segment)
        let tss_ptr = tss_base as *const u8;
        
        // Back-link (used for task switching, typically 0)
        let back_link = u32::from_le_bytes([
            *tss_ptr.offset(0),
            *tss_ptr.offset(1),
            *tss_ptr.offset(2),
            *tss_ptr.offset(3),
        ]);
        repl_write(b"Back-link: 0x");
        repl_write_hex32(back_link);
        repl_write(b"\r\n");
        
        // ESP0 - Ring 0 stack pointer
        let esp0 = u32::from_le_bytes([
            *tss_ptr.offset(4),
            *tss_ptr.offset(5),
            *tss_ptr.offset(6),
            *tss_ptr.offset(7),
        ]);
        repl_write(b"ESP0 (Ring 0): 0x");
        repl_write_hex32(esp0);
        repl_write(b"\r\n");
        
        // SS0 - Ring 0 stack selector
        let ss0 = u16::from_le_bytes([
            *tss_ptr.offset(8),
            *tss_ptr.offset(9),
        ]);
        repl_write(b"SS0 (Ring 0): 0x");
        repl_write_hex16(ss0);
        repl_write(b"\r\n");
        
        // ESP1 - Ring 1 stack pointer
        let esp1 = u32::from_le_bytes([
            *tss_ptr.offset(12),
            *tss_ptr.offset(13),
            *tss_ptr.offset(14),
            *tss_ptr.offset(15),
        ]);
        repl_write(b"ESP1 (Ring 1): 0x");
        repl_write_hex32(esp1);
        repl_write(b"\r\n");
        
        // SS1 - Ring 1 stack selector
        let ss1 = u16::from_le_bytes([
            *tss_ptr.offset(16),
            *tss_ptr.offset(17),
        ]);
        repl_write(b"SS1 (Ring 1): 0x");
        repl_write_hex16(ss1);
        repl_write(b"\r\n");
        
        // ESP2 - Ring 2 stack pointer
        let esp2 = u32::from_le_bytes([
            *tss_ptr.offset(20),
            *tss_ptr.offset(21),
            *tss_ptr.offset(22),
            *tss_ptr.offset(23),
        ]);
        repl_write(b"ESP2 (Ring 2): 0x");
        repl_write_hex32(esp2);
        repl_write(b"\r\n");
        
        // SS2 - Ring 2 stack selector
        let ss2 = u16::from_le_bytes([
            *tss_ptr.offset(24),
            *tss_ptr.offset(25),
        ]);
        repl_write(b"SS2 (Ring 2): 0x");
        repl_write_hex16(ss2);
        repl_write(b"\r\n");
        
        // CR3 - Page directory base
        let cr3 = u32::from_le_bytes([
            *tss_ptr.offset(28),
            *tss_ptr.offset(29),
            *tss_ptr.offset(30),
            *tss_ptr.offset(31),
        ]);
        repl_write(b"CR3: 0x");
        repl_write_hex32(cr3);
        repl_write(b"\r\n");
        
        // EIP - Instruction pointer for task switch
        let eip = u32::from_le_bytes([
            *tss_ptr.offset(32),
            *tss_ptr.offset(33),
            *tss_ptr.offset(34),
            *tss_ptr.offset(35),
        ]);
        repl_write(b"EIP: 0x");
        repl_write_hex32(eip);
        repl_write(b"\r\n");
        
        // EFLAGS
        let eflags = u32::from_le_bytes([
            *tss_ptr.offset(36),
            *tss_ptr.offset(37),
            *tss_ptr.offset(38),
            *tss_ptr.offset(39),
        ]);
        repl_write(b"EFLAGS: 0x");
        repl_write_hex32(eflags);
        repl_write(b"\r\n");
        
        // General purpose registers
        let eax = u32::from_le_bytes([*tss_ptr.offset(40), *tss_ptr.offset(41), *tss_ptr.offset(42), *tss_ptr.offset(43)]);
        let ecx = u32::from_le_bytes([*tss_ptr.offset(44), *tss_ptr.offset(45), *tss_ptr.offset(46), *tss_ptr.offset(47)]);
        let edx = u32::from_le_bytes([*tss_ptr.offset(48), *tss_ptr.offset(49), *tss_ptr.offset(50), *tss_ptr.offset(51)]);
        let ebx = u32::from_le_bytes([*tss_ptr.offset(52), *tss_ptr.offset(53), *tss_ptr.offset(54), *tss_ptr.offset(55)]);
        let esp = u32::from_le_bytes([*tss_ptr.offset(56), *tss_ptr.offset(57), *tss_ptr.offset(58), *tss_ptr.offset(59)]);
        let ebp = u32::from_le_bytes([*tss_ptr.offset(60), *tss_ptr.offset(61), *tss_ptr.offset(62), *tss_ptr.offset(63)]);
        let esi = u32::from_le_bytes([*tss_ptr.offset(64), *tss_ptr.offset(65), *tss_ptr.offset(66), *tss_ptr.offset(67)]);
        let edi = u32::from_le_bytes([*tss_ptr.offset(68), *tss_ptr.offset(69), *tss_ptr.offset(70), *tss_ptr.offset(71)]);
        
        repl_write(b"EAX: 0x");
        repl_write_hex32(eax);
        repl_write(b" ECX: 0x");
        repl_write_hex32(ecx);
        repl_write(b"\r\n");
        repl_write(b"EDX: 0x");
        repl_write_hex32(edx);
        repl_write(b" EBX: 0x");
        repl_write_hex32(ebx);
        repl_write(b"\r\n");
        repl_write(b"ESP: 0x");
        repl_write_hex32(esp);
        repl_write(b" EBP: 0x");
        repl_write_hex32(ebp);
        repl_write(b"\r\n");
        repl_write(b"ESI: 0x");
        repl_write_hex32(esi);
        repl_write(b" EDI: 0x");
        repl_write_hex32(edi);
        repl_write(b"\r\n");
        
        // Segment registers
        let es = u16::from_le_bytes([*tss_ptr.offset(72), *tss_ptr.offset(73)]);
        let cs = u16::from_le_bytes([*tss_ptr.offset(74), *tss_ptr.offset(75)]);
        let ss = u16::from_le_bytes([*tss_ptr.offset(76), *tss_ptr.offset(77)]);
        let ds = u16::from_le_bytes([*tss_ptr.offset(78), *tss_ptr.offset(79)]);
        let fs = u16::from_le_bytes([*tss_ptr.offset(80), *tss_ptr.offset(81)]);
        let gs = u16::from_le_bytes([*tss_ptr.offset(82), *tss_ptr.offset(83)]);
        
        repl_write(b"ES: 0x");
        repl_write_hex16(es);
        repl_write(b" CS: 0x");
        repl_write_hex16(cs);
        repl_write(b" SS: 0x");
        repl_write_hex16(ss);
        repl_write(b" DS: 0x");
        repl_write_hex16(ds);
        repl_write(b" FS: 0x");
        repl_write_hex16(fs);
        repl_write(b" GS: 0x");
        repl_write_hex16(gs);
        repl_write(b"\r\n");
        
        // LDTR selector
        let ldtr = u16::from_le_bytes([*tss_ptr.offset(84), *tss_ptr.offset(85)]);
        repl_write(b"LDTR: 0x");
        repl_write_hex16(ldtr);
        repl_write(b"\r\n");
        
        // I/O map offset (0 = no I/O bitmap)
        let io_map = u16::from_le_bytes([*tss_ptr.offset(86), *tss_ptr.offset(87)]);
        repl_write(b"I/O Map Offset: 0x");
        repl_write_hex16(io_map);
        if io_map == 0 {
            repl_write(b" (no I/O bitmap)\r\n");
        } else {
            repl_write(b"\r\n");
        }
        
        // Verify current TR register matches
        let current_tr: u16;
        core::arch::asm!("str {0:x}", out(reg) current_tr);
        repl_write(b"Current TR: 0x");
        repl_write_hex16(current_tr);
        repl_write(b"\r\n");
        
        if current_tr == crate::TSS_SELECTOR {
            repl_write(b"TSS Test: PASSED (TR matches selector)\r\n");
        } else {
            repl_write(b"TSS Test: WARNING (TR != selector)\r\n");
        }
    }
}

/// Command: dumpall - Full state dump for logging
pub fn cmd_dumpall(_args: &[&str]) {
    unsafe {
        repl_write(b"\r\n=== FULL STATE DUMP ===\r\n");
        repl_write(b"Timestamp: RING0 REPL\r\n");
    }
    cmd_regs();
    cmd_cr0(&[]);
    cmd_cr4(&[]);
    cmd_eflags(&[]);
    cmd_stack(&[]);
    cmd_map(&[]);
    cmd_gdt(&[]);
    cmd_idtdump(&[]);
    cmd_tss(&[]);
    cmd_testtss(&[]);
}

/// Command: hlt - Halt CPU
pub fn cmd_hlt(_args: &[&str]) {
    unsafe {
        repl_write(b"Halting CPU...\r\n");
    }
    loop {
        unsafe {
            core::arch::asm!("hlt");
        }
    }
}

/// Command: sti - Set interrupt flag
pub fn cmd_sti(_args: &[&str]) {
    unsafe {
        repl_write(b"Setting IF (interrupts enabled)\r\n");
        core::arch::asm!("sti");
    }
}

/// Command: cli - Clear interrupt flag
pub fn cmd_cli(_args: &[&str]) {
    unsafe {
        repl_write(b"Clearing IF (interrupts disabled)\r\n");
        core::arch::asm!("cli");
    }
}

/// Command: continue - Exit REPL and continue to ring 3
pub fn cmd_continue(_args: &[&str]) -> bool {
    unsafe {
        repl_write(b"Continuing to ring 3...\r\n");
    }
    true
}

/// Command: help - Show available commands
pub fn cmd_help(_args: &[&str]) {
    unsafe {
        repl_write(b"\r\n=== AVAILABLE COMMANDS ===\r\n");
        repl_write(b"regs       - Display all CPU registers\r\n");
        repl_write(b"dump <a> <n> - Dump n bytes at address a (hex)\r\n");
        repl_write(b"stack [n]  - Dump n words from stack (default 16)\r\n");
        repl_write(b"map        - Show memory map\r\n");
        repl_write(b"gdt        - Show GDT info\r\n");
        repl_write(b"idt        - Show IDT info (basic)\r\n");
        repl_write(b"idtdump [v] - Dump full IDT (optionally start vector)\r\n");
        repl_write(b"tss        - Show TSS info\r\n");
        repl_write(b"testtss    - Test TSS and dump full structure\r\n");
        repl_write(b"cr0        - Display CR0 control register flags\r\n");
        repl_write(b"cr4        - Display CR4 control register flags\r\n");
        repl_write(b"eflags     - Display EFLAGS register flags\r\n");
        repl_write(b"jump <id|tss> <n> - Jump to IDT vector n or TSS selector n\r\n");
        repl_write(b"push <v>     - Push 32-bit value v onto stack (hex)\r\n");
        repl_write(b"dumpall    - Full state dump\r\n");
        repl_write(b"hlt        - Halt CPU\r\n");
        repl_write(b"sti        - Set interrupt flag\r\n");
        repl_write(b"cli        - Clear interrupt flag\r\n");
        repl_write(b"continue   - Exit REPL, continue to ring 3\r\n");
        repl_write(b"gpfinfo    - Display GPF fault information\r\n");
        repl_write(b"gpfgregs   - Display GPF fault registers\r\n");
        repl_write(b"gpfstack [o] - Display GPF fault stack [offset]\r\n");
        repl_write(b"gpfval     - Display kernel validation info\r\n");
        repl_write(b"help       - Show this help\r\n");
        repl_write(b"\r\n");
    }
}

/// Command: jump - Jump to IDT entry or TSS entry
/// Usage: jump idt <vector> or jump tss <selector>
pub fn cmd_jump(args: &[&str]) {
    unsafe {
        repl_write(b"\r\n=== JUMP COMMAND ===\r\n");
        
        if args.len() < 2 {
            repl_write(b"Usage: jump <idt|tss> <number>\r\n");
            repl_write(b"  jump idt <vector> - Trigger IDT interrupt vector\r\n");
            repl_write(b"  jump tss <selector> - Jump to TSS via task gate\r\n");
            return;
        }
        
        let target_type = args[0];
        let num_str = args[1];
        
        // Parse number (hex with optional 0x prefix)
        let num: u32 = if num_str.starts_with("0x") || num_str.starts_with("0X") {
            u32::from_str_radix(&num_str[2..], 16).unwrap_or(0)
        } else {
            u32::from_str_radix(num_str, 16).unwrap_or(0)
        };
        
        repl_write(b"Jump target: ");
        repl_write_hex32(num);
        repl_write(b"\r\n");
        
        if target_type == "idt" {
            // Jump to IDT entry (trigger via far call through IDT)
            if num > 255 {
                repl_write(b"Error: IDT vector must be 0-255\r\n");
                return;
            }
            
            let vector = num as u32;
            repl_write(b"Triggering IDT vector ");
            repl_write_hex16(vector as u16);
            repl_write(b" via far CALL through IDT\r\n");
            
            // Calculate IDT entry address and do a far call through it
            // IDT entry is 8 bytes: offset_low(2) + selector(2) + unused(1) + type_attr(1) + offset_high(2)
            let idt_entry = crate::IDT_BASE as *const u8;
            let entry_offset = (vector * 8) as usize;
            
            // Read the handler offset from the IDT entry
            let offset_low = u16::from_le_bytes([
                *idt_entry.offset(entry_offset as isize),
                *idt_entry.offset((entry_offset + 1) as isize),
            ]) as u32;
            let selector = u16::from_le_bytes([
                *idt_entry.offset((entry_offset + 2) as isize),
                *idt_entry.offset((entry_offset + 3) as isize),
            ]);
            let offset_high = u16::from_le_bytes([
                *idt_entry.offset((entry_offset + 4) as isize),
                *idt_entry.offset((entry_offset + 5) as isize),
            ]) as u32;
            let handler_addr = offset_low | (offset_high << 16);
            
            repl_write(b"Handler at: ");
            repl_write_hex32(handler_addr);
            repl_write(b", Selector: 0x");
            repl_write_hex16(selector);
            repl_write(b"\r\n");
            
            // Do a far call to the handler by pushing selector:offset and retf
            // First zero-extend selector to 32 bits, then push both
            let selector32 = selector as u32;
            core::arch::asm!(
                "push {1:e}",
                "push {0:e}",
                "retf",
                in(reg) selector32,
                in(reg) handler_addr,
                options(noreturn)
            );
        } else if target_type == "tss" {
            // Jump to TSS via task gate (task switch)
            if num > 0xFFFF {
                repl_write(b"Error: TSS selector must be 16-bit\r\n");
                return;
            }
            
            let selector = num as u16;
            repl_write(b"Jumping to TSS selector 0x");
            repl_write_hex16(selector);
            repl_write(b" via JMP (task switch)\r\n");
            
            // Use inline assembly to do a far jump to the TSS selector
            // This triggers a task switch
            core::arch::asm!(
                "jmp {0:x}",
                in(reg) selector,
                options(noreturn)
            );
            
        } else {
            repl_write(b"Error: Unknown target type. Use 'idt' or 'tss'\r\n");
        }
    }
}

/// Command: push - Push a value onto the stack
/// Usage: push <value> (hex, optional 0x prefix)
pub fn cmd_push(args: &[&str]) {
    unsafe {
        repl_write(b"\r\n=== PUSH COMMAND ===\r\n");
        
        if args.len() < 1 {
            repl_write(b"Usage: push <value>\r\n");
            repl_write(b"  Pushes a 32-bit value onto the current stack\r\n");
            return;
        }
        
        let value_str = args[0];
        
        // Parse value (hex with optional 0x prefix)
        let value: u32 = if value_str.starts_with("0x") || value_str.starts_with("0X") {
            u32::from_str_radix(&value_str[2..], 16).unwrap_or(0)
        } else {
            u32::from_str_radix(value_str, 16).unwrap_or(0)
        };
        
        repl_write(b"Pushing 0x");
        repl_write_hex32(value);
        repl_write(b" onto stack\r\n");
        
        // Get current ESP before push
        let esp_before: u32;
        core::arch::asm!(
            "mov {0:e}, esp",
            out(reg) esp_before
        );
        
        // Push the value onto the stack
        core::arch::asm!(
            "push {0:e}",
            in(reg) value
        );
        
        // Get current ESP after push
        let esp_after: u32;
        core::arch::asm!(
            "mov {0:e}, esp",
            out(reg) esp_after
        );
        
        repl_write(b"ESP before: 0x");
        repl_write_hex32(esp_before);
        repl_write(b"\r\n");
        repl_write(b"ESP after:  0x");
        repl_write_hex32(esp_after);
        repl_write(b"\r\n");
        
        // Show the value on the stack
        let stack_val: u32;
        core::arch::asm!(
            "mov {0:e}, [esp]",
            out(reg) stack_val
        );
        
        repl_write(b"Value at [ESP]: 0x");
        repl_write_hex32(stack_val);
        repl_write(b"\r\n");
    }
}

/// Command: gpfinfo - Display GPF fault information
pub fn cmd_gpfinfo(_args: &[&str]) {
    unsafe {
        use crate::{GPF_ERROR_CODE, GPF_CR2, GPF_EIP, GPF_CS, GPF_SS, GPF_ESP, GPF_EFLAGS, GPF_ORIGINAL_ESP, GPF_STACK_OFFSET};
        
        repl_write(b"\r\n=== GPF FAULT INFO ===\r\n");
        
        repl_write(b"Error Code: 0x");
        repl_write_hex32(GPF_ERROR_CODE);
        repl_write(b"\r\n");
        
        repl_write(b"CR2 (fault addr): 0x");
        repl_write_hex32(GPF_CR2);
        repl_write(b"\r\n");
        
        repl_write(b"EIP: 0x");
        repl_write_hex32(GPF_EIP);
        repl_write(b"  CS: 0x");
        repl_write_hex16(GPF_CS);
        repl_write(b"\r\n");
        
        repl_write(b"ESP: 0x");
        repl_write_hex32(GPF_ESP);
        repl_write(b"  SS: 0x");
        repl_write_hex16(GPF_SS);
        repl_write(b"\r\n");
        
        repl_write(b"EFLAGS: 0x");
        repl_write_hex32(GPF_EFLAGS);
        repl_write(b"\r\n");
        
        repl_write(b"Original ESP: 0x");
        repl_write_hex32(GPF_ORIGINAL_ESP);
        repl_write(b"\r\n");
        
        repl_write(b"Stack Offset: ");
        // Print stack offset as decimal
        let offset = GPF_STACK_OFFSET as i32;
        let mut abs_offset = offset.unsigned_abs();
        let mut buf = [b' '; 12];
        let mut i = buf.len();
        if offset < 0 {
            i -= 1;
            buf[i] = b'-';
        }
        if abs_offset == 0 {
            i -= 1;
            buf[i] = b'0';
        }
        while abs_offset > 0 && i > 0 {
            i -= 1;
            buf[i] = b'0' + (abs_offset % 10) as u8;
            abs_offset /= 10;
        }
        repl_write(&buf[i..]);
        repl_write(b"\r\n");
    }
}

/// Command: gpfgregs - Display GPF fault general purpose registers
pub fn cmd_gpfgregs(_args: &[&str]) {
    unsafe {
        repl_write(b"\r\n=== GPF FAULT REGISTERS ===\r\n");
        repl_write(b"(Current register values at time of command)\r\n\r\n");

        // Get general purpose registers
        let (eax, ebx, ecx, edx): (u32, u32, u32, u32);
        core::arch::asm!(
            "mov {0:e}, eax",
            "mov {1:e}, ebx",
            "mov {2:e}, ecx",
            "mov {3:e}, edx",
            out(reg) eax,
            out(reg) ebx,
            out(reg) ecx,
            out(reg) edx
        );

        let (esi, edi, ebp, esp): (u32, u32, u32, u32);
        core::arch::asm!(
            "mov {0:e}, esi",
            "mov {1:e}, edi",
            "mov {2:e}, ebp",
            "mov {3:e}, esp",
            out(reg) esi,
            out(reg) edi,
            out(reg) ebp,
            out(reg) esp
        );

        repl_write(b"EAX=");
        repl_write_hex32(eax);
        repl_write(b" EBX=");
        repl_write_hex32(ebx);
        repl_write(b"\r\n");
        repl_write(b"ECX=");
        repl_write_hex32(ecx);
        repl_write(b" EDX=");
        repl_write_hex32(edx);
        repl_write(b"\r\n");
        repl_write(b"ESI=");
        repl_write_hex32(esi);
        repl_write(b" EDI=");
        repl_write_hex32(edi);
        repl_write(b"\r\n");
        repl_write(b"EBP=");
        repl_write_hex32(ebp);
        repl_write(b" ESP=");
        repl_write_hex32(esp);
        repl_write(b"\r\n");

        // Get EFLAGS
        let eflags: u32;
        core::arch::asm!(
            "pushfd",
            "pop {0:e}",
            out(reg) eflags
        );

        repl_write(b"EFLAGS=");
        repl_write_hex32(eflags);
        repl_write(b"\r\n");
    }
}

/// Command: gpfstack - Display GPF fault stack dump
/// Usage: gpfstack [offset]
pub fn cmd_gpfstack(args: &[&str]) {
    unsafe {
        use crate::{GPF_ORIGINAL_ESP, GPF_STACK_OFFSET};
        
        repl_write(b"\r\n=== GPF FAULT STACK DUMP ===\r\n");
        
        // Parse optional offset argument
        let mut offset_adjustment: i32 = 0;
        if args.len() >= 1 {
            let arg = args[0];
            if arg.starts_with("0x") || arg.starts_with("0X") {
                if let Ok(val) = i32::from_str_radix(&arg[2..], 16) {
                    offset_adjustment = val;
                }
            } else if let Ok(val) = arg.parse::<i32>() {
                offset_adjustment = val;
            }
        }
        
        let base_addr = GPF_ORIGINAL_ESP.wrapping_add((GPF_STACK_OFFSET + offset_adjustment) as u32);
        
        repl_write(b"Base address: 0x");
        repl_write_hex32(base_addr);
        repl_write(b"\r\n\r\n");
        
        // Print 16 rows of stack (64 bytes each row = 4 values)
        for row in 0..16 {
            let addr = base_addr.wrapping_add((row * 16) as u32);
            
            // Print address
            repl_write(b"0x");
            repl_write_hex32(addr);
            repl_write(b"  ");
            
            // Print 4 32-bit values
            for col in 0..4 {
                let val_addr = addr.wrapping_add((col * 4) as u32);
                let val: u32;
                core::arch::asm!("mov {0:e}, [{1:e}]", out(reg) val, in(reg) val_addr);
                
                repl_write_hex32(val);
                if col < 3 {
                    repl_write(b" ");
                }
            }
            repl_write(b"\r\n");
        }
    }
}

/// Command: gpfval - Display kernel validation info (GDT, IDT, TSS)
pub fn cmd_gpfval(_args: &[&str]) {
    unsafe {
        use crate::{GDT_VALID, GDT_BASE, GDT_LIMIT, IDT_VALID, IDT_BASE, IDT_LIMIT, 
                            IDT_CPL_VALID, IDT_CPL_CONFIG, TSS_VALID, TSS_SELECTOR, TSS_CPL_VALID,
                            TSS_ESP0, TSS_SS0};
        
        repl_write(b"\r\n=== KERNEL VALIDATION INFO ===\r\n\r\n");
        
        // GDT
        repl_write(b"GDT: ");
        if GDT_VALID {
            repl_write(b"OK");
        } else {
            repl_write(b"FAIL");
        }
        repl_write(b"  base=0x");
        repl_write_hex32(GDT_BASE);
        repl_write(b"  limit=0x");
        repl_write_hex16(GDT_LIMIT);
        repl_write(b" (expected: 0x002F)\r\n");
        
        // IDT
        repl_write(b"IDT: ");
        if IDT_VALID {
            repl_write(b"OK");
        } else {
            repl_write(b"FAIL");
        }
        repl_write(b"  base=0x");
        repl_write_hex32(IDT_BASE);
        repl_write(b"  limit=0x");
        repl_write_hex16(IDT_LIMIT);
        repl_write(b" (expected: 0x017F)\r\n");
        
        // IDT CPL
        repl_write(b"IDT CPL: ");
        if IDT_CPL_VALID {
            repl_write(b"OK (48 gates DPL=0)\r\n");
        } else {
            repl_write(b"FAIL  attrs=0x");
            let hi = ((IDT_CPL_CONFIG >> 4) & 0xF) as u8;
            let lo = (IDT_CPL_CONFIG & 0xF) as u8;
            repl_write(&[hi.to_hex_digit(), lo.to_hex_digit()]);
            repl_write(b"\r\n");
        }
        
        // TSS
        repl_write(b"TSS: ");
        if TSS_VALID {
            repl_write(b"OK");
        } else {
            repl_write(b"NOT LOADED");
        }
        repl_write(b"  sel=0x");
        repl_write_hex16(TSS_SELECTOR);
        if TSS_SELECTOR != 0 {
            let ti = ((TSS_SELECTOR >> 2) & 1) as u8;
            let rpl = (TSS_SELECTOR & 0x3) as u8;
            let index = TSS_SELECTOR >> 3;
            repl_write(b"  TI=");
            repl_write(&[b'0' + ti]);
            repl_write(b"  RPL=");
            repl_write(&[b'0' + rpl]);
            repl_write(b"  idx=0x");
            let mut idx_buf = [b'0'; 4];
            // Convert u16 to hex string manually
            let mut val = index;
            for j in 0..4 {
                let digit = (val & 0xF) as u8;
                idx_buf[3-j] = if digit < 10 { b'0' + digit } else { b'a' + digit - 10 };
                val >>= 4;
            }
            repl_write(&idx_buf);
        }
        repl_write(b"\r\n");
        
        // TSS CPL
        repl_write(b"TSS CPL: ");
        if TSS_CPL_VALID {
            repl_write(b"OK (ESP0/SS0 valid)");
        } else {
            repl_write(b"FAIL");
        }
        repl_write(b"  ESP0=0x");
        repl_write_hex32(TSS_ESP0);
        repl_write(b"  SS0=0x");
        repl_write_hex16(TSS_SS0);
        if TSS_SS0 != 0x10 {
            repl_write(b" (expected: 0x10)");
        }
        repl_write(b"\r\n");
    }
}

/// Helper trait for converting u8 to hex digit
trait HexDigit {
    fn to_hex_digit(self) -> u8;
}

impl HexDigit for u8 {
    fn to_hex_digit(self) -> u8 {
        let val = self & 0xF;
        if val < 10 {
            b'0' + val
        } else {
            b'a' + (val - 10)
        }
    }
}

// Main REPL loop (VGA-only) - Menu-driven interface
use super::commands::*;
use super::keyboard::{poll_input_event, flush_keyboard, InputEvent};
use crate::monitor;
use crate::vga::*;

const MAX_INPUT: usize = 32;
const REPL_START_ROW: usize = 12;

pub static mut REPL_ROW: usize = REPL_START_ROW;
pub static mut REPL_COL: usize = 0;

/// REPL command enum - each variant maps to a menu number
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Command {
    Regs = 1,
    Map = 2,
    Gdt = 3,
    Tss = 4,
    Cr0 = 5,
    Cr4 = 6,
    Eflags = 7,
    DumpAll = 8,
    Sti = 9,
    Cli = 10,
    Continue = 11,
    Help = 12,
    GpfInfo = 13,
    GpfGregs = 14,
    GpfVal = 15,
    TestTss = 16,
    Tf = 17,
}

/// Menu entry with number, name, and description
struct MenuEntry {
    num: u8,
    name: &'static str,
    desc: &'static str,
}

/// Get all menu entries
fn get_menu_entries() -> [MenuEntry; 17] {
    [
        MenuEntry { num: 1, name: "regs", desc: "Show CPU registers" },
        MenuEntry { num: 2, name: "map", desc: "Show memory map" },
        MenuEntry { num: 3, name: "gdt", desc: "Show GDT" },
        MenuEntry { num: 4, name: "tss", desc: "Show TSS" },
        MenuEntry { num: 5, name: "cr0", desc: "Show CR0" },
        MenuEntry { num: 6, name: "cr4", desc: "Show CR4" },
        MenuEntry { num: 7, name: "eflags", desc: "Show EFLAGS" },
        MenuEntry { num: 8, name: "dumpall", desc: "Dump all state" },
        MenuEntry { num: 9, name: "sti", desc: "Set interrupt flag" },
        MenuEntry { num: 10, name: "cli", desc: "Clear interrupt flag" },
        MenuEntry { num: 11, name: "continue", desc: "Resume kernel" },
        MenuEntry { num: 12, name: "help", desc: "Show this menu" },
        MenuEntry { num: 13, name: "gpfinfo", desc: "GPF info" },
        MenuEntry { num: 14, name: "gpfgregs", desc: "GPF registers" },
        MenuEntry { num: 15, name: "gpfval", desc: "GPF fault value" },
        MenuEntry { num: 16, name: "testtss", desc: "Test TSS" },
        MenuEntry { num: 17, name: "tf", desc: "Toggle TF flag" },
    ]
}

/// Clear a VGA row
unsafe fn vga_clear_row(row: usize) {
    for x in 0..VGA_COLUMNS {
        vga_write_char(x, row, b' ', VGA_ATTR_WHITE);
    }
}

/// Write a newline to VGA
pub unsafe fn vga_write_newline() {
    REPL_COL = 0;
    REPL_ROW += 1;
    if REPL_ROW >= VGA_ROWS {
        for row in 1..VGA_ROWS {
            for col in 0..VGA_COLUMNS {
                let ch = vga_read_char(col, row);
                vga_write_char(col, row - 1, ch.0, ch.1);
            }
        }
        vga_clear_row(VGA_ROWS - 1);
        REPL_ROW = VGA_ROWS - 1;
    }
}

/// Write string to VGA at cursor
pub unsafe fn vga_write_at_cursor(s: &[u8]) {
    for ch in s {
        if *ch == b'\n' {
            vga_write_newline();
        } else {
            vga_write_char(REPL_COL, REPL_ROW, *ch, VGA_ATTR_WHITE);
            REPL_COL += 1;
            if REPL_COL >= VGA_COLUMNS {
                vga_write_newline();
            }
        }
    }
}

/// Echo a character to VGA
unsafe fn vga_echo_char(c: u8) {
    vga_write_char(REPL_COL, REPL_ROW, c, VGA_ATTR_WHITE);
    REPL_COL += 1;
    if REPL_COL >= VGA_COLUMNS {
        vga_write_newline();
    }
}

/// Backspace
unsafe fn vga_backspace() {
    if REPL_COL > 0 {
        REPL_COL -= 1;
        vga_write_char(REPL_COL, REPL_ROW, b' ', VGA_ATTR_WHITE);
    }
}

/// Parse a number from input string
fn parse_number(s: &str) -> Option<u8> {
    if s.is_empty() {
        return None;
    }
    let bytes = s.as_bytes();
    if bytes.len() > 3 {
        return None;
    }
    let mut result: u8 = 0;
    for &b in bytes {
        if b < b'0' || b > b'9' {
            return None;
        }
        result = result * 10 + (b - b'0') as u8;
    }
    if result == 0 || result > 17 {
        return None;
    }
    Some(result)
}

/// Convert u8 to string (no_std compatible)
fn num_to_str(n: u8, buf: &mut [u8; 3]) -> usize {
    if n < 10 {
        buf[0] = b'0' + n;
        1
    } else if n < 100 {
        buf[0] = b'0' + (n / 10);
        buf[1] = b'0' + (n % 10);
        2
    } else {
        buf[0] = b'0' + (n / 100);
        buf[1] = b'0' + ((n / 10) % 10);
        buf[2] = b'0' + (n % 10);
        3
    }
}

/// Display the command menu
unsafe fn show_menu() {
    vga_write_at_cursor(b"\n=== RING 0 DEBUG REPL MENU ===\n\n");
    
    let entries = get_menu_entries();
    for entry in &entries {
        vga_write_at_cursor(b"  ");
        let mut buf = [0u8; 3];
        let len = num_to_str(entry.num, &mut buf);
        vga_write_at_cursor(&buf[..len]);
        vga_write_at_cursor(b": ");
        vga_write_at_cursor(entry.name.as_bytes());
        vga_write_at_cursor(b" - ");
        vga_write_at_cursor(entry.desc.as_bytes());
        vga_write_at_cursor(b"\n");
    }
    
    vga_write_at_cursor(b"\nEnter command number (1-17) or 'h' for help: ");
}

/// Execute command by number
fn execute_command(num: u8) -> bool {
    match num {
        1 => cmd_regs(),
        2 => cmd_map(&[]),
        3 => cmd_gdt(&[]),
        4 => cmd_tss(&[]),
        5 => cmd_cr0(&[]),
        6 => cmd_cr4(&[]),
        7 => cmd_eflags(&[]),
        8 => cmd_dumpall(&[]),
        9 => cmd_sti(&[]),
        10 => cmd_cli(&[]),
        11 => return cmd_continue(&[]),
        12 => cmd_help(&[]),
        13 => cmd_gpfinfo(&[]),
        14 => cmd_gpfgregs(&[]),
        15 => cmd_gpfval(&[]),
        16 => cmd_testtss(&[]),
        17 => cmd_tf(&[]),
        _ => {
            unsafe {
                vga_write_at_cursor(b"\nInvalid command number.\n");
            }
        }
    }
    false
}

/// Run the REPL loop. Returns true if user typed 'continue' to exit.
pub fn run_repl() -> bool {
    let mut input = [0u8; MAX_INPUT];
    let mut pos: usize;

    flush_keyboard();

    unsafe {
        REPL_ROW = REPL_START_ROW;
        REPL_COL = 0;
        
        for row in REPL_START_ROW..VGA_ROWS {
            vga_clear_row(row);
        }
        
        vga_write_at_cursor(b"\n=== RING 0 DEBUG REPL ===\n");
        show_menu();
    }

    loop {
        unsafe {
            vga_write_at_cursor(b"\nring0> ");
        }

        pos = 0;
        input = [0u8; MAX_INPUT];

        loop {
            unsafe {
                for _ in 0..100 {
                    core::arch::asm!("pause");
                }
            }
            
            if let Some(event) = poll_input_event() {
                match event {
                    InputEvent::Enter => {
                        break;
                    }
                    InputEvent::Backspace => {
                        if pos > 0 {
                            pos -= 1;
                            unsafe { vga_backspace(); }
                        }
                    }
                    InputEvent::Character(c) => {
                        if (c >= '0' && c <= '9') || c == 'h' || c == 'H' {
                            if pos < MAX_INPUT - 1 {
                                input[pos] = c as u8;
                                pos += 1;
                                unsafe { vga_echo_char(c as u8); }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        if pos == 0 {
            continue;
        }

        input[pos] = 0;
        let cmd_str = core::str::from_utf8(&input[..pos]).unwrap_or("");

        // Check for 'h' or 'H' (help)
        if cmd_str == "h" || cmd_str == "H" {
            unsafe { show_menu(); }
            continue;
        }

        // Parse command number
        match parse_number(cmd_str) {
            Some(num) => {
                if execute_command(num) {
                    return true;
                }
                unsafe {
                    vga_write_at_cursor(b"\n");
                    monitor::vga_draw_moving_display();
                }
            }
            None => {
                unsafe {
                    vga_write_at_cursor(b"\nInvalid input. Enter 1-17 or 'h' for help.\n");
                }
            }
        }
    }
}

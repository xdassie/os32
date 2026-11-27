// Main REPL loop (VGA-only)
use super::commands::*;
use super::helpers::*;
use super::keyboard::{poll_input_event, flush_keyboard, InputEvent};

const MAX_INPUT: usize = 256;
const REPL_START_ROW: usize = 12; // Start after hardware status (rows 0-11)

pub static mut REPL_ROW: usize = REPL_START_ROW;
pub static mut REPL_COL: usize = 0;

/// Clear a VGA row
unsafe fn vga_clear_row(row: usize) {
    for x in 0..VGA_COLUMNS {
        vga_write_char(x, row, b' ', VGA_ATTR_WHITE);
    }
}

/// Write a newline to VGA, advancing cursor
pub unsafe fn vga_write_newline() {
    REPL_COL = 0;
    REPL_ROW += 1;
    if REPL_ROW >= VGA_ROWS {
        // Scroll up: copy rows 1-24 to rows 0-23
        for row in 1..VGA_ROWS {
            for col in 0..VGA_COLUMNS {
                // Read from row+1, write to row-1 (shift up by 1)
                let ch = vga_read_char(col, row);
                vga_write_char(col, row - 1, ch.0, ch.1);
            }
        }
        // Clear the last row
        vga_clear_row(VGA_ROWS - 1);
        REPL_ROW = VGA_ROWS - 1; // Keep output on last row
    }
}

/// Write a string to VGA at current cursor position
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

/// Write a character with echo (for keyboard input)
unsafe fn vga_echo_char(c: u8) {
    vga_write_char(REPL_COL, REPL_ROW, c, VGA_ATTR_WHITE);
    REPL_COL += 1;
    if REPL_COL >= VGA_COLUMNS {
        vga_write_newline();
    }
}

/// Backspace: delete last character
unsafe fn vga_backspace() {
    if REPL_COL > 0 {
        REPL_COL -= 1;
        vga_write_char(REPL_COL, REPL_ROW, b' ', VGA_ATTR_WHITE);
    }
}

/// Run the REPL loop. Returns true if user typed 'continue' to exit.
pub fn run_repl() -> bool {
    let mut input = [0u8; MAX_INPUT];
    let mut pos: usize;

    // Flush any pending keyboard data
    flush_keyboard();

    // Initialize REPL area
    unsafe {
        REPL_ROW = REPL_START_ROW;
        REPL_COL = 0;
        
        // Clear REPL area
        for row in REPL_START_ROW..VGA_ROWS {
            vga_clear_row(row);
        }
        
        vga_write_at_cursor(b"\n=== RING 0 DEBUG REPL ===\n");
        vga_write_at_cursor(b"Type 'help' for commands\n");
    }

    loop {
        // Print prompt
        unsafe {
            vga_write_at_cursor(b"\nring0> ");
        }

        // Clear input
        pos = 0;
        input = [0u8; MAX_INPUT];

        // Read command
        loop {
            // Small delay to prevent timing issues with keyboard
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
                            unsafe {
                                vga_backspace();
                            }
                        }
                    }
                    InputEvent::Character(c) => {
                        if c >= ' ' && c <= '~' && pos < MAX_INPUT - 1 {
                            input[pos] = c as u8;
                            pos += 1;
                            unsafe {
                                vga_echo_char(c as u8);
                            }
                        }
                    }
                    InputEvent::Tab => {
                        // Could implement tab completion here
                        // For now, just ignore
                    }
                    InputEvent::Escape => {
                        // Could clear input on escape
                        // For now, just ignore
                    }
                    // Arrow keys could be used for navigation
                    // For now, just ignore in command input mode
                    InputEvent::ArrowUp | InputEvent::ArrowDown | 
                    InputEvent::ArrowLeft | InputEvent::ArrowRight |
                    InputEvent::F1 | InputEvent::F2 | InputEvent::F3 |
                    InputEvent::F4 | InputEvent::F5 | InputEvent::F6 |
                    InputEvent::F7 | InputEvent::F8 | InputEvent::F9 |
                    InputEvent::F10 | InputEvent::F11 | InputEvent::F12 => {
                        // Reserved for future navigation features
                    }
                }
            }
        }

        // Process command
        if pos == 0 {
            continue;
        }

        // Null-terminate for safety
        input[pos] = 0;

        // Convert to string
        let cmd_str = core::str::from_utf8(&input[..pos]).unwrap_or("");
        let cmd_str = cmd_str.trim();

        if cmd_str.is_empty() {
            continue;
        }

        // Parse command and arguments
        let cmd_end = cmd_str.find(' ').map(|i| i).unwrap_or(cmd_str.len());
        let cmd = &cmd_str[..cmd_end];
        
        // Convert cmd to lowercase in place using a fixed buffer
        let mut cmd_lower = [0u8; 32];
        let cmd_len = cmd.len().min(31);
        for (i, c) in cmd[..cmd_len].bytes().enumerate() {
            cmd_lower[i] = c.to_ascii_lowercase();
        }
        cmd_lower[cmd_len] = 0;
        let cmd_lower_str = core::str::from_utf8(&cmd_lower[..cmd_len]).unwrap_or("");
        
        let args_str = if cmd_end < cmd_str.len() {
            &cmd_str[cmd_end + 1..]
        } else {
            ""
        };

        // Dispatch command
        match cmd_lower_str {
            "regs" => cmd_regs(),
            "dump" => {
                // Parse up to 2 args into fixed array
                let mut args: [&str; 2] = ["", ""];
                let mut arg_count = 0;
                for arg in args_str.split_whitespace() {
                    if arg_count < 2 {
                        args[arg_count] = arg;
                        arg_count += 1;
                    }
                }
                cmd_dump(&args[..arg_count])
            }
            "stack" => {
                // Parse up to 1 arg
                let mut args: [&str; 1] = [""];
                let mut arg_count = 0;
                for arg in args_str.split_whitespace() {
                    if arg_count < 1 {
                        args[arg_count] = arg;
                        arg_count += 1;
                    }
                }
                cmd_stack(&args[..arg_count])
            }
            "map" => cmd_map(&[]),
            "gdt" => cmd_gdt(&[]),
            "idt" => cmd_idt(&[]),
            "idtdump" => {
                // Parse up to 2 args for start and end vector
                let mut args: [&str; 2] = ["", ""];
                let mut arg_count = 0;
                for arg in args_str.split_whitespace() {
                    if arg_count < 2 {
                        args[arg_count] = arg;
                        arg_count += 1;
                    }
                }
                cmd_idtdump(&args[..arg_count])
            }
            "tss" => cmd_tss(&[]),
            "testtss" => cmd_testtss(&[]),
            "cr0" => cmd_cr0(&[]),
            "cr4" => cmd_cr4(&[]),
            "eflags" => cmd_eflags(&[]),
            "jump" => {
                // Parse 2 args: type (idt/tss) and number
                let mut args: [&str; 2] = ["", ""];
                let mut arg_count = 0;
                for arg in args_str.split_whitespace() {
                    if arg_count < 2 {
                        args[arg_count] = arg;
                        arg_count += 1;
                    }
                }
                cmd_jump(&args[..arg_count])
            }
            "push" => {
                // Parse 1 arg: value
                let mut args: [&str; 1] = [""];
                let mut arg_count = 0;
                for arg in args_str.split_whitespace() {
                    if arg_count < 1 {
                        args[arg_count] = arg;
                        arg_count += 1;
                    }
                }
                cmd_push(&args[..arg_count])
            }
            "dumpall" => cmd_dumpall(&[]),
            "hlt" => {
                cmd_hlt(&[]);
                return true;
            }
            "sti" => cmd_sti(&[]),
            "cli" => cmd_cli(&[]),
            "continue" => {
                return cmd_continue(&[]);
            }
            "help" => cmd_help(&[]),
            "gpfinfo" => cmd_gpfinfo(&[]),
            "gpfgregs" => cmd_gpfgregs(&[]),
            "gpfstack" => {
                let mut args: [&str; 1] = [""];
                let mut arg_count = 0;
                for arg in args_str.split_whitespace() {
                    if arg_count < 1 {
                        args[arg_count] = arg;
                        arg_count += 1;
                    }
                }
                cmd_gpfstack(&args[..arg_count])
            }
            "gpfval" => cmd_gpfval(&[]),
            _ => {
                unsafe {
                    vga_write_at_cursor(b"Unknown command. Type 'help' for list.\r\n");
                }
            }
        }
    }
}

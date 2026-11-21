// PS/2 Keyboard driver for REPL using pc-keyboard crate
// Direct hardware access to PS/2 ports with proper scancode decoding

use pc_keyboard::{KeyCode, KeyState, PS2Keyboard, ScancodeSet1, HandleControl, layouts::Us104Key};

/// PS2Keyboard instance for decoding scancodes
/// Using static mut for simplicity in bare-metal context
static mut KEYBOARD: PS2Keyboard<Us104Key, ScancodeSet1> = 
    PS2Keyboard::new(ScancodeSet1::new(), Us104Key, HandleControl::Ignore);

/// Track shift key state manually (pc-keyboard 0.9.0 doesn't expose modifiers in KeyEvent)
static mut SHIFT_PRESSED: bool = false;

/// Input event abstraction for the REPL
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputEvent {
    /// Printable character
    Character(char),
    /// Backspace key
    Backspace,
    /// Enter key
    Enter,
    /// Tab key
    Tab,
    /// Escape key
    Escape,
    /// Arrow keys
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    /// Special function keys
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
}

/// Read a single scancode byte from the PS/2 keyboard port
///
/// # Safety
/// Performs direct port I/O to hardware ports 0x64 (status) and 0x60 (data)
#[inline]
unsafe fn read_scancode() -> Option<u8> {
    // Check if keyboard has data (KBD_STATUS port 0x64, bit 0 = output buffer full)
    let status: u8;
    core::arch::asm!("in al, 0x64", out("al") status);

    if status & 0x01 != 0 {
        // Data available, read scancode from data port 0x60
        let scancode: u8;
        core::arch::asm!("in al, 0x60", out("al") scancode);
        Some(scancode)
    } else {
        None
    }
}

/// Flush/clear any pending keyboard data from the PS/2 buffer
///
/// # Safety
/// Performs direct port I/O to hardware ports 0x64 (status) and 0x60 (data)
pub fn flush_keyboard() {
    unsafe {
        // Reset keyboard state to clear any partial sequences
        KEYBOARD = PS2Keyboard::new(ScancodeSet1::new(), Us104Key, HandleControl::Ignore);
        
        // Drain any pending scancodes from the keyboard buffer
        while let Some(_scancode) = read_scancode() {
            // Discard all pending data
        }
    }
}

/// Convert a KeyCode to an InputEvent
/// Handles shift and special keys appropriately
fn keycode_to_event(key_code: KeyCode, shift_pressed: bool) -> Option<InputEvent> {
    // Helper for shifted/unshifted character pairs
    macro_rules! shift_char {
        ($key:ident, $unshifted:expr, $shifted:expr) => {
            if key_code == KeyCode::$key {
                return if shift_pressed {
                    Some(InputEvent::Character($shifted))
                } else {
                    Some(InputEvent::Character($unshifted))
                };
            }
        };
    }

    // Handle special keys first
    match key_code {
        KeyCode::Escape => return Some(InputEvent::Escape),
        KeyCode::Return => return Some(InputEvent::Enter),
        KeyCode::Backspace => return Some(InputEvent::Backspace),
        KeyCode::Tab => return Some(InputEvent::Tab),
        KeyCode::ArrowUp => return Some(InputEvent::ArrowUp),
        KeyCode::ArrowDown => return Some(InputEvent::ArrowDown),
        KeyCode::ArrowLeft => return Some(InputEvent::ArrowLeft),
        KeyCode::ArrowRight => return Some(InputEvent::ArrowRight),
        KeyCode::F1 => return Some(InputEvent::F1),
        KeyCode::F2 => return Some(InputEvent::F2),
        KeyCode::F3 => return Some(InputEvent::F3),
        KeyCode::F4 => return Some(InputEvent::F4),
        KeyCode::F5 => return Some(InputEvent::F5),
        KeyCode::F6 => return Some(InputEvent::F6),
        KeyCode::F7 => return Some(InputEvent::F7),
        KeyCode::F8 => return Some(InputEvent::F8),
        KeyCode::F9 => return Some(InputEvent::F9),
        KeyCode::F10 => return Some(InputEvent::F10),
        KeyCode::F11 => return Some(InputEvent::F11),
        KeyCode::F12 => return Some(InputEvent::F12),
        _ => {}
    }

    // Number row (with shift)
    shift_char!(Key1, '1', '!');
    shift_char!(Key2, '2', '@');
    shift_char!(Key3, '3', '#');
    shift_char!(Key4, '4', '$');
    shift_char!(Key5, '5', '%');
    shift_char!(Key6, '6', '^');
    shift_char!(Key7, '7', '&');
    shift_char!(Key8, '8', '*');
    shift_char!(Key9, '9', '(');
    shift_char!(Key0, '0', ')');
    shift_char!(OemMinus, '-', '_');
    shift_char!(OemPlus, '=', '+');

    // Letter keys (shift makes them uppercase)
    macro_rules! letter {
        ($key:ident, $ch:expr) => {
            if key_code == KeyCode::$key {
                return Some(InputEvent::Character(if shift_pressed {
                    $ch.to_ascii_uppercase()
                } else {
                    $ch
                }));
            }
        };
    }

    letter!(A, 'a');
    letter!(B, 'b');
    letter!(C, 'c');
    letter!(D, 'd');
    letter!(E, 'e');
    letter!(F, 'f');
    letter!(G, 'g');
    letter!(H, 'h');
    letter!(I, 'i');
    letter!(J, 'j');
    letter!(K, 'k');
    letter!(L, 'l');
    letter!(M, 'm');
    letter!(N, 'n');
    letter!(O, 'o');
    letter!(P, 'p');
    letter!(Q, 'q');
    letter!(R, 'r');
    letter!(S, 's');
    letter!(T, 't');
    letter!(U, 'u');
    letter!(V, 'v');
    letter!(W, 'w');
    letter!(X, 'x');
    letter!(Y, 'y');
    letter!(Z, 'z');

    // Other keys with shift variants
    shift_char!(OemComma, ',', '<');
    shift_char!(OemPeriod, '.', '>');
    shift_char!(Oem2, '/', '?');
    shift_char!(Oem1, ';', ':');
    shift_char!(Oem3, '\'', '"');
    shift_char!(Oem4, '[', '{');
    shift_char!(Oem6, ']', '}');
    shift_char!(Oem5, '\\', '|');
    shift_char!(Oem8, '`', '~');
    shift_char!(Spacebar, ' ', ' ');

    // Numpad operators
    if key_code == KeyCode::NumpadAdd {
        return Some(InputEvent::Character('+'));
    }
    if key_code == KeyCode::NumpadSubtract {
        return Some(InputEvent::Character('-'));
    }
    if key_code == KeyCode::NumpadMultiply {
        return Some(InputEvent::Character('*'));
    }
    if key_code == KeyCode::NumpadDivide {
        return Some(InputEvent::Character('/'));
    }

    // Numpad numbers
    match key_code {
        KeyCode::Numpad1 => Some(InputEvent::Character('1')),
        KeyCode::Numpad2 => Some(InputEvent::Character('2')),
        KeyCode::Numpad3 => Some(InputEvent::Character('3')),
        KeyCode::Numpad4 => Some(InputEvent::Character('4')),
        KeyCode::Numpad5 => Some(InputEvent::Character('5')),
        KeyCode::Numpad6 => Some(InputEvent::Character('6')),
        KeyCode::Numpad7 => Some(InputEvent::Character('7')),
        KeyCode::Numpad8 => Some(InputEvent::Character('8')),
        KeyCode::Numpad9 => Some(InputEvent::Character('9')),
        KeyCode::Numpad0 => Some(InputEvent::Character('0')),
        KeyCode::NumpadEnter => Some(InputEvent::Enter),
        KeyCode::NumpadPeriod => Some(InputEvent::Character('.')),
        _ => None,
    }
}

/// Poll for a single keyboard input event
///
/// Returns:
/// - Some(InputEvent::Character(c)) for printable characters
/// - Some(InputEvent::Backspace) for backspace
/// - Some(InputEvent::Enter) for enter
/// - Some(InputEvent::Tab) for tab
/// - Some(InputEvent::Escape) for escape
/// - Some(InputEvent::Arrow*) for arrow keys
/// - None if no key pressed or key is not relevant for REPL
///
/// # Safety
/// Performs direct port I/O to hardware ports 0x64 (status) and 0x60 (data)
pub fn poll_input_event() -> Option<InputEvent> {
    unsafe {
        if let Some(scancode) = read_scancode() {
            // Feed the scancode to pc-keyboard
            match KEYBOARD.add_byte(scancode) {
                Ok(Some(event)) => {
                    // Track shift key state manually
                    match event.code {
                        KeyCode::LShift | KeyCode::RShift => {
                            SHIFT_PRESSED = event.state == KeyState::Down;
                            return None; // Don't return shift as an event
                        }
                        _ => {}
                    }

                    // Ignore key release events for other keys
                    if event.state == KeyState::Up {
                        return None;
                    }

                    // Convert to InputEvent using tracked shift state
                    keycode_to_event(event.code, SHIFT_PRESSED)
                }
                Ok(None) => None,  // No event (e.g., partial scancode sequence)
                Err(_) => None,     // Error decoding scancode
            }
        } else {
            None
        }
    }
}

/// Compatibility wrapper: poll for a single printable character
/// This maintains the existing API for callers that expect Option<char>
///
/// Returns:
/// - Some('\n') for Enter
/// - Some('\x08') for Backspace
/// - Some('\t') for Tab
/// - Some('\x1B') for Escape
/// - Some(c) for printable characters
/// - None for other keys or no input
pub fn poll_keyboard() -> Option<char> {
    match poll_input_event() {
        Some(InputEvent::Character(c)) => Some(c),
        Some(InputEvent::Enter) => Some('\n'),
        Some(InputEvent::Backspace) => Some('\x08'),
        Some(InputEvent::Tab) => Some('\t'),
        Some(InputEvent::Escape) => Some('\x1B'),
        // Arrow keys and function keys are ignored in char mode
        _ => None,
    }
}

/// Check if a character is ASCII printable
#[inline]
pub fn is_ascii_printable(c: char) -> bool {
    c >= ' ' && c <= '~'
}

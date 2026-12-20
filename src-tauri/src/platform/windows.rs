use std::sync::Mutex;
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
    MOUSEINPUT, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, SetCursorPos, SM_CXSCREEN, SM_CYSCREEN,
};

use crate::platform::{BackendStatus, InputBackend, PlatformError};

pub struct WindowsBackend {
    click_lock: Mutex<()>,
    saved_drag_pos: Mutex<Option<(i32, i32)>>,
}

impl WindowsBackend {
    pub fn try_init() -> Result<Self, PlatformError> {
        Ok(Self {
            click_lock: Mutex::new(()),
            saved_drag_pos: Mutex::new(None),
        })
    }
}

/// Maps canonical Linux evdev keycodes to `(Win32 VK, is_extended)`.
fn evdev_to_vk(code: u32) -> Option<(u16, bool)> {
    let pair = match code {
        1 => (0x1B, false),   // ESC
        2..=10 => ((0x31 + (code - 2)) as u16, false), // 1..9
        11 => (0x30, false),  // 0
        12 => (0xBD, false),  // - / VK_OEM_MINUS
        13 => (0xBB, false),  // = / VK_OEM_PLUS
        14 => (0x08, false),  // BACKSPACE
        15 => (0x09, false),  // TAB
        16 => (0x51, false),  // Q
        17 => (0x57, false),  // W
        18 => (0x45, false),  // E
        19 => (0x52, false),  // R
        20 => (0x54, false),  // T
        21 => (0x59, false),  // Y
        22 => (0x55, false),  // U
        23 => (0x49, false),  // I
        24 => (0x4F, false),  // O
        25 => (0x50, false),  // P
        26 => (0xDB, false),  // [ / ğ / VK_OEM_4
        27 => (0xDD, false),  // ] / ü / VK_OEM_6
        28 => (0x0D, false),  // ENTER
        29 => (0xA2, false),  // LCTRL
        30 => (0x41, false),  // A
        31 => (0x53, false),  // S
        32 => (0x44, false),  // D
        33 => (0x46, false),  // F
        34 => (0x47, false),  // G
        35 => (0x48, false),  // H
        36 => (0x4A, false),  // J
        37 => (0x4B, false),  // K
        38 => (0x4C, false),  // L
        39 => (0xBA, false),  // ; / ş / VK_OEM_1
        40 => (0xDE, false),  // ' / i / VK_OEM_7
        41 => (0xC0, false),  // ` / VK_OEM_3
        42 => (0xA0, false),  // LSHIFT
        43 => (0xDC, false),  // \ / , / VK_OEM_5
        44 => (0x5A, false),  // Z
        45 => (0x58, false),  // X
        46 => (0x43, false),  // C
        47 => (0x56, false),  // V
        48 => (0x42, false),  // B
        49 => (0x4E, false),  // N
        50 => (0x4D, false),  // M
        51 => (0xBC, false),  // , / ö / VK_OEM_COMMA
        52 => (0xBE, false),  // . / ç / VK_OEM_PERIOD
        53 => (0xBF, false),  // / / VK_OEM_2
        54 => (0xA1, true),   // RSHIFT
        55 => (0x6A, false),  // KP_MULTIPLY
        56 => (0xA4, false),  // LALT
        57 => (0x20, false),  // SPACE
        58 => (0x14, false),  // CAPSLOCK
        59..=68 => ((0x70 + (code - 59)) as u16, false), // F1..F10
        69 => (0x90, true),   // NUMLOCK
        70 => (0x91, false),  // SCROLLLOCK
        71 => (0x67, false),  // KP_7
        72 => (0x68, false),  // KP_8
        73 => (0x69, false),  // KP_9
        74 => (0x6D, false),  // KP_MINUS
        75 => (0x64, false),  // KP_4
        76 => (0x65, false),  // KP_5
        77 => (0x66, false),  // KP_6
        78 => (0x6B, false),  // KP_PLUS
        79 => (0x61, false),  // KP_1
        80 => (0x62, false),  // KP_2
        81 => (0x63, false),  // KP_3
        82 => (0x60, false),  // KP_0
        83 => (0x6E, false),  // KP_DOT
        86 => (0xE2, false),  // IntlBackslash (< >) / VK_OEM_102
        87 => (0x7A, false),  // F11
        88 => (0x7B, false),  // F12
        96 => (0x0D, true),   // KP_ENTER
        97 => (0xA3, true),   // RCTRL
        98 => (0x6F, true),   // KP_SLASH
        99 => (0x2C, true),   // SYSRQ / PrintScreen
        100 => (0xA5, true),  // RALT / AltGr
        102 => (0x24, true),  // HOME
        103 => (0x26, true),  // UP
        104 => (0x21, true),  // PAGEUP
        105 => (0x25, true),  // LEFT
        106 => (0x27, true),  // RIGHT
        107 => (0x23, true),  // END
        108 => (0x28, true),  // DOWN
        109 => (0x22, true),  // PAGEDOWN
        110 => (0x2D, true),  // INSERT
        111 => (0x2E, true),  // DELETE
        119 => (0x13, false), // PAUSE
        125 => (0x5B, true),  // LWIN / MetaLeft
        126 => (0x5C, true),  // RWIN / MetaRight
        127 => (0x5D, true),  // ContextMenu
        _ => return None,
    };
    Some(pair)
}

impl InputBackend for WindowsBackend {
    fn status(&self) -> BackendStatus {
        BackendStatus {
            os: "windows".into(),
            session: "Win32".into(),
            driver: "SendInput".into(),
            ready: true,
            message: "Hazır".into(),
        }
    }

    fn get_screen_size(&self) -> (u32, u32) {
        unsafe {
            let w = GetSystemMetrics(SM_CXSCREEN).max(1) as u32;
            let h = GetSystemMetrics(SM_CYSCREEN).max(1) as u32;
            (w, h)
        }
    }

    fn get_cursor_pos(&self) -> Result<(i32, i32), PlatformError> {
        let mut pt = POINT { x: 0, y: 0 };
        unsafe {
            GetCursorPos(&mut pt)
                .map_err(|e| PlatformError::Io(format!("GetCursorPos hatası: {}", e)))?;
        }
        Ok((pt.x, pt.y))
    }

    fn inject_move(&self, x: i32, y: i32) -> Result<(), PlatformError> {
        unsafe {
            SetCursorPos(x, y)
                .map_err(|e| PlatformError::Io(format!("SetCursorPos hatası: {}", e)))?;
        }
        Ok(())
    }

    fn inject_click(&self, button: u8, pressed: bool) -> Result<(), PlatformError> {
        let flags = match (button, pressed) {
            (1, true) => MOUSEEVENTF_LEFTDOWN,
            (1, false) => MOUSEEVENTF_LEFTUP,
            (2, true) => MOUSEEVENTF_MIDDLEDOWN,
            (2, false) => MOUSEEVENTF_MIDDLEUP,
            (3, true) => MOUSEEVENTF_RIGHTDOWN,
            (3, false) => MOUSEEVENTF_RIGHTUP,
            _ => return Ok(()),
        };
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        unsafe {
            SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
        }
        Ok(())
    }

    fn begin_drag_save(&self) {
        if let Ok(mut slot) = self.saved_drag_pos.lock() {
            if slot.is_none() {
                *slot = self.get_cursor_pos().ok();
            }
        }
    }

    fn end_drag_restore(&self) {
        if let Ok(mut slot) = self.saved_drag_pos.lock() {
            if let Some((ox, oy)) = slot.take() {
                unsafe {
                    let _ = SetCursorPos(ox, oy);
                }
            }
        }
    }

    fn click_at(
        &self,
        x: i32,
        y: i32,
        button: u8,
        pressed: bool,
        restore_after: bool,
    ) -> Result<(), PlatformError> {
        let _guard = self.click_lock.lock().map_err(|_| PlatformError::Io("Kilit hatası".into()))?;
        let orig = if restore_after { self.get_cursor_pos().ok() } else { None };
        unsafe {
            let _ = SetCursorPos(x, y);
        }
        let res = self.inject_click(button, pressed);
        if let Some((ox, oy)) = orig {
            unsafe {
                let _ = SetCursorPos(ox, oy);
            }
        }
        res
    }

    fn inject_key(&self, keycode: u32, pressed: bool) -> Result<(), PlatformError> {
        let Some((vk, extended)) = evdev_to_vk(keycode) else {
            return Ok(());
        };
        let mut flags = KEYBD_EVENT_FLAGS(0);
        if extended {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        if !pressed {
            flags |= KEYEVENTF_KEYUP;
        }
        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    wScan: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        unsafe {
            SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
        }
        Ok(())
    }

    fn warp_cursor(&self, x: i32, y: i32) -> Result<(), PlatformError> {
        unsafe {
            SetCursorPos(x, y)
                .map_err(|e| PlatformError::Io(format!("SetCursorPos hatası: {}", e)))?;
        }
        Ok(())
    }
}

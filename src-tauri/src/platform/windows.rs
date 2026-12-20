use std::sync::Mutex;
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_KEYUP, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN,
    MOUSEEVENTF_RIGHTUP, MOUSEINPUT, VIRTUAL_KEY,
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

fn evdev_to_vk(code: u32) -> Option<u16> {
    let vk = match code {
        1 => 0x1B,  // ESC
        2..=10 => (0x31 + (code - 2)) as u16, // 1..9
        11 => 0x30, // 0
        12 => 0xBD, // -
        13 => 0xBB, // =
        14 => 0x08, // BACKSPACE
        15 => 0x09, // TAB
        16 => 0x51, // Q
        17 => 0x57, // W
        18 => 0x45, // E
        19 => 0x52, // R
        20 => 0x54, // T
        21 => 0x59, // Y
        22 => 0x55, // U
        23 => 0x49, // I
        24 => 0x4F, // O
        25 => 0x50, // P
        28 => 0x0D, // ENTER
        29 => 0xA2, // LCTRL
        30 => 0x41, // A
        31 => 0x53, // S
        32 => 0x44, // D
        33 => 0x46, // F
        34 => 0x47, // G
        35 => 0x48, // H
        36 => 0x4A, // J
        37 => 0x4B, // K
        38 => 0x4C, // L
        42 => 0xA0, // LSHIFT
        44 => 0x5A, // Z
        45 => 0x58, // X
        46 => 0x43, // C
        47 => 0x56, // V
        48 => 0x42, // B
        49 => 0x4E, // N
        50 => 0x4D, // M
        54 => 0xA1, // RSHIFT
        56 => 0xA4, // LALT
        57 => 0x20, // SPACE
        58 => 0x14, // CAPSLOCK
        59..=68 => (0x70 + (code - 59)) as u16, // F1..F10
        87 => 0x7A, // F11
        88 => 0x7B, // F12
        97 => 0xA3, // RCTRL
        100 => 0xA5, // RALT
        103 => 0x26, // UP
        105 => 0x25, // LEFT
        106 => 0x27, // RIGHT
        108 => 0x28, // DOWN
        111 => 0x2E, // DELETE
        125 => 0x5B, // LWIN
        _ => return None,
    };
    Some(vk)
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
        let Some(vk) = evdev_to_vk(keycode) else {
            return Ok(());
        };
        let flags = if pressed {
            KEYBD_EVENT_FLAGS(0)
        } else {
            KEYEVENTF_KEYUP
        };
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

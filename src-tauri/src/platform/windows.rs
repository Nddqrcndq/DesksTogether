use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN,
    MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEINPUT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN,
};

use crate::platform::{BackendStatus, InputBackend, PlatformError};

pub struct WindowsBackend;

impl WindowsBackend {
    pub fn try_init() -> Result<Self, PlatformError> {
        Ok(Self)
    }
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
        let (w, h) = self.get_screen_size();
        let abs_x = ((x as f64 / w as f64) * 65535.0) as i32;
        let abs_y = ((y as f64 / h as f64) * 65535.0) as i32;
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx: abs_x,
                    dy: abs_y,
                    mouseData: 0,
                    dwFlags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE,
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

    fn inject_click(&self, button: u8, pressed: bool) -> Result<(), PlatformError> {
        let flags = match (button, pressed) {
            (1, true) => MOUSEEVENTF_LEFTDOWN,
            (1, false) => MOUSEEVENTF_LEFTUP,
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
}

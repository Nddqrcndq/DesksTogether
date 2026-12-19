use std::path::Path;
use crate::platform::{BackendStatus, InputBackend, PlatformError};

pub struct WaylandBackend {
    uinput_ready: bool,
}

impl WaylandBackend {
    pub fn try_init() -> Result<Self, PlatformError> {
        if !Path::new("/dev/uinput").exists() {
            return Err(PlatformError::Unavailable("/dev/uinput bulunamadı".into()));
        }
        let can_open = std::fs::OpenOptions::new().write(true).open("/dev/uinput").is_ok();
        Ok(Self { uinput_ready: can_open })
    }
}

impl InputBackend for WaylandBackend {
    fn status(&self) -> BackendStatus {
        BackendStatus {
            os: "linux".into(),
            session: "Wayland".into(),
            driver: if self.uinput_ready {
                "evdev/uinput".into()
            } else {
                "evdev/uinput (izin gerekli)".into()
            },
            ready: self.uinput_ready,
            message: if self.uinput_ready {
                "Hazır".into()
            } else {
                "input grubu ve /dev/uinput kuralı gerekli".into()
            },
        }
    }

    fn get_cursor_pos(&self) -> Result<(i32, i32), PlatformError> {
        Err(PlatformError::Unavailable("Wayland evdev okuyucusu bir sonraki sürümde aktif edilecek".into()))
    }

    fn inject_move(&self, _x: i32, _y: i32) -> Result<(), PlatformError> {
        if !self.uinput_ready {
            return Err(PlatformError::PermissionDenied("/dev/uinput yazılabilir değil".into()));
        }
        Ok(())
    }

    fn inject_click(&self, _button: u8, _pressed: bool) -> Result<(), PlatformError> {
        if !self.uinput_ready {
            return Err(PlatformError::PermissionDenied("/dev/uinput yazılabilir değil".into()));
        }
        Ok(())
    }
}

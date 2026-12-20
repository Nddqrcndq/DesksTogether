use serde::Serialize;
use thiserror::Error;

#[cfg(target_os = "linux")]
pub mod linux_wayland;
#[cfg(target_os = "linux")]
pub mod linux_x11;
#[cfg(target_os = "windows")]
pub mod windows;

#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("Sürücü kullanılamıyor: {0}")]
    Unavailable(String),
    #[error("İzin eksik: {0}")]
    PermissionDenied(String),
    #[error("Girdi/çıktı hatası: {0}")]
    Io(String),
}

#[derive(Debug, Clone, Serialize)]
pub struct BackendStatus {
    pub os: String,
    pub session: String,
    pub driver: String,
    pub ready: bool,
    pub message: String,
}

pub trait InputBackend: Send + Sync {
    fn status(&self) -> BackendStatus;
    fn get_screen_size(&self) -> (u32, u32) { (1920, 1080) }
    fn get_cursor_pos(&self) -> Result<(i32, i32), PlatformError>;
    fn inject_move(&self, x: i32, y: i32) -> Result<(), PlatformError>;
    fn inject_click(&self, button: u8, pressed: bool) -> Result<(), PlatformError>;
    fn inject_key(&self, _keycode: u32, _pressed: bool) -> Result<(), PlatformError> {
        Ok(())
    }
    fn warp_cursor(&self, x: i32, y: i32) -> Result<(), PlatformError> {
        self.inject_move(x, y)
    }
    /// Returns raw accumulated physical mouse deltas if supported (e.g. Wayland evdev).
    /// When `Some`, the edge router uses pure deltas with zero warping (zero drift).
    fn take_delta(&self) -> Option<(i32, i32)> {
        None
    }
    /// Atomically delivers a click at `(x, y)` and restores the host cursor position
    /// where the OS allows querying it (Windows & X11), keeping independent cursors undisturbed.
    fn click_at(
        &self,
        x: i32,
        y: i32,
        button: u8,
        pressed: bool,
        _restore_after: bool,
    ) -> Result<(), PlatformError> {
        self.inject_move(x, y)?;
        self.inject_click(button, pressed)
    }
    /// Saves current host cursor coordinates so a drag operation can restore them on ButtonUp.
    fn begin_drag_save(&self) {}
    /// Restores host cursor coordinates saved at the start of a remote drag.
    fn end_drag_restore(&self) {}
}

pub fn detect_backend() -> Box<dyn InputBackend> {
    #[cfg(target_os = "linux")]
    {
        let session_type = std::env::var("XDG_SESSION_TYPE").unwrap_or_default().to_lowercase();
        let has_wayland = session_type == "wayland" || std::env::var("WAYLAND_DISPLAY").is_ok();

        if has_wayland {
            match linux_wayland::WaylandBackend::try_init() {
                Ok(b) => return Box::new(b),
                Err(err) => log::warn!("Wayland sürücüsü başlatılamadı, X11 deneniyor: {}", err),
            }
        }

        match linux_x11::X11Backend::try_init() {
            Ok(b) => Box::new(b),
            Err(err) => {
                log::warn!("X11 sürücüsü başlatılamadı, pasif mod aktif: {}", err);
                Box::new(NoopBackend::new("linux", &session_type, &err.to_string()))
            }
        }
    }

    #[cfg(target_os = "windows")]
    {
        match windows::WindowsBackend::try_init() {
            Ok(b) => Box::new(b),
            Err(err) => {
                log::warn!("Windows sürücüsü başlatılamadı: {}", err);
                Box::new(NoopBackend::new("windows", "win32", &err.to_string()))
            }
        }
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        Box::new(NoopBackend::new("other", "unknown", "Desteklenmeyen platform"))
    }
}

pub struct NoopBackend {
    status: BackendStatus,
}

impl NoopBackend {
    pub fn new(os: &str, session: &str, reason: &str) -> Self {
        Self {
            status: BackendStatus {
                os: os.to_string(),
                session: if session.is_empty() { "auto".to_string() } else { session.to_string() },
                driver: "Pasif Mod".to_string(),
                ready: false,
                message: reason.to_string(),
            },
        }
    }
}

impl InputBackend for NoopBackend {
    fn status(&self) -> BackendStatus {
        self.status.clone()
    }

    fn get_cursor_pos(&self) -> Result<(i32, i32), PlatformError> {
        Err(PlatformError::Unavailable("Pasif mod".into()))
    }

    fn inject_move(&self, _x: i32, _y: i32) -> Result<(), PlatformError> {
        Ok(())
    }

    fn inject_click(&self, _button: u8, _pressed: bool) -> Result<(), PlatformError> {
        Ok(())
    }
}

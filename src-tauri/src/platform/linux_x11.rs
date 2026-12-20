use std::sync::Mutex;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    ConnectionExt as _, BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT, KEY_PRESS_EVENT,
    KEY_RELEASE_EVENT, MOTION_NOTIFY_EVENT,
};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;

use crate::platform::{BackendStatus, InputBackend, PlatformError};

pub struct X11Backend {
    conn: Mutex<RustConnection>,
    root: u32,
    screen_w: u32,
    screen_h: u32,
    saved_drag_pos: Mutex<Option<(i16, i16)>>,
}

impl X11Backend {
    pub fn try_init() -> Result<Self, PlatformError> {
        if std::env::var("DISPLAY").is_err() {
            return Err(PlatformError::Unavailable("DISPLAY ortam değişkeni yok".into()));
        }

        let (conn, screen_num) = x11rb::connect(None)
            .map_err(|e| PlatformError::Unavailable(format!("X11 bağlantısı kurulamadı: {}", e)))?;

        let screen = conn
            .setup()
            .roots
            .get(screen_num)
            .ok_or_else(|| PlatformError::Unavailable("X11 ekran bilgisi bulunamadı".into()))?;

        Ok(Self {
            root: screen.root,
            screen_w: screen.width_in_pixels as u32,
            screen_h: screen.height_in_pixels as u32,
            conn: Mutex::new(conn),
            saved_drag_pos: Mutex::new(None),
        })
    }
}

impl InputBackend for X11Backend {
    fn status(&self) -> BackendStatus {
        BackendStatus {
            os: "linux".into(),
            session: "X11".into(),
            driver: "XTest".into(),
            ready: true,
            message: "Hazır".into(),
        }
    }

    fn get_screen_size(&self) -> (u32, u32) {
        (self.screen_w, self.screen_h)
    }

    fn get_cursor_pos(&self) -> Result<(i32, i32), PlatformError> {
        let conn = self.conn.lock().map_err(|_| PlatformError::Io("X11 kilit hatası".into()))?;
        let reply = conn
            .query_pointer(self.root)
            .map_err(|e| PlatformError::Io(e.to_string()))?
            .reply()
            .map_err(|e| PlatformError::Io(e.to_string()))?;

        Ok((reply.root_x as i32, reply.root_y as i32))
    }

    fn inject_move(&self, x: i32, y: i32) -> Result<(), PlatformError> {
        let conn = self.conn.lock().map_err(|_| PlatformError::Io("X11 kilit hatası".into()))?;
        conn.xtest_fake_input(
            MOTION_NOTIFY_EVENT,
            0,
            x11rb::CURRENT_TIME,
            self.root,
            x as i16,
            y as i16,
            0,
        )
        .map_err(|e| PlatformError::Io(e.to_string()))?;
        conn.flush().map_err(|e| PlatformError::Io(e.to_string()))?;
        Ok(())
    }

    fn inject_click(&self, button: u8, pressed: bool) -> Result<(), PlatformError> {
        let conn = self.conn.lock().map_err(|_| PlatformError::Io("X11 kilit hatası".into()))?;
        let event_type = if pressed { BUTTON_PRESS_EVENT } else { BUTTON_RELEASE_EVENT };
        let x11_btn = match button {
            1 => 1,
            2 => 2,
            3 => 3,
            _ => return Ok(()),
        };
        conn.xtest_fake_input(event_type, x11_btn, x11rb::CURRENT_TIME, self.root, 0, 0, 0)
            .map_err(|e| PlatformError::Io(e.to_string()))?;
        conn.flush().map_err(|e| PlatformError::Io(e.to_string()))?;
        Ok(())
    }

    fn begin_drag_save(&self) {
        if let Ok(mut slot) = self.saved_drag_pos.lock() {
            if slot.is_none() {
                if let Ok(conn) = self.conn.lock() {
                    *slot = conn
                        .query_pointer(self.root)
                        .ok()
                        .and_then(|c| c.reply().ok())
                        .map(|r| (r.root_x, r.root_y));
                }
            }
        }
    }

    fn end_drag_restore(&self) {
        if let Ok(mut slot) = self.saved_drag_pos.lock() {
            if let Some((ox, oy)) = slot.take() {
                if let Ok(conn) = self.conn.lock() {
                    let _ = conn.xtest_fake_input(
                        MOTION_NOTIFY_EVENT,
                        0,
                        x11rb::CURRENT_TIME,
                        self.root,
                        ox,
                        oy,
                        0,
                    );
                    let _ = conn.flush();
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
        let x11_btn = match button {
            1 => 1,
            2 => 2,
            3 => 3,
            _ => return Ok(()),
        };
        let conn = self.conn.lock().map_err(|_| PlatformError::Io("X11 kilit hatası".into()))?;
        let orig = if restore_after {
            conn.query_pointer(self.root)
                .ok()
                .and_then(|c| c.reply().ok())
                .map(|r| (r.root_x, r.root_y))
        } else {
            None
        };

        let _ = conn.xtest_fake_input(
            MOTION_NOTIFY_EVENT,
            0,
            x11rb::CURRENT_TIME,
            self.root,
            x as i16,
            y as i16,
            0,
        );
        let event_type = if pressed { BUTTON_PRESS_EVENT } else { BUTTON_RELEASE_EVENT };
        conn.xtest_fake_input(event_type, x11_btn, x11rb::CURRENT_TIME, self.root, 0, 0, 0)
            .map_err(|e| PlatformError::Io(e.to_string()))?;

        if let Some((ox, oy)) = orig {
            let _ = conn.xtest_fake_input(
                MOTION_NOTIFY_EVENT,
                0,
                x11rb::CURRENT_TIME,
                self.root,
                ox,
                oy,
                0,
            );
        }
        conn.flush().map_err(|e| PlatformError::Io(e.to_string()))?;
        Ok(())
    }

    fn inject_key(&self, keycode: u32, pressed: bool) -> Result<(), PlatformError> {
        let x11_keycode = keycode.saturating_add(8).min(255) as u8;
        let conn = self.conn.lock().map_err(|_| PlatformError::Io("X11 kilit hatası".into()))?;
        let event_type = if pressed { KEY_PRESS_EVENT } else { KEY_RELEASE_EVENT };
        conn.xtest_fake_input(event_type, x11_keycode, x11rb::CURRENT_TIME, self.root, 0, 0, 0)
            .map_err(|e| PlatformError::Io(e.to_string()))?;
        conn.flush().map_err(|e| PlatformError::Io(e.to_string()))?;
        Ok(())
    }
}

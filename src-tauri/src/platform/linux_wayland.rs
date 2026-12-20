use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};

use evdev::uinput::VirtualDevice;
use evdev::{AttributeSet, Device, EventSummary, EventType, InputEvent, KeyCode, RelativeAxisCode};
use x11rb::connection::Connection;

use crate::platform::{BackendStatus, InputBackend, PlatformError};

const VIRTUAL_DEVICE_NAME: &str = "DesksTogether Virtual Pointer";

pub struct WaylandBackend {
    uinput_ready: bool,
    reader_ready: Arc<AtomicBool>,
    screen_w: u32,
    screen_h: u32,
    cursor_x: Arc<AtomicI32>,
    cursor_y: Arc<AtomicI32>,
    delta_x: Arc<AtomicI32>,
    delta_y: Arc<AtomicI32>,
    virtual_x: Arc<AtomicI32>,
    virtual_y: Arc<AtomicI32>,
    virtual_device: Mutex<Option<VirtualDevice>>,
}

impl WaylandBackend {
    pub fn try_init() -> Result<Self, PlatformError> {
        if !Path::new("/dev/uinput").exists() {
            return Err(PlatformError::Unavailable("/dev/uinput bulunamadı".into()));
        }

        let (screen_w, screen_h) = detect_screen_size();
        let center_x = (screen_w as i32) / 2;
        let center_y = (screen_h as i32) / 2;

        let cursor_x = Arc::new(AtomicI32::new(center_x));
        let cursor_y = Arc::new(AtomicI32::new(center_y));
        let delta_x = Arc::new(AtomicI32::new(0));
        let delta_y = Arc::new(AtomicI32::new(0));
        let virtual_x = Arc::new(AtomicI32::new(center_x));
        let virtual_y = Arc::new(AtomicI32::new(center_y));
        let reader_ready = Arc::new(AtomicBool::new(false));

        let (virtual_device, uinput_ready) = match create_virtual_pointer() {
            Ok(dev) => {
                log::info!("Wayland uinput sanal işaretçisi oluşturuldu.");
                (Some(dev), true)
            }
            Err(err) => {
                log::warn!("Wayland uinput açılamadı (izin eksik olabilir): {}", err);
                (None, false)
            }
        };

        spawn_evdev_mouse_readers(
            screen_w as i32,
            screen_h as i32,
            Arc::clone(&cursor_x),
            Arc::clone(&cursor_y),
            Arc::clone(&delta_x),
            Arc::clone(&delta_y),
            Arc::clone(&reader_ready),
        );

        Ok(Self {
            uinput_ready,
            reader_ready,
            screen_w,
            screen_h,
            cursor_x,
            cursor_y,
            delta_x,
            delta_y,
            virtual_x,
            virtual_y,
            virtual_device: Mutex::new(virtual_device),
        })
    }
}

fn detect_screen_size() -> (u32, u32) {
    if std::env::var("DISPLAY").is_ok() {
        if let Ok((conn, screen_num)) = x11rb::connect(None) {
            if let Some(screen) = conn.setup().roots.get(screen_num) {
                let w = screen.width_in_pixels as u32;
                let h = screen.height_in_pixels as u32;
                if w > 0 && h > 0 {
                    return (w, h);
                }
            }
        }
    }
    (1920, 1080)
}

fn create_virtual_pointer() -> Result<VirtualDevice, String> {
    let mut rel_axes = AttributeSet::<RelativeAxisCode>::new();
    rel_axes.insert(RelativeAxisCode::REL_X);
    rel_axes.insert(RelativeAxisCode::REL_Y);

    let mut keys = AttributeSet::<KeyCode>::new();
    keys.insert(KeyCode::BTN_LEFT);
    keys.insert(KeyCode::BTN_RIGHT);
    keys.insert(KeyCode::BTN_MIDDLE);
    for code in 1u16..=248 {
        keys.insert(KeyCode::new(code));
    }

    let builder = VirtualDevice::builder().map_err(|e| e.to_string())?;
    let builder = builder.name(VIRTUAL_DEVICE_NAME);
    let builder = builder
        .with_relative_axes(&rel_axes)
        .map_err(|e| e.to_string())?;
    let builder = builder.with_keys(&keys).map_err(|e| e.to_string())?;
    builder.build().map_err(|e| e.to_string())
}

fn emit_rel_stepped(dev: &mut VirtualDevice, mut dx: i32, mut dy: i32) -> Result<(), PlatformError> {
    // Emit bounded steps so Wayland/libinput pointer acceleration does not distort or drop jumps.
    const MAX_STEP: i32 = 32;
    let mut steps = 0usize;
    while (dx != 0 || dy != 0) && steps < 256 {
        let sx = dx.clamp(-MAX_STEP, MAX_STEP);
        let sy = dy.clamp(-MAX_STEP, MAX_STEP);
        dx -= sx;
        dy -= sy;
        let evs = [
            InputEvent::new(EventType::RELATIVE.0, RelativeAxisCode::REL_X.0, sx),
            InputEvent::new(EventType::RELATIVE.0, RelativeAxisCode::REL_Y.0, sy),
        ];
        dev.emit(&evs)
            .map_err(|e| PlatformError::Io(e.to_string()))?;
        steps += 1;
    }
    Ok(())
}

fn spawn_evdev_mouse_readers(
    max_w: i32,
    max_h: i32,
    cursor_x: Arc<AtomicI32>,
    cursor_y: Arc<AtomicI32>,
    delta_x: Arc<AtomicI32>,
    delta_y: Arc<AtomicI32>,
    reader_ready: Arc<AtomicBool>,
) {
    let entries = match fs::read_dir("/dev/input") {
        Ok(e) => e,
        Err(err) => {
            log::warn!("/dev/input okunamadı: {}", err);
            return;
        }
    };

    let mut count = 0usize;
    for entry in entries.flatten() {
        let path = entry.path();
        let file_name = match path.file_name().and_then(|n| n.to_str()) {
            Some(n) => n,
            None => continue,
        };
        if !file_name.starts_with("event") {
            continue;
        }

        let mut device = match Device::open(&path) {
            Ok(d) => d,
            Err(_) => continue,
        };

        if let Some(name) = device.name() {
            let lower = name.to_lowercase();
            if lower.contains("deskstogether") || lower.contains("virtual pointer") {
                continue;
            }
        }

        let is_mouse = device
            .supported_relative_axes()
            .map(|axes| {
                axes.contains(RelativeAxisCode::REL_X) && axes.contains(RelativeAxisCode::REL_Y)
            })
            .unwrap_or(false);

        if !is_mouse {
            continue;
        }

        count += 1;
        reader_ready.store(true, Ordering::Relaxed);
        let cx = Arc::clone(&cursor_x);
        let cy = Arc::clone(&cursor_y);
        let rx = Arc::clone(&delta_x);
        let ry = Arc::clone(&delta_y);
        let dev_path = path.display().to_string();

        std::thread::spawn(move || {
            log::info!("Wayland evdev fare dinleyicisi başlatıldı: {}", dev_path);
            loop {
                match device.fetch_events() {
                    Ok(events) => {
                        for event in events {
                            if let EventSummary::RelativeAxis(_, code, value) = event.destructure()
                            {
                                if code == RelativeAxisCode::REL_X {
                                    rx.fetch_add(value, Ordering::Relaxed);
                                    let prev = cx.load(Ordering::Relaxed);
                                    let next = (prev + value).clamp(0, (max_w - 1).max(0));
                                    cx.store(next, Ordering::Relaxed);
                                } else if code == RelativeAxisCode::REL_Y {
                                    ry.fetch_add(value, Ordering::Relaxed);
                                    let prev = cy.load(Ordering::Relaxed);
                                    let next = (prev + value).clamp(0, (max_h - 1).max(0));
                                    cy.store(next, Ordering::Relaxed);
                                }
                            }
                        }
                    }
                    Err(err) => {
                        log::warn!("evdev okuma sonlandı ({}): {}", dev_path, err);
                        break;
                    }
                }
            }
        });
    }

    if count == 0 {
        log::warn!("Wayland evdev: okunabilir fiziksel fare aygıtı bulunamadı (input grubu gerekli olabilir).");
    } else {
        log::info!("Wayland evdev: {} fare aygıtı izleniyor.", count);
    }
}

impl InputBackend for WaylandBackend {
    fn status(&self) -> BackendStatus {
        let reader_ok = self.reader_ready.load(Ordering::Relaxed);
        let ready = self.uinput_ready && reader_ok;

        let message = match (self.uinput_ready, reader_ok) {
            (true, true) => "Hazır".into(),
            (true, false) => "uinput hazır; fare okumak için 'input' grubu gerekli".into(),
            (false, true) => "Fare okuma hazır; yazma için /dev/uinput kuralı gerekli".into(),
            (false, false) => "input grubu ve /dev/uinput kuralı gerekli".into(),
        };

        BackendStatus {
            os: "linux".into(),
            session: "Wayland".into(),
            driver: if ready {
                "evdev/uinput".into()
            } else {
                "evdev/uinput (izin gerekli)".into()
            },
            ready,
            message,
        }
    }

    fn get_screen_size(&self) -> (u32, u32) {
        (self.screen_w, self.screen_h)
    }

    fn get_cursor_pos(&self) -> Result<(i32, i32), PlatformError> {
        if !self.reader_ready.load(Ordering::Relaxed) {
            return Err(PlatformError::PermissionDenied(
                "Okunabilir /dev/input/event* fare aygıtı yok (input grubu gerekli)".into(),
            ));
        }
        Ok((
            self.cursor_x.load(Ordering::Relaxed),
            self.cursor_y.load(Ordering::Relaxed),
        ))
    }

    fn take_delta(&self) -> Option<(i32, i32)> {
        if !self.reader_ready.load(Ordering::Relaxed) {
            return None;
        }
        let dx = self.delta_x.swap(0, Ordering::Relaxed);
        let dy = self.delta_y.swap(0, Ordering::Relaxed);
        Some((dx, dy))
    }

    fn warp_cursor(&self, x: i32, y: i32) -> Result<(), PlatformError> {
        let tx = x.clamp(0, (self.screen_w as i32 - 1).max(0));
        let ty = y.clamp(0, (self.screen_h as i32 - 1).max(0));
        self.cursor_x.store(tx, Ordering::Relaxed);
        self.cursor_y.store(ty, Ordering::Relaxed);
        Ok(())
    }

    fn inject_move(&self, x: i32, y: i32) -> Result<(), PlatformError> {
        if !self.uinput_ready {
            return Err(PlatformError::PermissionDenied(
                "/dev/uinput yazılabilir değil".into(),
            ));
        }

        let target_x = x.clamp(0, (self.screen_w as i32 - 1).max(0));
        let target_y = y.clamp(0, (self.screen_h as i32 - 1).max(0));

        let mut guard = self
            .virtual_device
            .lock()
            .map_err(|_| PlatformError::Io("uinput kilidi alınamadı".into()))?;
        let dev = guard
            .as_mut()
            .ok_or_else(|| PlatformError::Unavailable("uinput aygıtı aktif değil".into()))?;

        // Track delta from last injected position instead of giant -8192 reset spikes.
        let prev_x = self.virtual_x.swap(target_x, Ordering::Relaxed);
        let prev_y = self.virtual_y.swap(target_y, Ordering::Relaxed);
        let dx = target_x - prev_x;
        let dy = target_y - prev_y;

        if dx == 0 && dy == 0 {
            return Ok(());
        }

        emit_rel_stepped(dev, dx, dy)
    }

    fn inject_click(&self, button: u8, pressed: bool) -> Result<(), PlatformError> {
        if !self.uinput_ready {
            return Err(PlatformError::PermissionDenied(
                "/dev/uinput yazılabilir değil".into(),
            ));
        }

        let key = match button {
            1 => KeyCode::BTN_LEFT,
            2 => KeyCode::BTN_MIDDLE,
            3 => KeyCode::BTN_RIGHT,
            _ => return Ok(()),
        };

        let mut guard = self
            .virtual_device
            .lock()
            .map_err(|_| PlatformError::Io("uinput kilidi alınamadı".into()))?;
        let dev = guard
            .as_mut()
            .ok_or_else(|| PlatformError::Unavailable("uinput aygıtı aktif değil".into()))?;

        let event = InputEvent::new(EventType::KEY.0, key.0, if pressed { 1 } else { 0 });
        dev.emit(&[event])
            .map_err(|e| PlatformError::Io(e.to_string()))
    }

    fn inject_key(&self, keycode: u32, pressed: bool) -> Result<(), PlatformError> {
        if !self.uinput_ready {
            return Err(PlatformError::PermissionDenied(
                "/dev/uinput yazılabilir değil".into(),
            ));
        }
        if keycode == 0 || keycode > 248 {
            return Ok(());
        }

        let mut guard = self
            .virtual_device
            .lock()
            .map_err(|_| PlatformError::Io("uinput kilidi alınamadı".into()))?;
        let dev = guard
            .as_mut()
            .ok_or_else(|| PlatformError::Unavailable("uinput aygıtı aktif değil".into()))?;

        let event = InputEvent::new(EventType::KEY.0, keycode as u16, if pressed { 1 } else { 0 });
        dev.emit(&[event])
            .map_err(|e| PlatformError::Io(e.to_string()))
    }
}

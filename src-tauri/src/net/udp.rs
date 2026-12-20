use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};
use tokio::net::UdpSocket;
use tokio::sync::RwLock;

use crate::net::edge_router::{denormalize_coords, entry_coords, ScreenEdge, SharedRemoteSession};
use crate::net::protocol::{
    CursorPacket, PointerEvent, RemoteCursorPayload, ScreenNodeDto, PROTOCOL_VERSION,
};
use crate::platform::InputBackend;

static SEQ_COUNTER: AtomicU64 = AtomicU64::new(1);

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

async fn with_overlay_clickthrough<F>(
    app: &AppHandle,
    remote_session: &SharedRemoteSession,
    inject_guard_ms: &Arc<AtomicU64>,
    hold_open: bool,
    f: F,
) where
    F: FnOnce(),
{
    let is_capturing = remote_session.read().await.is_some();
    if is_capturing {
        inject_guard_ms.store(now_ms() + 120, Ordering::Relaxed);
        if let Some(ov) = app.get_webview_window("overlay") {
            let _ = ov.set_ignore_cursor_events(true);
        }
        tokio::time::sleep(Duration::from_millis(6)).await;
    }

    f();

    if is_capturing && !hold_open {
        tokio::time::sleep(Duration::from_millis(6)).await;
        if remote_session.read().await.is_some() {
            if let Some(ov) = app.get_webview_window("overlay") {
                let _ = ov.set_ignore_cursor_events(false);
            }
        }
    }
}

pub async fn start_udp_listener(
    app: AppHandle,
    backend: Arc<dyn InputBackend>,
    port: u16,
    active_flag: Arc<AtomicBool>,
    known_peers: Arc<RwLock<HashMap<String, String>>>,
    topology: Arc<RwLock<Vec<ScreenNodeDto>>>,
    remote_session: SharedRemoteSession,
    screen_w: Arc<AtomicU32>,
    screen_h: Arc<AtomicU32>,
    inject_guard_ms: Arc<AtomicU64>,
) -> Result<(), String> {
    let bind_addr = format!("0.0.0.0:{}", port);
    let socket = UdpSocket::bind(&bind_addr)
        .await
        .map_err(|e| format!("UDP bind hatası ({}): {}", bind_addr, e))?;

    tokio::spawn(async move {
        let mut buf = [0u8; 2048];
        let mut last_peer_norm: HashMap<String, (f32, f32)> = HashMap::new();
        let mut active_drag_peer: Option<(String, HashSet<u8>)> = None;
        let mut held_keys_by_peer: HashMap<String, HashSet<u32>> = HashMap::new();

        while active_flag.load(Ordering::Relaxed) {
            match tokio::time::timeout(Duration::from_millis(250), socket.recv_from(&mut buf)).await {
                Ok(Ok((len, _peer))) => {
                    if let Ok(packet) = bincode::deserialize::<CursorPacket>(&buf[..len]) {
                        if packet.version != PROTOCOL_VERSION {
                            continue;
                        }
                        let cur_w = screen_w.load(Ordering::Relaxed).max(1);
                        let cur_h = screen_h.load(Ordering::Relaxed).max(1);
                        let norm_id = packet.node_id.trim().to_lowercase();

                        match packet.event {
                            PointerEvent::Move { x, y } => {
                                let nx = (x / cur_w as f32).clamp(0.0, 1.0);
                                let ny = (y / cur_h as f32).clamp(0.0, 1.0);
                                last_peer_norm.insert(norm_id.clone(), (nx, ny));
                                let payload = RemoteCursorPayload {
                                    node_id: norm_id,
                                    name: packet.display_name,
                                    color: packet.color,
                                    x,
                                    y,
                                    nx: Some(nx),
                                    ny: Some(ny),
                                };
                                let _ = app.emit_to("overlay", "remote-cursor", payload);
                            }
                            PointerEvent::Enter { edge, ratio } => {
                                if let Some(ov) = app.get_webview_window("overlay") {
                                    let _ = ov.set_always_on_top(false);
                                    let _ = ov.set_always_on_top(true);
                                }
                                if let Some(e) = ScreenEdge::from_u8(edge) {
                                    let (x, y) = entry_coords(e, ratio, cur_w, cur_h);
                                    let nx = (x as f32 / (cur_w - 1).max(1) as f32).clamp(0.0, 1.0);
                                    let ny = (y as f32 / (cur_h - 1).max(1) as f32).clamp(0.0, 1.0);
                                    last_peer_norm.insert(norm_id.clone(), (nx, ny));
                                    let payload = RemoteCursorPayload {
                                        node_id: norm_id,
                                        name: packet.display_name,
                                        color: packet.color,
                                        x: x as f32,
                                        y: y as f32,
                                        nx: Some(nx),
                                        ny: Some(ny),
                                    };
                                    let _ = app.emit_to("overlay", "remote-cursor", payload);
                                }
                            }
                            PointerEvent::MoveNormalized { nx, ny } => {
                                let cnx = nx.clamp(0.0, 1.0);
                                let cny = ny.clamp(0.0, 1.0);
                                let (x, y) = denormalize_coords(cnx, cny, cur_w, cur_h);
                                last_peer_norm.insert(norm_id.clone(), (cnx, cny));

                                if let Some((ref drag_id, ref btns)) = active_drag_peer {
                                    if drag_id == &norm_id && !btns.is_empty() {
                                        with_overlay_clickthrough(
                                            &app,
                                            &remote_session,
                                            &inject_guard_ms,
                                            true,
                                            || {
                                                let _ = backend.inject_move(x, y);
                                            },
                                        )
                                        .await;
                                    }
                                }

                                let payload = RemoteCursorPayload {
                                    node_id: norm_id,
                                    name: packet.display_name,
                                    color: packet.color,
                                    x: x as f32,
                                    y: y as f32,
                                    nx: Some(cnx),
                                    ny: Some(cny),
                                };
                                let _ = app.emit_to("overlay", "remote-cursor", payload);
                            }
                            PointerEvent::Leave => {
                                if let Some((ref drag_id, ref btns)) = active_drag_peer {
                                    if drag_id == &norm_id {
                                        for &b in btns {
                                            let _ = backend.inject_click(b, false);
                                        }
                                        backend.end_drag_restore();
                                        active_drag_peer = None;
                                        if remote_session.read().await.is_some() {
                                            if let Some(ov) = app.get_webview_window("overlay") {
                                                let _ = ov.set_ignore_cursor_events(false);
                                            }
                                        }
                                    }
                                }
                                if let Some(keys) = held_keys_by_peer.remove(&norm_id) {
                                    for kc in keys {
                                        let _ = backend.inject_key(kc, false);
                                    }
                                }
                                last_peer_norm.remove(&norm_id);
                                let _ = app.emit_to(
                                    "overlay",
                                    "remote-cursor-clear",
                                    Some(norm_id),
                                );
                            }
                            PointerEvent::ButtonDown { button } => {
                                if !(1..=3).contains(&button) {
                                    continue;
                                }
                                backend.begin_drag_save();
                                let entry = active_drag_peer
                                    .get_or_insert_with(|| (norm_id.clone(), HashSet::new()));
                                entry.0 = norm_id.clone();
                                entry.1.insert(button);

                                let maybe_norm = last_peer_norm.get(&norm_id).copied();
                                // Keep overlay click-through while button is held down (supports click + drag!)
                                with_overlay_clickthrough(
                                    &app,
                                    &remote_session,
                                    &inject_guard_ms,
                                    true,
                                    || {
                                        if let Some((cnx, cny)) = maybe_norm {
                                            let (px, py) = denormalize_coords(cnx, cny, cur_w, cur_h);
                                            let _ = backend.click_at(px, py, button, true, false);
                                        } else {
                                            let _ = backend.inject_click(button, true);
                                        }
                                    },
                                )
                                .await;
                            }
                            PointerEvent::ButtonUp { button } => {
                                if !(1..=3).contains(&button) {
                                    continue;
                                }
                                let maybe_norm = last_peer_norm.get(&norm_id).copied();
                                let should_restore =
                                    if let Some((ref drag_id, ref mut btns)) = active_drag_peer {
                                        if drag_id == &norm_id {
                                            btns.remove(&button);
                                            btns.is_empty()
                                        } else {
                                            false
                                        }
                                    } else {
                                        true
                                    };

                                with_overlay_clickthrough(
                                    &app,
                                    &remote_session,
                                    &inject_guard_ms,
                                    !should_restore,
                                    || {
                                        if let Some((cnx, cny)) = maybe_norm {
                                            let (px, py) = denormalize_coords(cnx, cny, cur_w, cur_h);
                                            let _ = backend.click_at(px, py, button, false, false);
                                        } else {
                                            let _ = backend.inject_click(button, false);
                                        }
                                    },
                                )
                                .await;

                                if should_restore {
                                    active_drag_peer = None;
                                    backend.end_drag_restore();
                                }
                            }
                            PointerEvent::KeyPress { keycode } => {
                                held_keys_by_peer
                                    .entry(norm_id.clone())
                                    .or_default()
                                    .insert(keycode);
                                let _ = backend.inject_key(keycode, true);
                                if keycode == 125 || keycode == 126 {
                                    if let Some(ov) = app.get_webview_window("overlay") {
                                        let _ = ov.set_always_on_top(false);
                                        let _ = ov.set_always_on_top(true);
                                    }
                                }
                            }
                            PointerEvent::KeyRelease { keycode } => {
                                if let Some(keys) = held_keys_by_peer.get_mut(&norm_id) {
                                    keys.remove(&keycode);
                                    if keys.is_empty() {
                                        held_keys_by_peer.remove(&norm_id);
                                    }
                                }
                                let _ = backend.inject_key(keycode, false);
                                if keycode == 125 || keycode == 126 {
                                    if let Some(ov) = app.get_webview_window("overlay") {
                                        let _ = ov.set_always_on_top(false);
                                        let _ = ov.set_always_on_top(true);
                                    }
                                }
                            }
                            PointerEvent::Heartbeat => {}
                            PointerEvent::Goodbye => {
                                if let Some((ref drag_id, ref btns)) = active_drag_peer {
                                    if drag_id == &norm_id {
                                        for &b in btns {
                                            let _ = backend.inject_click(b, false);
                                        }
                                        backend.end_drag_restore();
                                        active_drag_peer = None;
                                    }
                                }
                                if let Some(keys) = held_keys_by_peer.remove(&norm_id) {
                                    for kc in keys {
                                        let _ = backend.inject_key(kc, false);
                                    }
                                }
                                last_peer_norm.remove(&norm_id);
                                known_peers
                                    .write()
                                    .await
                                    .retain(|k, _| !k.eq_ignore_ascii_case(&norm_id));
                                topology
                                    .write()
                                    .await
                                    .retain(|n| n.is_self || !n.id.eq_ignore_ascii_case(&norm_id));
                                let _ = app.emit("peer-removed", packet.node_id.clone());
                                let _ = app.emit_to(
                                    "overlay",
                                    "remote-cursor-clear",
                                    Some(norm_id),
                                );
                            }
                            _ => {}
                        }
                    }
                }
                Ok(Err(err)) => log::warn!("UDP okuma hatası: {}", err),
                Err(_) => continue,
            }
        }

        for (_, keys) in held_keys_by_peer.drain() {
            for kc in keys {
                let _ = backend.inject_key(kc, false);
            }
        }
        if let Some((_, btns)) = active_drag_peer.take() {
            for b in btns {
                let _ = backend.inject_click(b, false);
            }
            backend.end_drag_restore();
        }
    });

    Ok(())
}

pub async fn send_cursor_packet(target_addr: &str, packet: &CursorPacket) -> Result<(), String> {
    let socket = UdpSocket::bind("0.0.0.0:0")
        .await
        .map_err(|e| format!("UDP soket açılamadı: {}", e))?;

    let bytes = bincode::serialize(packet)
        .map_err(|e| format!("Serileştirme hatası: {}", e))?;

    socket
        .send_to(&bytes, target_addr)
        .await
        .map_err(|e| format!("Gönderim hatası ({}): {}", target_addr, e))?;

    Ok(())
}

pub async fn spawn_cursor_stream(
    target_addr: String,
    node_id: String,
    display_name: String,
    color: String,
    backend: Arc<dyn InputBackend>,
    running_flag: Arc<AtomicBool>,
) -> Result<(), String> {
    let socket = UdpSocket::bind("0.0.0.0:0")
        .await
        .map_err(|e| format!("UDP akış soketi açılamadı: {}", e))?;

    running_flag.store(true, Ordering::Relaxed);
    tokio::spawn(async move {
        let mut last_pos: Option<(i32, i32)> = None;
        let mut interval = tokio::time::interval(Duration::from_millis(16));

        while running_flag.load(Ordering::Relaxed) {
            interval.tick().await;

            if let Ok((cx, cy)) = backend.get_cursor_pos() {
                if last_pos == Some((cx, cy)) {
                    continue;
                }
                last_pos = Some((cx, cy));

                let packet = CursorPacket {
                    version: PROTOCOL_VERSION,
                    node_id: node_id.clone(),
                    display_name: display_name.clone(),
                    color: color.clone(),
                    seq: next_seq(),
                    event: PointerEvent::Move {
                        x: cx as f32,
                        y: cy as f32,
                    },
                };
                if let Ok(bytes) = bincode::serialize(&packet) {
                    let _ = socket.send_to(&bytes, &target_addr).await;
                }
            }
        }
    });

    Ok(())
}

pub fn next_seq() -> u64 {
    SEQ_COUNTER.fetch_add(1, Ordering::Relaxed)
}

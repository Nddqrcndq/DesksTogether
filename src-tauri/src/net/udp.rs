use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::net::UdpSocket;
use tokio::sync::RwLock;

use crate::net::edge_router::{denormalize_coords, entry_coords, ScreenEdge};
use crate::net::protocol::{CursorPacket, PointerEvent, RemoteCursorPayload, PROTOCOL_VERSION};
use crate::platform::InputBackend;

static SEQ_COUNTER: AtomicU64 = AtomicU64::new(1);

pub async fn start_udp_listener(
    app: AppHandle,
    backend: Arc<dyn InputBackend>,
    port: u16,
    active_flag: Arc<AtomicBool>,
    known_peers: Arc<RwLock<HashMap<String, String>>>,
    screen_w: Arc<AtomicU32>,
    screen_h: Arc<AtomicU32>,
) -> Result<(), String> {
    let bind_addr = format!("0.0.0.0:{}", port);
    let socket = UdpSocket::bind(&bind_addr)
        .await
        .map_err(|e| format!("UDP bind hatası ({}): {}", bind_addr, e))?;

    tokio::spawn(async move {
        let mut buf = [0u8; 2048];
        let mut last_peer_norm: HashMap<String, (f32, f32)> = HashMap::new();

        while active_flag.load(Ordering::Relaxed) {
            match tokio::time::timeout(Duration::from_millis(250), socket.recv_from(&mut buf)).await {
                Ok(Ok((len, _peer))) => {
                    if let Ok(packet) = bincode::deserialize::<CursorPacket>(&buf[..len]) {
                        if packet.version != PROTOCOL_VERSION {
                            continue;
                        }
                        let cur_w = screen_w.load(Ordering::Relaxed).max(1);
                        let cur_h = screen_h.load(Ordering::Relaxed).max(1);

                        match packet.event {
                            PointerEvent::Move { x, y } => {
                                eprintln!("[UDP RX] Ping {} ({:.0}, {:.0})", packet.display_name, x, y);
                                let nx = (x / cur_w as f32).clamp(0.0, 1.0);
                                let ny = (y / cur_h as f32).clamp(0.0, 1.0);
                                last_peer_norm.insert(packet.node_id.clone(), (nx, ny));
                                let payload = RemoteCursorPayload {
                                    node_id: packet.node_id,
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
                                if let Some(e) = ScreenEdge::from_u8(edge) {
                                    let (x, y) = entry_coords(e, ratio, cur_w, cur_h);
                                    let nx = (x as f32 / (cur_w - 1).max(1) as f32).clamp(0.0, 1.0);
                                    let ny = (y as f32 / (cur_h - 1).max(1) as f32).clamp(0.0, 1.0);
                                    eprintln!("[UDP RX] Enter {} at norm ({:.2}, {:.2}) / px ({}, {})", packet.display_name, nx, ny, x, y);
                                    last_peer_norm.insert(packet.node_id.clone(), (nx, ny));
                                    let payload = RemoteCursorPayload {
                                        node_id: packet.node_id,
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
                                last_peer_norm.insert(packet.node_id.clone(), (cnx, cny));
                                let payload = RemoteCursorPayload {
                                    node_id: packet.node_id,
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
                                eprintln!("[UDP RX] Leave {}", packet.display_name);
                                last_peer_norm.remove(&packet.node_id);
                                let _ = app.emit_to(
                                    "overlay",
                                    "remote-cursor-clear",
                                    Some(packet.node_id),
                                );
                            }
                            PointerEvent::ButtonDown { button } => {
                                if let Some(&(cnx, cny)) = last_peer_norm.get(&packet.node_id) {
                                    let (px, py) = denormalize_coords(cnx, cny, cur_w, cur_h);
                                    let _ = backend.click_at(px, py, button, true);
                                } else {
                                    let _ = backend.inject_click(button, true);
                                }
                            }
                            PointerEvent::ButtonUp { button } => {
                                if let Some(&(cnx, cny)) = last_peer_norm.get(&packet.node_id) {
                                    let (px, py) = denormalize_coords(cnx, cny, cur_w, cur_h);
                                    let _ = backend.click_at(px, py, button, false);
                                } else {
                                    let _ = backend.inject_click(button, false);
                                }
                            }
                            PointerEvent::Heartbeat => {
                                // Keep-alive received cleanly
                            }
                            PointerEvent::KeyPress { keycode } => {
                                let _ = backend.inject_key(keycode, true);
                            }
                            PointerEvent::KeyRelease { keycode } => {
                                let _ = backend.inject_key(keycode, false);
                            }
                            PointerEvent::Goodbye => {
                                eprintln!("[UDP RX] Goodbye from {}", packet.node_id);
                                last_peer_norm.remove(&packet.node_id);
                                known_peers.write().await.remove(&packet.node_id);
                                let _ = app.emit("peer-removed", packet.node_id.clone());
                                let _ = app.emit_to(
                                    "overlay",
                                    "remote-cursor-clear",
                                    Some(packet.node_id),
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

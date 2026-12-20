use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager};
use tokio::net::UdpSocket;
use tokio::sync::RwLock;

use crate::net::protocol::{
    CursorPacket, EdgeControlPayload, LocalDeviceInfo, PointerEvent, ScreenNodeDto,
    PROTOCOL_VERSION,
};
use crate::net::udp::next_seq;
use crate::platform::InputBackend;

pub const HOP_DEBOUNCE_MS: u64 = 220;
pub const HOME_COOLDOWN_MS: u64 = 550;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenEdge {
    Left = 0,
    Right = 1,
    Top = 2,
    Bottom = 3,
}

impl ScreenEdge {
    pub fn to_u8(self) -> u8 {
        self as u8
    }

    pub fn from_u8(val: u8) -> Option<Self> {
        match val {
            0 => Some(Self::Left),
            1 => Some(Self::Right),
            2 => Some(Self::Top),
            3 => Some(Self::Bottom),
            _ => None,
        }
    }

    pub fn opposite(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
            Self::Top => Self::Bottom,
            Self::Bottom => Self::Top,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ActiveRemoteSession {
    pub current_node_id: String,
    pub target_addr: String,
    pub target_name: String,
    pub entry_edge: ScreenEdge,
    pub target_w: u32,
    pub target_h: u32,
    pub nx: f32,
    pub ny: f32,
    pub entered_at: Instant,
    pub last_heartbeat_at: Instant,
    pub return_ratio: Option<f32>,
}

pub type SharedRemoteSession = Arc<RwLock<Option<ActiveRemoteSession>>>;

pub fn normalize_coords(x: i32, y: i32, width: u32, height: u32) -> (f32, f32) {
    let w = (width.max(1) - 1).max(1) as f32;
    let h = (height.max(1) - 1).max(1) as f32;
    ((x as f32 / w).clamp(0.0, 1.0), (y as f32 / h).clamp(0.0, 1.0))
}

pub fn denormalize_coords(nx: f32, ny: f32, width: u32, height: u32) -> (i32, i32) {
    let w = (width.max(1) - 1) as f32;
    let h = (height.max(1) - 1) as f32;
    (
        (nx.clamp(0.0, 1.0) * w).round() as i32,
        (ny.clamp(0.0, 1.0) * h).round() as i32,
    )
}

pub fn detect_edge(x: i32, y: i32, width: u32, height: u32, margin: i32) -> Option<(ScreenEdge, f32)> {
    let w = width.max(1) as i32;
    let h = height.max(1) as i32;
    if x <= margin {
        Some((ScreenEdge::Left, (y as f32 / h as f32).clamp(0.0, 1.0)))
    } else if x >= w - 1 - margin {
        Some((ScreenEdge::Right, (y as f32 / h as f32).clamp(0.0, 1.0)))
    } else if y <= margin {
        Some((ScreenEdge::Top, (x as f32 / w as f32).clamp(0.0, 1.0)))
    } else if y >= h - 1 - margin {
        Some((ScreenEdge::Bottom, (x as f32 / w as f32).clamp(0.0, 1.0)))
    } else {
        None
    }
}

pub fn entry_coords(edge: ScreenEdge, ratio: f32, target_w: u32, target_h: u32) -> (i32, i32) {
    let w = target_w.max(1) as i32;
    let h = target_h.max(1) as i32;
    let r = ratio.clamp(0.0, 1.0);
    let pad = 12;
    match edge {
        ScreenEdge::Left => (pad, (r * (h - 1) as f32).round() as i32),
        ScreenEdge::Right => ((w - 1 - pad).max(0), (r * (h - 1) as f32).round() as i32),
        ScreenEdge::Top => ((r * (w - 1) as f32).round() as i32, pad),
        ScreenEdge::Bottom => ((r * (w - 1) as f32).round() as i32, (h - 1 - pad).max(0)),
    }
}

pub fn return_coords(edge: ScreenEdge, ratio: f32, local_w: u32, local_h: u32) -> (i32, i32) {
    let w = local_w.max(1) as i32;
    let h = local_h.max(1) as i32;
    let r = ratio.clamp(0.0, 1.0);
    let inset = 42;
    match edge {
        ScreenEdge::Left => (inset.min(w - 1), (r * (h - 1) as f32).round() as i32),
        ScreenEdge::Right => ((w - 1 - inset).max(0), (r * (h - 1) as f32).round() as i32),
        ScreenEdge::Top => ((r * (w - 1) as f32).round() as i32, inset.min(h - 1)),
        ScreenEdge::Bottom => ((r * (w - 1) as f32).round() as i32, (h - 1 - inset).max(0)),
    }
}

/// Finds the adjacent online neighbor along `edge` where the cursor's `ratio`
/// actually falls inside the touching contact segment between the two cards,
/// and returns `(neighbor, mapped_target_ratio)`.
pub fn find_neighbor_contact<'a>(
    nodes: &'a [ScreenNodeDto],
    from_node_id: &str,
    edge: ScreenEdge,
    ratio: f32,
) -> Option<(&'a ScreenNodeDto, f32)> {
    let origin = nodes
        .iter()
        .find(|n| n.id.eq_ignore_ascii_case(from_node_id))?;
    let card_w = 200.0f32;
    let card_h = 120.0f32;
    let tol = 35.0f32;
    let r = ratio.clamp(0.0, 1.0);

    let world_y = origin.grid_y + r * card_h;
    let world_x = origin.grid_x + r * card_w;

    nodes
        .iter()
        .filter(|n| {
            !n.id.eq_ignore_ascii_case(&origin.id)
                && n.online
                && !n.ip.is_empty()
                && n.ip != "127.0.0.1"
        })
        .filter_map(|other| match edge {
            ScreenEdge::Right => {
                if (other.grid_x - (origin.grid_x + card_w)).abs() > tol {
                    return None;
                }
                let start = origin.grid_y.max(other.grid_y);
                let end = (origin.grid_y + card_h).min(other.grid_y + card_h);
                if end - start < 4.0 || world_y < start || world_y > end {
                    return None;
                }
                let target_r = ((world_y - other.grid_y) / card_h).clamp(0.0, 1.0);
                Some((other, target_r))
            }
            ScreenEdge::Left => {
                if ((other.grid_x + card_w) - origin.grid_x).abs() > tol {
                    return None;
                }
                let start = origin.grid_y.max(other.grid_y);
                let end = (origin.grid_y + card_h).min(other.grid_y + card_h);
                if end - start < 4.0 || world_y < start || world_y > end {
                    return None;
                }
                let target_r = ((world_y - other.grid_y) / card_h).clamp(0.0, 1.0);
                Some((other, target_r))
            }
            ScreenEdge::Bottom => {
                if (other.grid_y - (origin.grid_y + card_h)).abs() > tol {
                    return None;
                }
                let start = origin.grid_x.max(other.grid_x);
                let end = (origin.grid_x + card_w).min(other.grid_x + card_w);
                if end - start < 4.0 || world_x < start || world_x > end {
                    return None;
                }
                let target_r = ((world_x - other.grid_x) / card_w).clamp(0.0, 1.0);
                Some((other, target_r))
            }
            ScreenEdge::Top => {
                if ((other.grid_y + card_h) - origin.grid_y).abs() > tol {
                    return None;
                }
                let start = origin.grid_x.max(other.grid_x);
                let end = (origin.grid_x + card_w).min(other.grid_x + card_w);
                if end - start < 4.0 || world_x < start || world_x > end {
                    return None;
                }
                let target_r = ((world_x - other.grid_x) / card_w).clamp(0.0, 1.0);
                Some((other, target_r))
            }
        })
        .next()
}

pub fn set_local_cursor_hidden(app: &AppHandle, hidden: bool) {
    let _ = app.emit_to("overlay", "local-cursor-hidden", hidden);
    if let Some(overlay) = app.get_webview_window("overlay") {
        let _ = overlay.set_ignore_cursor_events(!hidden);
        if hidden {
            let _ = overlay.set_focus();
        }
    }
}

pub async fn send_event(
    target_addr: &str,
    local_info: &LocalDeviceInfo,
    event: PointerEvent,
) {
    let Ok(socket) = UdpSocket::bind("0.0.0.0:0").await else {
        return;
    };
    let packet = CursorPacket {
        version: PROTOCOL_VERSION,
        node_id: local_info.id.clone(),
        display_name: local_info.name.clone(),
        color: local_info.color.clone(),
        seq: next_seq(),
        event,
    };
    if let Ok(bytes) = bincode::serialize(&packet) {
        let _ = socket.send_to(&bytes, target_addr).await;
    }
}

pub async fn release_session(
    app: &AppHandle,
    backend: &Arc<dyn InputBackend>,
    local_info: &LocalDeviceInfo,
    session_store: &SharedRemoteSession,
    screen_w: &Arc<AtomicU32>,
    screen_h: &Arc<AtomicU32>,
) {
    let maybe_rem = session_store.write().await.take();
    if let Some(rem) = maybe_rem {
        let local_w = screen_w.load(Ordering::Relaxed).max(1);
        let local_h = screen_h.load(Ordering::Relaxed).max(1);
        let ratio = rem.return_ratio.unwrap_or_else(|| match rem.entry_edge {
            ScreenEdge::Left | ScreenEdge::Right => rem.ny.clamp(0.0, 1.0),
            ScreenEdge::Top | ScreenEdge::Bottom => rem.nx.clamp(0.0, 1.0),
        });
        let home_edge = rem.entry_edge.opposite();
        let (hx, hy) = return_coords(home_edge, ratio, local_w, local_h);

        set_local_cursor_hidden(app, false);
        let _ = backend.warp_cursor(hx, hy);
        send_event(&rem.target_addr, local_info, PointerEvent::Leave).await;

        let _ = app.emit(
            "edge-control-changed",
            EdgeControlPayload {
                active: false,
                target_name: None,
            },
        );
    } else {
        set_local_cursor_hidden(app, false);
    }
}

/// Steps remote pointer motion with seamless multi-hop crossing (e.g. A -> B -> C or C -> B -> A).
pub async fn step_remote_move(
    app: &AppHandle,
    topology: &Arc<RwLock<Vec<ScreenNodeDto>>>,
    known_peers: &Arc<RwLock<HashMap<String, String>>>,
    session_store: &SharedRemoteSession,
    local_info: &LocalDeviceInfo,
    remote_release_req: &Arc<AtomicBool>,
    udp_port: u16,
    dx: f32,
    dy: f32,
) {
    enum StepAction {
        None,
        Move { addr: String, nx: f32, ny: f32 },
        Hop { old_addr: String, new_addr: String, new_name: String, entry_edge: ScreenEdge, ratio: f32 },
        ReturnHome,
    }

    let action = {
        let mut guard = session_store.write().await;
        let Some(ref mut rem) = *guard else {
            return;
        };

        rem.nx += dx / rem.target_w.max(1) as f32;
        rem.ny += dy / rem.target_h.max(1) as f32;

        let can_cross = rem.entered_at.elapsed() > Duration::from_millis(HOP_DEBOUNCE_MS);
        let crossed_edge = if !can_cross {
            None
        } else if rem.nx < 0.0 {
            Some((ScreenEdge::Left, rem.ny.clamp(0.0, 1.0)))
        } else if rem.nx > 1.0 {
            Some((ScreenEdge::Right, rem.ny.clamp(0.0, 1.0)))
        } else if rem.ny < 0.0 {
            Some((ScreenEdge::Top, rem.nx.clamp(0.0, 1.0)))
        } else if rem.ny > 1.0 {
            Some((ScreenEdge::Bottom, rem.nx.clamp(0.0, 1.0)))
        } else {
            None
        };

        if let Some((edge, ratio)) = crossed_edge {
            let nodes = topology.read().await;
            let peers = known_peers.read().await;
            if let Some((next_node, mapped_ratio)) = find_neighbor_contact(&nodes, &rem.current_node_id, edge, ratio) {
                let peer_alive = next_node.is_self
                    || peers.keys().any(|k| k.eq_ignore_ascii_case(&next_node.id));
                if !peer_alive {
                    rem.nx = rem.nx.clamp(0.0, 1.0);
                    rem.ny = rem.ny.clamp(0.0, 1.0);
                    StepAction::Move {
                        addr: rem.target_addr.clone(),
                        nx: rem.nx,
                        ny: rem.ny,
                    }
                } else if next_node.is_self {
                    rem.return_ratio = Some(mapped_ratio);
                    StepAction::ReturnHome
                } else {
                    let old_addr = rem.target_addr.clone();
                    let entry_edge = edge.opposite();
                    let (sx, sy) = entry_coords(entry_edge, mapped_ratio, next_node.width, next_node.height);
                    let (nnx, nny) = normalize_coords(sx, sy, next_node.width, next_node.height);
                    let new_addr = format!("{}:{}", next_node.ip, udp_port);
                    let new_name = next_node.name.clone();

                    rem.current_node_id = next_node.id.clone();
                    rem.target_addr = new_addr.clone();
                    rem.target_name = new_name.clone();
                    rem.entry_edge = entry_edge;
                    rem.target_w = next_node.width.max(1);
                    rem.target_h = next_node.height.max(1);
                    rem.nx = nnx;
                    rem.ny = nny;
                    rem.entered_at = Instant::now();
                    rem.last_heartbeat_at = Instant::now();
                    rem.return_ratio = None;

                    StepAction::Hop {
                        old_addr,
                        new_addr,
                        new_name,
                        entry_edge,
                        ratio: mapped_ratio,
                    }
                }
            } else {
                // Dead-end edge: clamp cleanly inside current remote screen
                rem.nx = rem.nx.clamp(0.0, 1.0);
                rem.ny = rem.ny.clamp(0.0, 1.0);
                StepAction::Move {
                    addr: rem.target_addr.clone(),
                    nx: rem.nx,
                    ny: rem.ny,
                }
            }
        } else {
            rem.nx = rem.nx.clamp(0.0, 1.0);
            rem.ny = rem.ny.clamp(0.0, 1.0);
            StepAction::Move {
                addr: rem.target_addr.clone(),
                nx: rem.nx,
                ny: rem.ny,
            }
        }
    };

    match action {
        StepAction::None => {}
        StepAction::Move { addr, nx, ny } => {
            send_event(&addr, local_info, PointerEvent::MoveNormalized { nx, ny }).await;
        }
        StepAction::Hop { old_addr, new_addr, new_name, entry_edge, ratio } => {
            eprintln!("[EDGE HOP] {} -> {} ({:?})", old_addr, new_addr, entry_edge);
            send_event(&old_addr, local_info, PointerEvent::Leave).await;
            send_event(
                &new_addr,
                local_info,
                PointerEvent::Enter {
                    edge: entry_edge.to_u8(),
                    ratio,
                },
            )
            .await;
            let _ = app.emit(
                "edge-control-changed",
                EdgeControlPayload {
                    active: true,
                    target_name: Some(new_name),
                },
            );
        }
        StepAction::ReturnHome => {
            remote_release_req.store(true, Ordering::Relaxed);
        }
    }
}

pub fn spawn_edge_router(
    app: AppHandle,
    backend: Arc<dyn InputBackend>,
    topology: Arc<RwLock<Vec<ScreenNodeDto>>>,
    known_peers: Arc<RwLock<HashMap<String, String>>>,
    session_store: SharedRemoteSession,
    local_info: LocalDeviceInfo,
    udp_port: u16,
    room_active: Arc<AtomicBool>,
    remote_release_req: Arc<AtomicBool>,
    screen_w: Arc<AtomicU32>,
    screen_h: Arc<AtomicU32>,
) {
    tokio::spawn(async move {
        let mut cooldown_until = Instant::now();
        let mut last_topmost = Instant::now();
        let mut interval = tokio::time::interval(Duration::from_millis(20));

        while room_active.load(Ordering::Relaxed) {
            interval.tick().await;

            if last_topmost.elapsed() >= Duration::from_millis(450) {
                last_topmost = Instant::now();
                if let Some(ov) = app.get_webview_window("overlay") {
                    let _ = ov.set_always_on_top(true);
                }
            }

            if remote_release_req.swap(false, Ordering::Relaxed) {
                release_session(&app, &backend, &local_info, &session_store, &screen_w, &screen_h).await;
                cooldown_until = Instant::now() + Duration::from_millis(HOME_COOLDOWN_MS);
                continue;
            }

            // Heartbeat & connection-loss safety check while controlling a remote node
            let check_remote = {
                let mut guard = session_store.write().await;
                if let Some(ref mut rem) = *guard {
                    let node_id = rem.current_node_id.clone();
                    let send_hb = if rem.last_heartbeat_at.elapsed() >= Duration::from_secs(1) {
                        rem.last_heartbeat_at = Instant::now();
                        Some(rem.target_addr.clone())
                    } else {
                        None
                    };
                    Some((node_id, send_hb))
                } else {
                    None
                }
            };

            if let Some((target_id, maybe_hb_addr)) = check_remote {
                let still_alive = {
                    let peers = known_peers.read().await;
                    peers.keys().any(|k| k.eq_ignore_ascii_case(&target_id))
                };
                if !still_alive {
                    eprintln!("[EDGE] Hedef bağlantı koptu ({}), eve dönülüyor.", target_id);
                    release_session(&app, &backend, &local_info, &session_store, &screen_w, &screen_h).await;
                    cooldown_until = Instant::now() + Duration::from_millis(HOME_COOLDOWN_MS);
                    continue;
                }
                if let Some(hb_addr) = maybe_hb_addr {
                    send_event(&hb_addr, &local_info, PointerEvent::Heartbeat).await;
                    if let Some(ov) = app.get_webview_window("overlay") {
                        let _ = ov.set_always_on_top(true);
                    }
                }
                // Infinite smooth movement fallback: if browser pointerLock failed and the local
                // cursor gets pinned against a screen wall, silently re-center it ONCE.
                if let Ok((cx, cy)) = backend.get_cursor_pos() {
                    let lw = screen_w.load(Ordering::Relaxed).max(1) as i32;
                    let lh = screen_h.load(Ordering::Relaxed).max(1) as i32;
                    if cx <= 8 || cx >= lw - 9 || cy <= 8 || cy >= lh - 9 {
                        let _ = backend.warp_cursor(lw / 2, lh / 2);
                        let _ = app.emit_to("overlay", "local-capture-reset", true);
                    }
                }
                continue;
            }

            if Instant::now() < cooldown_until {
                continue;
            }

            let Ok((cx, cy)) = backend.get_cursor_pos() else {
                continue;
            };

            let local_w = screen_w.load(Ordering::Relaxed).max(1);
            let local_h = screen_h.load(Ordering::Relaxed).max(1);
            if let Some((edge, ratio)) = detect_edge(cx, cy, local_w, local_h, 1) {
                let nodes = topology.read().await;
                let peers = known_peers.read().await;
                if let Some((neighbor, mapped_ratio)) = find_neighbor_contact(&nodes, &local_info.id, edge, ratio) {
                    let peer_alive = peers.keys().any(|k| k.eq_ignore_ascii_case(&neighbor.id));
                    if !peer_alive {
                        continue;
                    }
                    let entry_edge = edge.opposite();
                    let (start_x, start_y) =
                        entry_coords(entry_edge, mapped_ratio, neighbor.width, neighbor.height);
                    let (nx, ny) =
                        normalize_coords(start_x, start_y, neighbor.width, neighbor.height);
                    let target_addr = format!("{}:{}", neighbor.ip, udp_port);
                    let target_name = neighbor.name.clone();
                    let target_id = neighbor.id.clone();
                    let target_w = neighbor.width.max(1);
                    let target_h = neighbor.height.max(1);
                    drop(peers);
                    drop(nodes);

                    eprintln!(
                        "[EDGE] Home {:?} (ratio {:.2} -> {:.2}) -> {} ({}) entering {:?}",
                        edge, ratio, mapped_ratio, target_name, target_addr, entry_edge
                    );

                    *session_store.write().await = Some(ActiveRemoteSession {
                        current_node_id: target_id,
                        target_addr: target_addr.clone(),
                        target_name: target_name.clone(),
                        entry_edge,
                        target_w,
                        target_h,
                        nx,
                        ny,
                        entered_at: Instant::now(),
                        last_heartbeat_at: Instant::now(),
                        return_ratio: None,
                    });

                    set_local_cursor_hidden(&app, true);
                    send_event(
                        &target_addr,
                        &local_info,
                        PointerEvent::Enter {
                            edge: entry_edge.to_u8(),
                            ratio: mapped_ratio,
                        },
                    )
                    .await;

                    let _ = app.emit(
                        "edge-control-changed",
                        EdgeControlPayload {
                            active: true,
                            target_name: Some(target_name),
                        },
                    );
                }
            }
        }

        release_session(&app, &backend, &local_info, &session_store, &screen_w, &screen_h).await;
    });
}

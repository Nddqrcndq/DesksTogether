use std::sync::atomic::{AtomicBool, Ordering};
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
    pub target_addr: String,
    pub target_name: String,
    pub entry_edge: ScreenEdge,
    pub target_w: u32,
    pub target_h: u32,
    pub nx: f32,
    pub ny: f32,
    pub entered_at: Instant,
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
    let pad = 10;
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
    let inset = 40;
    match edge {
        ScreenEdge::Left => (inset.min(w - 1), (r * (h - 1) as f32).round() as i32),
        ScreenEdge::Right => ((w - 1 - inset).max(0), (r * (h - 1) as f32).round() as i32),
        ScreenEdge::Top => ((r * (w - 1) as f32).round() as i32, inset.min(h - 1)),
        ScreenEdge::Bottom => ((r * (w - 1) as f32).round() as i32, (h - 1 - inset).max(0)),
    }
}

pub fn find_neighbor<'a>(
    nodes: &'a [ScreenNodeDto],
    edge: ScreenEdge,
) -> Option<&'a ScreenNodeDto> {
    let self_node = nodes.iter().find(|n| n.is_self)?;
    let card_w = 200.0;
    let card_h = 120.0;
    let tol = 35.0;

    nodes
        .iter()
        .filter(|n| !n.is_self && n.online && !n.ip.is_empty() && n.ip != "127.0.0.1")
        .filter(|other| match edge {
            ScreenEdge::Right => {
                (other.grid_x - (self_node.grid_x + card_w)).abs() <= tol
                    && (other.grid_y - self_node.grid_y).abs() < card_h
            }
            ScreenEdge::Left => {
                ((other.grid_x + card_w) - self_node.grid_x).abs() <= tol
                    && (other.grid_y - self_node.grid_y).abs() < card_h
            }
            ScreenEdge::Bottom => {
                (other.grid_y - (self_node.grid_y + card_h)).abs() <= tol
                    && (other.grid_x - self_node.grid_x).abs() < card_w
            }
            ScreenEdge::Top => {
                ((other.grid_y + card_h) - self_node.grid_y).abs() <= tol
                    && (other.grid_x - self_node.grid_x).abs() < card_w
            }
        })
        .min_by(|a, b| {
            let da = (a.grid_x - self_node.grid_x).abs() + (a.grid_y - self_node.grid_y).abs();
            let db = (b.grid_x - self_node.grid_x).abs() + (b.grid_y - self_node.grid_y).abs();
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        })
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
) {
    let maybe_rem = session_store.write().await.take();
    if let Some(rem) = maybe_rem {
        let (local_w, local_h) = backend.get_screen_size();
        let ratio = match rem.entry_edge {
            ScreenEdge::Left | ScreenEdge::Right => rem.ny.clamp(0.0, 1.0),
            ScreenEdge::Top | ScreenEdge::Bottom => rem.nx.clamp(0.0, 1.0),
        };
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

pub fn spawn_edge_router(
    app: AppHandle,
    backend: Arc<dyn InputBackend>,
    topology: Arc<RwLock<Vec<ScreenNodeDto>>>,
    session_store: SharedRemoteSession,
    local_info: LocalDeviceInfo,
    udp_port: u16,
    room_active: Arc<AtomicBool>,
    remote_release_req: Arc<AtomicBool>,
) {
    tokio::spawn(async move {
        let (local_w, local_h) = backend.get_screen_size();
        let mut cooldown_until = Instant::now();
        let mut interval = tokio::time::interval(Duration::from_millis(20));

        while room_active.load(Ordering::Relaxed) {
            interval.tick().await;

            if remote_release_req.swap(false, Ordering::Relaxed) {
                release_session(&app, &backend, &local_info, &session_store).await;
                cooldown_until = Instant::now() + Duration::from_millis(650);
                continue;
            }

            // While controlling a remote screen, Overlay.tsx handles movement, clicks, and keys
            // cleanly with zero warp drift!
            if session_store.read().await.is_some() {
                continue;
            }

            if Instant::now() < cooldown_until {
                continue;
            }

            let Ok((cx, cy)) = backend.get_cursor_pos() else {
                continue;
            };

            if let Some((edge, ratio)) = detect_edge(cx, cy, local_w, local_h, 1) {
                let nodes = topology.read().await;
                if let Some(neighbor) = find_neighbor(&nodes, edge) {
                    let entry_edge = edge.opposite();
                    let (start_x, start_y) =
                        entry_coords(entry_edge, ratio, neighbor.width, neighbor.height);
                    let (nx, ny) =
                        normalize_coords(start_x, start_y, neighbor.width, neighbor.height);
                    let target_addr = format!("{}:{}", neighbor.ip, udp_port);
                    let target_name = neighbor.name.clone();
                    let target_w = neighbor.width.max(1);
                    let target_h = neighbor.height.max(1);
                    drop(nodes);

                    eprintln!(
                        "[EDGE] Exiting {:?} (ratio {:.2}) -> {} ({}) entering {:?}",
                        edge, ratio, target_name, target_addr, entry_edge
                    );

                    *session_store.write().await = Some(ActiveRemoteSession {
                        target_addr: target_addr.clone(),
                        target_name: target_name.clone(),
                        entry_edge,
                        target_w,
                        target_h,
                        nx,
                        ny,
                        entered_at: Instant::now(),
                    });

                    set_local_cursor_hidden(&app, true);
                    send_event(
                        &target_addr,
                        &local_info,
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
                            target_name: Some(target_name),
                        },
                    );
                }
            }
        }

        release_session(&app, &backend, &local_info, &session_store).await;
    });
}

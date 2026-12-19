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
    let pad = 8;
    match edge {
        ScreenEdge::Left => (pad, (r * (h - 1) as f32).round() as i32),
        ScreenEdge::Right => ((w - 1 - pad).max(0), (r * (h - 1) as f32).round() as i32),
        ScreenEdge::Top => ((r * (w - 1) as f32).round() as i32, pad),
        ScreenEdge::Bottom => ((r * (w - 1) as f32).round() as i32, (h - 1 - pad).max(0)),
    }
}

pub fn find_neighbor<'a>(
    nodes: &'a [ScreenNodeDto],
    edge: ScreenEdge,
) -> Option<&'a ScreenNodeDto> {
    let self_node = nodes.iter().find(|n| n.is_self)?;
    let card_w = 200.0;
    let card_h = 120.0;
    let tol = 30.0;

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

fn set_local_cursor_hidden(app: &AppHandle, hidden: bool) {
    let _ = app.emit_to("overlay", "local-cursor-hidden", hidden);
    if let Some(overlay) = app.get_webview_window("overlay") {
        let _ = overlay.set_ignore_cursor_events(!hidden);
    }
}

struct ActiveRemote {
    target_addr: String,
    entry_edge: ScreenEdge,
    target_w: u32,
    target_h: u32,
    nx: f32,
    ny: f32,
    skip_ticks: u8,
}

pub fn spawn_edge_router(
    app: AppHandle,
    backend: Arc<dyn InputBackend>,
    topology: Arc<RwLock<Vec<ScreenNodeDto>>>,
    local_info: LocalDeviceInfo,
    udp_port: u16,
    room_active: Arc<AtomicBool>,
    remote_release_req: Arc<AtomicBool>,
) {
    tokio::spawn(async move {
        let Ok(socket) = UdpSocket::bind("0.0.0.0:0").await else {
            log::warn!("Edge router UDP soketi açılamadı.");
            return;
        };

        let (local_w, local_h) = backend.get_screen_size();
        let anchor_x = (local_w as i32) / 2;
        let anchor_y = (local_h as i32) / 2;

        let mut active: Option<ActiveRemote> = None;
        let mut cooldown_until = Instant::now();
        let mut interval = tokio::time::interval(Duration::from_millis(16));

        while room_active.load(Ordering::Relaxed) {
            interval.tick().await;

            if remote_release_req.swap(false, Ordering::Relaxed) {
                if let Some(rem) = active.take() {
                    set_local_cursor_hidden(&app, false);
                    let home_edge = rem.entry_edge.opposite();
                    let ratio = match rem.entry_edge {
                        ScreenEdge::Left | ScreenEdge::Right => rem.ny.clamp(0.0, 1.0),
                        ScreenEdge::Top | ScreenEdge::Bottom => rem.nx.clamp(0.0, 1.0),
                    };
                    let (hx, hy) = entry_coords(home_edge, ratio, local_w, local_h);
                    let _ = backend.warp_cursor(hx, hy);
                    send_event(&socket, &rem.target_addr, &local_info, PointerEvent::Leave).await;
                    let _ = app.emit(
                        "edge-control-changed",
                        EdgeControlPayload {
                            active: false,
                            target_name: None,
                        },
                    );
                }
                cooldown_until = Instant::now() + Duration::from_millis(450);
                continue;
            }

            if let Some(ref mut rem) = active {
                let (dx, dy) = if let Some((raw_dx, raw_dy)) = backend.take_delta() {
                    // Pure raw hardware deltas (Wayland evdev): zero warp, zero drift!
                    (raw_dx, raw_dy)
                } else {
                    // Windows / X11: guarded anchor warp
                    if rem.skip_ticks > 0 {
                        rem.skip_ticks -= 1;
                        continue;
                    }
                    let Ok((cx, cy)) = backend.get_cursor_pos() else {
                        continue;
                    };
                    let ddx = cx - anchor_x;
                    let ddy = cy - anchor_y;
                    if ddx != 0 || ddy != 0 {
                        let _ = backend.warp_cursor(anchor_x, anchor_y);
                    }
                    (ddx, ddy)
                };

                if dx == 0 && dy == 0 {
                    continue;
                }

                let dnx = dx as f32 / rem.target_w.max(1) as f32;
                let dny = dy as f32 / rem.target_h.max(1) as f32;
                rem.nx += dnx;
                rem.ny += dny;

                let returning = match rem.entry_edge {
                    ScreenEdge::Left => rem.nx < 0.0,
                    ScreenEdge::Right => rem.nx > 1.0,
                    ScreenEdge::Top => rem.ny < 0.0,
                    ScreenEdge::Bottom => rem.ny > 1.0,
                };

                if returning {
                    let ratio = match rem.entry_edge {
                        ScreenEdge::Left | ScreenEdge::Right => rem.ny.clamp(0.0, 1.0),
                        ScreenEdge::Top | ScreenEdge::Bottom => rem.nx.clamp(0.0, 1.0),
                    };
                    let home_edge = rem.entry_edge.opposite();
                    let (hx, hy) = entry_coords(home_edge, ratio, local_w, local_h);
                    let addr = rem.target_addr.clone();
                    active = None;
                    set_local_cursor_hidden(&app, false);
                    let _ = backend.warp_cursor(hx, hy);
                    let _ = backend.take_delta();
                    cooldown_until = Instant::now() + Duration::from_millis(350);
                    send_event(&socket, &addr, &local_info, PointerEvent::Leave).await;
                    let _ = app.emit(
                        "edge-control-changed",
                        EdgeControlPayload {
                            active: false,
                            target_name: None,
                        },
                    );
                } else {
                    rem.nx = rem.nx.clamp(0.0, 1.0);
                    rem.ny = rem.ny.clamp(0.0, 1.0);
                    send_event(
                        &socket,
                        &rem.target_addr,
                        &local_info,
                        PointerEvent::MoveNormalized {
                            nx: rem.nx,
                            ny: rem.ny,
                        },
                    )
                    .await;
                }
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

                    // Flush any accumulated deltas before taking control
                    let _ = backend.take_delta();
                    set_local_cursor_hidden(&app, true);
                    if backend.take_delta().is_none() {
                        let _ = backend.warp_cursor(anchor_x, anchor_y);
                    }

                    send_event(
                        &socket,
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

                    active = Some(ActiveRemote {
                        target_addr,
                        entry_edge,
                        target_w,
                        target_h,
                        nx,
                        ny,
                        skip_ticks: 2,
                    });
                }
            }
        }

        if let Some(rem) = active.take() {
            set_local_cursor_hidden(&app, false);
            send_event(&socket, &rem.target_addr, &local_info, PointerEvent::Leave).await;
            let _ = app.emit(
                "edge-control-changed",
                EdgeControlPayload {
                    active: false,
                    target_name: None,
                },
            );
        }
    });
}

async fn send_event(
    socket: &UdpSocket,
    target_addr: &str,
    local_info: &LocalDeviceInfo,
    event: PointerEvent,
) {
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

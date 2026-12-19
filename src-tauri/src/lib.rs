pub mod net;
pub mod platform;

use std::sync::atomic::{AtomicBool, Ordering};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::RwLock;

use crate::net::discovery;
use crate::net::edge_router;
use crate::net::protocol::{CursorPacket, LocalDeviceInfo, PointerEvent, ScreenNodeDto, PROTOCOL_VERSION};
use crate::net::tcp;
use crate::net::udp;
use crate::platform::{BackendStatus, InputBackend};

pub struct AppState {
    pub backend: Arc<dyn InputBackend>,
    pub room_active: Arc<AtomicBool>,
    pub stream_running: Arc<AtomicBool>,
    pub remote_release_req: Arc<AtomicBool>,
    pub remote_session: edge_router::SharedRemoteSession,
    pub topology: Arc<RwLock<Vec<ScreenNodeDto>>>,
    pub known_peers: Arc<RwLock<HashMap<String, String>>>,
    pub local_info: LocalDeviceInfo,
}

#[tauri::command]
fn get_backend_status(state: State<'_, AppState>) -> BackendStatus {
    state.backend.status()
}

#[tauri::command]
fn get_local_device_info(state: State<'_, AppState>) -> LocalDeviceInfo {
    state.local_info.clone()
}

#[tauri::command]
async fn start_service(
    app: AppHandle,
    state: State<'_, AppState>,
    udp_port: u16,
    tcp_port: u16,
) -> Result<(), String> {
    if state.room_active.load(Ordering::Relaxed) {
        return Ok(());
    }
    state.room_active.store(true, Ordering::Relaxed);

    if let Err(err) = udp::start_udp_listener(
        app.clone(),
        state.backend.clone(),
        udp_port,
        state.room_active.clone(),
        state.known_peers.clone(),
    )
    .await
    {
        state.room_active.store(false, Ordering::Relaxed);
        return Err(err);
    }

    if let Err(err) = tcp::start_tcp_listener(
        app.clone(),
        state.topology.clone(),
        state.local_info.id.clone(),
        state.local_info.ip.clone(),
        tcp_port,
        state.room_active.clone(),
    )
    .await
    {
        state.room_active.store(false, Ordering::Relaxed);
        return Err(err);
    }

    if let Err(err) = discovery::start_mdns(
        app.clone(),
        state.local_info.clone(),
        udp_port,
        state.room_active.clone(),
        state.known_peers.clone(),
    ) {
        state.room_active.store(false, Ordering::Relaxed);
        return Err(err);
    }

    edge_router::spawn_edge_router(
        app,
        state.backend.clone(),
        state.topology.clone(),
        state.remote_session.clone(),
        state.local_info.clone(),
        udp_port,
        state.room_active.clone(),
        state.remote_release_req.clone(),
    );

    Ok(())
}

async fn broadcast_goodbye(state: &AppState) {
    let mut target_ips: HashSet<String> = HashSet::new();
    for ip in state.known_peers.read().await.values() {
        if !ip.is_empty() && ip != "127.0.0.1" {
            target_ips.insert(ip.clone());
        }
    }
    for node in state.topology.read().await.iter() {
        if !node.is_self && !node.ip.is_empty() && node.ip != "127.0.0.1" {
            target_ips.insert(node.ip.clone());
        }
    }

    let packet = CursorPacket {
        version: PROTOCOL_VERSION,
        node_id: state.local_info.id.clone(),
        display_name: state.local_info.name.clone(),
        color: state.local_info.color.clone(),
        seq: udp::next_seq(),
        event: PointerEvent::Goodbye,
    };
    for ip in target_ips {
        let target = format!("{}:45454", ip);
        let _ = udp::send_cursor_packet(&target, &packet).await;
    }
}

#[tauri::command]
async fn stop_service(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    broadcast_goodbye(&state).await;
    state.room_active.store(false, Ordering::Relaxed);
    state.stream_running.store(false, Ordering::Relaxed);
    state.remote_release_req.store(true, Ordering::Relaxed);
    let _ = app.emit_to("overlay", "local-cursor-hidden", false);
    if let Some(overlay) = app.get_webview_window("overlay") {
        let _ = overlay.set_ignore_cursor_events(true);
    }
    let _ = app.emit_to("overlay", "remote-cursor-clear", Option::<String>::None);
    Ok(())
}

#[tauri::command]
async fn exit_app(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    broadcast_goodbye(&state).await;
    state.room_active.store(false, Ordering::Relaxed);
    state.stream_running.store(false, Ordering::Relaxed);
    let _ = app.emit_to("overlay", "remote-cursor-clear", Option::<String>::None);
    tokio::time::sleep(std::time::Duration::from_millis(280)).await;
    if let Some(overlay) = app.get_webview_window("overlay") {
        let _ = overlay.close();
    }
    app.exit(0);
    Ok(())
}

#[tauri::command]
fn start_mdns_service(app: AppHandle, state: State<'_, AppState>, port: u16) -> Result<(), String> {
    if !state.room_active.load(Ordering::Relaxed) {
        state.room_active.store(true, Ordering::Relaxed);
    }
    discovery::start_mdns(app, state.local_info.clone(), port, state.room_active.clone(), state.known_peers.clone())
}

#[tauri::command]
async fn start_cursor_stream(
    state: State<'_, AppState>,
    target_addr: String,
) -> Result<(), String> {
    state.stream_running.store(false, Ordering::Relaxed);
    let flag = state.stream_running.clone();
    udp::spawn_cursor_stream(
        target_addr,
        state.local_info.id.clone(),
        state.local_info.name.clone(),
        state.local_info.color.clone(),
        state.backend.clone(),
        flag,
    )
    .await
}

#[tauri::command]
fn stop_cursor_stream(state: State<'_, AppState>) {
    state.stream_running.store(false, Ordering::Relaxed);
}

#[tauri::command]
fn release_remote_control(state: State<'_, AppState>) {
    state.remote_release_req.store(true, Ordering::Relaxed);
}

#[tauri::command]
async fn send_remote_move_delta(
    app: AppHandle,
    state: State<'_, AppState>,
    dx: f32,
    dy: f32,
) -> Result<(), String> {
    let mut should_leave = false;
    let mut target_addr = String::new();
    let mut next_pos = (0.0f32, 0.0f32);

    {
        let mut guard = state.remote_session.write().await;
        if let Some(ref mut rem) = *guard {
            rem.nx += dx / rem.target_w.max(1) as f32;
            rem.ny += dy / rem.target_h.max(1) as f32;

            let can_return = rem.entered_at.elapsed() > std::time::Duration::from_millis(220);
            let returning = can_return && match rem.entry_edge {
                edge_router::ScreenEdge::Left => rem.nx < 0.0,
                edge_router::ScreenEdge::Right => rem.nx > 1.0,
                edge_router::ScreenEdge::Top => rem.ny < 0.0,
                edge_router::ScreenEdge::Bottom => rem.ny > 1.0,
            };

            if returning {
                should_leave = true;
            } else {
                rem.nx = rem.nx.clamp(0.0, 1.0);
                rem.ny = rem.ny.clamp(0.0, 1.0);
                target_addr = rem.target_addr.clone();
                next_pos = (rem.nx, rem.ny);
            }
        } else {
            return Ok(());
        }
    }

    if should_leave {
        state.remote_release_req.store(true, Ordering::Relaxed);
        return Ok(());
    }

    if !target_addr.is_empty() {
        edge_router::send_event(
            &target_addr,
            &state.local_info,
            PointerEvent::MoveNormalized {
                nx: next_pos.0,
                ny: next_pos.1,
            },
        )
        .await;
    }
    let _ = app;
    Ok(())
}

#[tauri::command]
async fn send_remote_click(
    state: State<'_, AppState>,
    button: u8,
    pressed: bool,
) -> Result<(), String> {
    let target_addr = {
        let guard = state.remote_session.read().await;
        guard.as_ref().map(|r| r.target_addr.clone())
    };
    if let Some(addr) = target_addr {
        let ev = if pressed {
            PointerEvent::ButtonDown { button }
        } else {
            PointerEvent::ButtonUp { button }
        };
        edge_router::send_event(&addr, &state.local_info, ev).await;
    }
    Ok(())
}

#[tauri::command]
async fn send_remote_key(
    state: State<'_, AppState>,
    keycode: u32,
    pressed: bool,
) -> Result<(), String> {
    let target_addr = {
        let guard = state.remote_session.read().await;
        guard.as_ref().map(|r| r.target_addr.clone())
    };
    if let Some(addr) = target_addr {
        let ev = if pressed {
            PointerEvent::KeyPress { keycode }
        } else {
            PointerEvent::KeyRelease { keycode }
        };
        edge_router::send_event(&addr, &state.local_info, ev).await;
    }
    Ok(())
}

#[tauri::command]
async fn send_test_cursor(
    state: State<'_, AppState>,
    target_addr: String,
    x: f32,
    y: f32,
) -> Result<(), String> {
    let packet = CursorPacket {
        version: PROTOCOL_VERSION,
        node_id: state.local_info.id.clone(),
        display_name: state.local_info.name.clone(),
        color: state.local_info.color.clone(),
        seq: udp::next_seq(),
        event: PointerEvent::Move { x, y },
    };
    udp::send_cursor_packet(&target_addr, &packet).await
}

#[tauri::command]
async fn update_topology(
    state: State<'_, AppState>,
    nodes: Vec<ScreenNodeDto>,
) -> Result<usize, String> {
    let normalized = tcp::normalize_topology(nodes, &state.local_info.id, &state.local_info.ip);
    *state.topology.write().await = normalized.clone();
    let sent = tcp::broadcast_topology(&normalized, 45455).await;
    Ok(sent)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = env_logger::try_init();
    let backend: Arc<dyn InputBackend> = Arc::from(platform::detect_backend());
    let status = backend.status();
    let (width, height) = backend.get_screen_size();
    let name = discovery::detect_hostname();
    let ip = discovery::detect_lan_ipv4();
    let os = if status.session.eq_ignore_ascii_case("wayland") {
        "linux-wayland"
    } else if status.os == "windows" {
        "windows"
    } else {
        "linux-x11"
    }
    .to_string();

    let local_info = LocalDeviceInfo {
        id: name.to_lowercase().replace(' ', "-"),
        name,
        ip,
        os,
        width,
        height,
        color: "#38bdf8".to_string(),
    };

    let room_active = Arc::new(AtomicBool::new(false));
    let stream_running = Arc::new(AtomicBool::new(false));
    let remote_release_req = Arc::new(AtomicBool::new(false));
    let remote_session: edge_router::SharedRemoteSession = Arc::new(RwLock::new(None));
    let topology = Arc::new(RwLock::new(Vec::new()));
    let known_peers = Arc::new(RwLock::new(HashMap::new()));

    let app_result = tauri::Builder::default()
        .manage(AppState {
            backend,
            room_active,
            stream_running,
            remote_release_req,
            remote_session,
            topology,
            known_peers,
            local_info,
        })
        .setup(|app| {
            // Linux (tao-0.38 / GTK3) üzerinde görünmeyen (unmapped) pencereye
            // set_ignore_cursor_events veya set_always_on_top çağrısı Option::unwrap()
            // paniğine yol açtığı için overlay önce gösterilir, ardından ayarlanır.
            if let Some(overlay) = app.get_webview_window("overlay") {
                let ov = overlay.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    let _ = ov.show();
                    std::thread::sleep(std::time::Duration::from_millis(80));
                    // Windows 11 DWM'de fullscreen + transparent pencere üstte boş başlık çubuğu
                    // bıraktığı için fullscreen yerine sınır çerçevesiz tam ekran boyutlandırma kullanılır.
                    let _ = ov.set_decorations(false);
                    if let Ok(Some(monitor)) = ov.primary_monitor() {
                        let _ = ov.set_position(*monitor.position());
                        let _ = ov.set_size(*monitor.size());
                    }
                    let _ = ov.set_always_on_top(true);
                    if let Err(err) = ov.set_ignore_cursor_events(true) {
                        log::warn!("Overlay click-through ayarlanamadı: {}", err);
                    }
                });
            }
            if let Some(main_win) = app.get_webview_window("main") {
                main_win.on_window_event({
                    let handle = app.handle().clone();
                    move |event| {
                        if matches!(event, tauri::WindowEvent::CloseRequested { .. }) {
                            if let Some(ov) = handle.get_webview_window("overlay") {
                                let _ = ov.close();
                            }
                            handle.exit(0);
                        }
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_backend_status,
            get_local_device_info,
            start_service,
            stop_service,
            exit_app,
            start_mdns_service,
            start_cursor_stream,
            stop_cursor_stream,
            release_remote_control,
            send_remote_move_delta,
            send_remote_click,
            send_remote_key,
            send_test_cursor,
            update_topology
        ])
        .run(tauri::generate_context!());

    if let Err(err) = app_result {
        eprintln!("Uygulama çalıştırma hatası: {}", err);
    }
}

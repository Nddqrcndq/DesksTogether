pub mod net;
pub mod platform;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::RwLock;

use crate::net::discovery;
use crate::net::protocol::{CursorPacket, LocalDeviceInfo, PointerEvent, ScreenNodeDto, PROTOCOL_VERSION};
use crate::net::tcp;
use crate::net::udp;
use crate::platform::{BackendStatus, InputBackend};

pub struct AppState {
    pub backend: Arc<dyn InputBackend>,
    pub room_active: Arc<AtomicBool>,
    pub stream_running: Arc<AtomicBool>,
    pub topology: Arc<RwLock<Vec<ScreenNodeDto>>>,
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
    )
    .await
    {
        state.room_active.store(false, Ordering::Relaxed);
        return Err(err);
    }

    if let Err(err) = tcp::start_tcp_listener(
        app.clone(),
        state.topology.clone(),
        tcp_port,
        state.room_active.clone(),
    )
    .await
    {
        state.room_active.store(false, Ordering::Relaxed);
        return Err(err);
    }

    if let Err(err) = discovery::start_mdns(
        app,
        state.local_info.clone(),
        udp_port,
        state.room_active.clone(),
    ) {
        state.room_active.store(false, Ordering::Relaxed);
        return Err(err);
    }

    Ok(())
}

async fn broadcast_goodbye(state: &AppState) {
    let nodes = state.topology.read().await.clone();
    let packet = CursorPacket {
        version: PROTOCOL_VERSION,
        node_id: state.local_info.id.clone(),
        display_name: state.local_info.name.clone(),
        color: state.local_info.color.clone(),
        seq: udp::next_seq(),
        event: PointerEvent::Goodbye,
    };
    for node in nodes {
        if node.is_self || node.ip == "127.0.0.1" || node.ip.is_empty() {
            continue;
        }
        let target = format!("{}:45454", node.ip);
        let _ = udp::send_cursor_packet(&target, &packet).await;
    }
}

#[tauri::command]
async fn stop_service(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    broadcast_goodbye(&state).await;
    state.room_active.store(false, Ordering::Relaxed);
    state.stream_running.store(false, Ordering::Relaxed);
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
    discovery::start_mdns(app, state.local_info.clone(), port, state.room_active.clone())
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
    *state.topology.write().await = nodes.clone();
    let sent = tcp::broadcast_topology(&nodes, 45455).await;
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
    let topology = Arc::new(RwLock::new(Vec::new()));

    let app_result = tauri::Builder::default()
        .manage(AppState {
            backend,
            room_active,
            stream_running,
            topology,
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
                    #[cfg(target_os = "windows")]
                    {
                        let _ = ov.set_decorations(false);
                        let _ = ov.set_fullscreen(true);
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
            send_test_cursor,
            update_topology
        ])
        .run(tauri::generate_context!());

    if let Err(err) = app_result {
        eprintln!("Uygulama çalıştırma hatası: {}", err);
    }
}

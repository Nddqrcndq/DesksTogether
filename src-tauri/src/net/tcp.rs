use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::RwLock;

use crate::net::protocol::ScreenNodeDto;

pub fn normalize_topology(
    nodes: Vec<ScreenNodeDto>,
    local_id: &str,
    local_ip: &str,
) -> Vec<ScreenNodeDto> {
    nodes
        .into_iter()
        .map(|mut n| {
            let is_me = n.id.eq_ignore_ascii_case(local_id)
                || (!local_ip.is_empty() && n.ip == local_ip);
            n.is_self = is_me;
            n.online = true;
            n
        })
        .collect()
}

pub async fn start_tcp_listener(
    app: AppHandle,
    topology: Arc<RwLock<Vec<ScreenNodeDto>>>,
    local_id: String,
    local_ip: String,
    port: u16,
    active_flag: Arc<AtomicBool>,
) -> Result<(), String> {
    let bind_addr = format!("0.0.0.0:{}", port);
    let listener = TcpListener::bind(&bind_addr)
        .await
        .map_err(|e| format!("TCP bind hatası ({}): {}", bind_addr, e))?;

    tokio::spawn(async move {
        while active_flag.load(Ordering::Relaxed) {
            match tokio::time::timeout(
                std::time::Duration::from_millis(300),
                listener.accept(),
            )
            .await
            {
                Ok(Ok((mut stream, _peer))) => {
                    let app_clone = app.clone();
                    let topo_clone = topology.clone();
                    let lid = local_id.clone();
                    let lip = local_ip.clone();
                    tokio::spawn(async move {
                        let mut buf = Vec::new();
                        if stream.read_to_end(&mut buf).await.is_ok() && !buf.is_empty() {
                            if let Ok(raw_nodes) = serde_json::from_slice::<Vec<ScreenNodeDto>>(&buf) {
                                let normalized = normalize_topology(raw_nodes, &lid, &lip);
                                *topo_clone.write().await = normalized.clone();
                                let _ = app_clone.emit("topology-updated", normalized);
                            }
                        }
                    });
                }
                Ok(Err(err)) => log::warn!("TCP accept hatası: {}", err),
                Err(_) => continue,
            }
        }
    });

    Ok(())
}

pub async fn broadcast_topology(nodes: &[ScreenNodeDto], port: u16) -> usize {
    let Ok(payload) = serde_json::to_vec(nodes) else {
        return 0;
    };

    let mut sent = 0usize;
    for node in nodes {
        if node.is_self || node.ip == "127.0.0.1" || node.ip.is_empty() {
            continue;
        }
        let addr = format!("{}:{}", node.ip, port);
        if let Ok(Ok(mut stream)) =
            tokio::time::timeout(std::time::Duration::from_millis(600), TcpStream::connect(&addr)).await
        {
            if stream.write_all(&payload).await.is_ok() {
                let _ = stream.shutdown().await;
                sent += 1;
            }
        }
    }
    sent
}

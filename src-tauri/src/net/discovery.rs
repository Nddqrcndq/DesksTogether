use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use tokio::sync::RwLock;
use tauri::{AppHandle, Emitter};

use crate::net::protocol::{DiscoveredPeer, LocalDeviceInfo, PROTOCOL_VERSION};

pub const SERVICE_TYPE: &str = "_deskstogether._udp.local.";

pub fn detect_lan_ipv4() -> String {
    if let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                let ip = addr.ip();
                if ip.is_ipv4() && !ip.is_loopback() {
                    return ip.to_string();
                }
            }
        }
    }
    "127.0.0.1".to_string()
}

pub fn detect_hostname() -> String {
    if let Ok(name) = std::env::var("HOSTNAME").or_else(|_| std::env::var("COMPUTERNAME")) {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    if let Ok(content) = std::fs::read_to_string("/etc/hostname") {
        let trimmed = content.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    "Desktop".to_string()
}

pub fn start_mdns(
    app: AppHandle,
    local: LocalDeviceInfo,
    port: u16,
    active_flag: Arc<AtomicBool>,
    known_peers: Arc<RwLock<HashMap<String, String>>>,
) -> Result<(), String> {
    let mdns = ServiceDaemon::new().map_err(|e| format!("mDNS başlatılamadı: {}", e))?;

    let safe_host = local.name.replace(' ', "-");
    let instance_name = format!("{}-{}", safe_host, std::process::id());
    let host_fqdn = format!("{}.local.", safe_host);
    let w_str = local.width.to_string();
    let h_str = local.height.to_string();
    let ver_str = PROTOCOL_VERSION.to_string();

    let props = [
        ("id", local.id.as_str()),
        ("ip", local.ip.as_str()),
        ("name", local.name.as_str()),
        ("os", local.os.as_str()),
        ("w", w_str.as_str()),
        ("h", h_str.as_str()),
        ("color", local.color.as_str()),
        ("v", ver_str.as_str()),
    ];

    if let Ok(info) = ServiceInfo::new(
        SERVICE_TYPE,
        &instance_name,
        &host_fqdn,
        "",
        port,
        &props[..],
    ) {
        if let Err(err) = mdns.register(info.enable_addr_auto()) {
            log::warn!("mDNS servis kaydı başarısız: {}", err);
        }
    }

    let receiver = mdns
        .browse(SERVICE_TYPE)
        .map_err(|e| format!("mDNS tarama hatası: {}", e))?;

    let self_id = local.id;
    let mut fullname_to_id: HashMap<String, String> = HashMap::new();
    std::thread::spawn(move || {
        while active_flag.load(Ordering::Relaxed) {
            match receiver.recv_timeout(std::time::Duration::from_millis(250)) {
                Ok(ServiceEvent::ServiceResolved(info)) => {
                    let props = info.get_properties();
                    let peer_id = props
                        .get_property_val_str("id")
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| info.get_fullname().to_string());

                    if peer_id == self_id {
                        continue;
                    }

                    let peer_ver = props
                        .get_property_val_str("v")
                        .and_then(|v| v.parse::<u8>().ok())
                        .unwrap_or(PROTOCOL_VERSION);
                    if peer_ver != PROTOCOL_VERSION {
                        continue;
                    }

                    let ip = props
                        .get_property_val_str("ip")
                        .filter(|s| !s.is_empty() && *s != "127.0.0.1")
                        .map(|s| s.to_string())
                        .or_else(|| {
                            info.get_addresses_v4()
                                .iter()
                                .find(|a| !a.is_loopback())
                                .map(|addr| addr.to_string())
                        })
                        .unwrap_or_default();

                    if ip.is_empty() {
                        continue;
                    }

                    let name = props
                        .get_property_val_str("name")
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| {
                            info.get_fullname()
                                .split('.')
                                .next()
                                .unwrap_or("Peer")
                                .to_string()
                        });
                    let os = props
                        .get_property_val_str("os")
                        .unwrap_or("linux-x11")
                        .to_string();
                    let width = props
                        .get_property_val_str("w")
                        .and_then(|v| v.parse::<u32>().ok())
                        .unwrap_or(1920);
                    let height = props
                        .get_property_val_str("h")
                        .and_then(|v| v.parse::<u32>().ok())
                        .unwrap_or(1080);
                    let color = props
                        .get_property_val_str("color")
                        .unwrap_or("#a78bfa")
                        .to_string();

                    let peer = DiscoveredPeer {
                        id: peer_id,
                        name,
                        ip,
                        os,
                        width,
                        height,
                        color,
                    };

                    fullname_to_id.insert(info.get_fullname().to_string(), peer.id.clone());
                    if let Ok(mut map) = known_peers.try_write() {
                        map.insert(peer.id.clone(), peer.ip.clone());
                    }
                    let _ = app.emit("peer-discovered", peer);
                }
                Ok(ServiceEvent::ServiceRemoved(_ty, fullname)) => {
                    let removed_id = fullname_to_id
                        .remove(&fullname)
                        .unwrap_or(fullname);
                    if let Ok(mut map) = known_peers.try_write() {
                        map.remove(&removed_id);
                    }
                    let _ = app.emit("peer-removed", removed_id);
                }
                Ok(_) => {}
                Err(_) => continue,
            }
        }
        let _ = mdns.shutdown();
    });

    Ok(())
}

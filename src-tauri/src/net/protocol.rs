use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u8 = 3;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum PointerEvent {
    Move { x: f32, y: f32 },
    MoveNormalized { nx: f32, ny: f32 },
    MoveDelta { dx: f32, dy: f32 },
    Enter { edge: u8, ratio: f32 },
    Leave,
    ButtonDown { button: u8 },
    ButtonUp { button: u8 },
    KeyPress { keycode: u32 },
    KeyRelease { keycode: u32 },
    Heartbeat,
    Goodbye,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CursorPacket {
    pub version: u8,
    pub node_id: String,
    pub display_name: String,
    pub color: String,
    pub seq: u64,
    pub event: PointerEvent,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteCursorPayload {
    pub node_id: String,
    pub name: String,
    pub color: String,
    pub x: f32,
    pub y: f32,
    #[serde(default)]
    pub nx: Option<f32>,
    #[serde(default)]
    pub ny: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EdgeControlPayload {
    pub active: bool,
    pub target_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalDeviceInfo {
    pub id: String,
    pub name: String,
    pub ip: String,
    pub os: String,
    pub width: u32,
    pub height: u32,
    pub color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredPeer {
    pub id: String,
    pub name: String,
    pub ip: String,
    pub os: String,
    pub width: u32,
    pub height: u32,
    pub color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScreenNodeDto {
    pub id: String,
    pub name: String,
    pub ip: String,
    #[serde(default)]
    pub os: String,
    #[serde(default = "default_w")]
    pub width: u32,
    #[serde(default = "default_h")]
    pub height: u32,
    #[serde(default = "default_color")]
    pub color: String,
    #[serde(rename = "gridX")]
    pub grid_x: f32,
    #[serde(rename = "gridY")]
    pub grid_y: f32,
    #[serde(rename = "isSelf", default)]
    pub is_self: bool,
    #[serde(default = "default_true")]
    pub online: bool,
}

fn default_w() -> u32 { 1920 }
fn default_h() -> u32 { 1080 }
fn default_color() -> String { "#a78bfa".to_string() }
fn default_true() -> bool { true }

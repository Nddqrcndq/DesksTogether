export type OsKind = "linux-wayland" | "linux-x11" | "windows";

export interface ScreenNode {
  id: string;
  name: string;
  ip: string;
  os: OsKind;
  width: number;
  height: number;
  color: string;
  gridX: number;
  gridY: number;
  isSelf?: boolean;
  online?: boolean;
}

export interface RemoteCursor {
  node_id: string;
  name: string;
  color: string;
  x: number;
  y: number;
  nx?: number;
  ny?: number;
}

export interface BackendStatus {
  os: string;
  session: string;
  driver: string;
  ready: boolean;
  message: string;
}

export interface LocalDeviceInfo {
  id: string;
  name: string;
  ip: string;
  os: OsKind;
  width: number;
  height: number;
  color: string;
}

export interface DiscoveredPeer {
  id: string;
  name: string;
  ip: string;
  os: string;
  width: number;
  height: number;
  color: string;
}

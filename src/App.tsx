import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { TitleBar } from "./components/TitleBar";
import { LobbyView } from "./components/LobbyView";
import { LayoutEditor } from "./components/LayoutEditor";
import { BackendStatus, DiscoveredPeer, LocalDeviceInfo, ScreenNode } from "./types";

const CARD_W = 200;

export default function App() {
  const [activeTab, setActiveTab] = useState<"lobby" | "layout">("lobby");
  const [serviceActive, setServiceActive] = useState(false);
  const [streaming, setStreaming] = useState(false);
  const [nodes, setNodes] = useState<ScreenNode[]>([]);
  const [targetIp, setTargetIp] = useState("");
  const [status, setStatus] = useState<BackendStatus | null>(null);
  const [toast, setToast] = useState<string | null>(null);

  const showToast = (msg: string) => {
    setToast(msg);
    window.setTimeout(() => setToast(null), 2800);
  };

  useEffect(() => {
    invoke<BackendStatus>("get_backend_status")
      .then((res) => setStatus(res))
      .catch(() => setStatus(null));

    invoke<LocalDeviceInfo>("get_local_device_info")
      .then((local) => {
        setTargetIp(local.ip);
        setNodes([
          {
            id: local.id,
            name: local.name,
            ip: local.ip,
            os: local.os,
            width: local.width,
            height: local.height,
            color: local.color,
            gridX: 200,
            gridY: 160,
            isSelf: true,
            online: true,
          },
        ]);
      })
      .catch((err) => showToast(`Cihaz bilgisi okunamadı: ${String(err)}`));

    const unlistenPeer = listen<DiscoveredPeer>("peer-discovered", (event) => {
      const peer = event.payload;
      setNodes((prev) => {
        const selfNode = prev.find((n) => n.isSelf);
        // Kendi IP'miz veya ID'mizse ekleme
        if (selfNode && (peer.id === selfNode.id || peer.ip === selfNode.ip)) {
          return prev;
        }

        const osKind: ScreenNode["os"] =
          peer.os === "windows"
            ? "windows"
            : peer.os === "linux-wayland"
            ? "linux-wayland"
            : "linux-x11";

        // Hem ID hem IP ile tekilleştir (aynı cihaz çift görünmesin)
        const existingIdx = prev.findIndex((n) => n.id === peer.id || n.ip === peer.ip);
        if (existingIdx !== -1) {
          const updated = [...prev];
          updated[existingIdx] = {
            ...updated[existingIdx],
            id: peer.id,
            name: peer.name,
            ip: peer.ip,
            os: osKind,
            width: peer.width,
            height: peer.height,
            online: true,
          };
          return updated;
        }

        // Yeni cihazı en sağdaki kartın hemen bitişiğine yerleştir (sıfır üst üste binme, sıfır boşluk)
        const maxRight = prev.reduce((max, n) => Math.max(max, n.gridX + CARD_W), 200);
        const baseY = selfNode ? selfNode.gridY : 160;

        showToast(`Cihaz bulundu: ${peer.name}`);
        return [
          ...prev,
          {
            id: peer.id,
            name: peer.name,
            ip: peer.ip,
            os: osKind,
            width: peer.width,
            height: peer.height,
            color: peer.color || "#a78bfa",
            gridX: maxRight,
            gridY: baseY,
            online: true,
          },
        ];
      });
    });

    const unlistenPeerLeft = listen<string>("peer-removed", (event) => {
      setNodes((prev) =>
        prev.filter((n) => n.isSelf || (!event.payload.includes(n.id) && n.id !== event.payload))
      );
    });

    const unlistenTopo = listen<ScreenNode[]>("topology-updated", (event) => {
      if (Array.isArray(event.payload) && event.payload.length > 0) {
        setNodes((prev) => {
          const selfId = prev.find((n) => n.isSelf)?.id;
          const selfIp = prev.find((n) => n.isSelf)?.ip;
          return event.payload.map((n) => ({
            ...n,
            isSelf: selfId ? n.id === selfId || n.ip === selfIp : n.isSelf,
            online: true,
          }));
        });
        showToast("Ekran yerleşimi güncellendi");
      }
    });

    return () => {
      unlistenPeer.then((fn) => fn());
      unlistenPeerLeft.then((fn) => fn());
      unlistenTopo.then((fn) => fn());
    };
  }, []);

  const handleStartService = async () => {
    try {
      await invoke("start_service", { udpPort: 45454, tcpPort: 45455 });
      setServiceActive(true);
      showToast("Paylaşım servisi başlatıldı");
    } catch (err) {
      showToast(`Başlatılamadı: ${String(err)}`);
    }
  };

  const handleStopService = async () => {
    try {
      await invoke("stop_service");
      setServiceActive(false);
      setStreaming(false);
      setNodes((prev) => prev.filter((n) => n.isSelf));
      showToast("Paylaşım servisi durduruldu");
    } catch (err) {
      showToast(`Durdurulamadı: ${String(err)}`);
    }
  };

  const handleToggleStream = async () => {
    if (!targetIp.trim()) {
      showToast("Geçerli bir hedef IP adresi girin");
      return;
    }
    try {
      if (streaming) {
        await invoke("stop_cursor_stream");
        setStreaming(false);
        showToast("Canlı test durduruldu");
      } else {
        await invoke("start_cursor_stream", {
          targetAddr: `${targetIp.trim()}:45454`,
        });
        setStreaming(true);
        showToast(`Canlı test aktif → ${targetIp.trim()}`);
      }
    } catch (err) {
      showToast(`Bağlantı hatası: ${String(err)}`);
    }
  };

  const handleSendSignal = async () => {
    if (!targetIp.trim()) {
      showToast("Geçerli bir hedef IP adresi girin");
      return;
    }
    try {
      await invoke("send_test_cursor", {
        targetAddr: `${targetIp.trim()}:45454`,
        x: 640,
        y: 360,
      });
      showToast(`Sinyal gönderildi → ${targetIp.trim()}`);
    } catch (err) {
      showToast(`Gönderim hatası: ${String(err)}`);
    }
  };

  const handleSyncTopology = async () => {
    try {
      const synced = await invoke<number>("update_topology", { nodes });
      showToast(
        synced > 0
          ? `Yerleşim ${synced} cihaza eşitlendi`
          : "Yerleşim kaydedildi"
      );
    } catch (err) {
      showToast(`Eşitleme hatası: ${String(err)}`);
    }
  };

  const backendBadge = status
    ? `${status.session} • ${status.driver}`
    : "Algılanıyor...";

  return (
    <div className="h-screen w-screen bg-transparent overflow-hidden">
      <div className="glass-panel rounded-2xl h-full w-full flex flex-col overflow-hidden">
        <TitleBar
          activeTab={activeTab}
          onTabChange={setActiveTab}
          backendBadge={backendBadge}
        />

        <main className="flex-1 overflow-hidden relative">
          {activeTab === "lobby" ? (
            <LobbyView
              devices={nodes}
              serviceActive={serviceActive}
              streaming={streaming}
              onStartService={handleStartService}
              onStopService={handleStopService}
              onToggleStream={handleToggleStream}
              onSelectDevice={(dev) => {
                if (!dev.isSelf) {
                  setTargetIp(dev.ip);
                  showToast(`Hedef seçildi: ${dev.name}`);
                }
              }}
              onRefresh={async () => {
                try {
                  await invoke("start_mdns_service", { port: 45454 });
                  showToast("Ağ taraması yenilendi");
                } catch (err) {
                  showToast(`Tarama hatası: ${String(err)}`);
                }
              }}
              targetIp={targetIp}
              onTargetIpChange={setTargetIp}
              onSendSignal={handleSendSignal}
            />
          ) : (
            <LayoutEditor
              nodes={nodes}
              onNodesChange={setNodes}
              onSyncTopology={handleSyncTopology}
              onWarn={showToast}
            />
          )}

          {toast && (
            <div className="absolute bottom-4 left-1/2 -translate-x-1/2 px-4 py-2 rounded-full text-xs bg-black/80 border border-white/15 backdrop-blur-xl shadow-lg whitespace-nowrap">
              {toast}
            </div>
          )}
        </main>
      </div>
    </div>
  );
}

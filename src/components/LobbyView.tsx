import { motion } from "framer-motion";
import { Monitor, Laptop, Radio, RefreshCw, Square, Wifi, Activity, Search, Power } from "lucide-react";
import { ScreenNode } from "../types";

interface LobbyViewProps {
  devices: ScreenNode[];
  serviceActive: boolean;
  streaming: boolean;
  onStartService: () => void;
  onStopService: () => void;
  onToggleStream: () => void;
  onSelectDevice: (node: ScreenNode) => void;
  onRefresh: () => void;
  targetIp: string;
  onTargetIpChange: (ip: string) => void;
  onSendSignal: () => void;
}

export function LobbyView({
  devices,
  serviceActive,
  streaming,
  onStartService,
  onStopService,
  onToggleStream,
  onSelectDevice,
  onRefresh,
  targetIp,
  onTargetIpChange,
  onSendSignal,
}: LobbyViewProps) {
  const osLabel = (os: ScreenNode["os"]) => {
    if (os === "linux-wayland") return "Linux • Wayland";
    if (os === "linux-x11") return "Linux • X11";
    return "Windows";
  };

  const remoteCount = devices.filter((d) => !d.isSelf).length;

  return (
    <div className="flex flex-col gap-5 p-6 h-full overflow-y-auto">
      <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
        {/* Kart 1: Paylaşım Servisi */}
        <motion.div
          whileHover={{ y: -2 }}
          className="glass-card rounded-2xl p-5 flex flex-col justify-between gap-4 shadow-card"
        >
          <div>
            <div className="flex items-center gap-2 text-sm font-semibold">
              <Wifi className="w-4 h-4 text-sky-400" />
              Paylaşım Servisi
            </div>
            <p className="text-xs text-white/60 mt-1.5 leading-relaxed">
              Yerel ağdaki DesksTogether cihazlarını keşfeder, ekran yerleşimini eşitler ve bağlantı trafiğini yönetir.
            </p>
          </div>
          {serviceActive ? (
            <button
              onClick={onStopService}
              className="w-full py-2.5 rounded-xl text-xs font-semibold flex items-center justify-center gap-2 bg-rose-500/80 hover:bg-rose-500 border border-rose-400/40 transition shadow-sm"
            >
              <Power className="w-3.5 h-3.5" />
              Servisi Durdur
            </button>
          ) : (
            <button
              onClick={onStartService}
              className="w-full py-2.5 rounded-xl text-xs font-semibold bg-sky-500/85 hover:bg-sky-500 text-white transition shadow-sm"
            >
              Servisi Başlat
            </button>
          )}
        </motion.div>

        {/* Kart 2: Bağlantı Testi */}
        <motion.div
          whileHover={{ y: -2 }}
          className="glass-card rounded-2xl p-5 flex flex-col justify-between gap-4 shadow-card"
        >
          <div>
            <div className="flex items-center gap-2 text-sm font-semibold">
              <Activity className="w-4 h-4 text-emerald-400" />
              Bağlantı Testi
            </div>
            <p className="text-xs text-white/60 mt-1.5 leading-relaxed">
              Seçili cihaza tek seferlik sinyal veya canlı imleç aktarımı göndererek bağlantıyı doğrulayın.
            </p>
          </div>
          <div className="flex flex-col gap-2">
            <div className="flex gap-2">
              <input
                value={targetIp}
                onChange={(e) => onTargetIpChange(e.target.value)}
                placeholder="Hedef IP adresi"
                className="flex-1 px-3 py-2 rounded-xl text-xs bg-black/30 border border-white/10 outline-none focus:border-sky-400/60 font-mono"
              />
              <button
                onClick={onSendSignal}
                className="px-3.5 py-2 rounded-xl text-xs font-semibold bg-white/10 hover:bg-white/20 border border-white/10 transition whitespace-nowrap"
              >
                Sinyal Gönder
              </button>
            </div>
            <button
              onClick={onToggleStream}
              className={`w-full py-2 rounded-xl text-xs font-semibold flex items-center justify-center gap-2 border transition ${
                streaming
                  ? "bg-rose-500/80 hover:bg-rose-500 border-rose-400/40"
                  : "bg-emerald-500/75 hover:bg-emerald-500 border-emerald-400/30"
              }`}
            >
              {streaming ? (
                <>
                  <Square className="w-3.5 h-3.5 fill-current" />
                  Testi Durdur
                </>
              ) : (
                <>
                  <Radio className="w-3.5 h-3.5" />
                  Canlı Testi Başlat
                </>
              )}
            </button>
          </div>
        </motion.div>
      </div>

      {/* Cihaz Listesi */}
      <div className="flex flex-col gap-3">
        <div className="flex items-center justify-between">
          <div className="text-xs font-semibold text-white/80">
            Yerel Ağdaki Cihazlar
          </div>
          <button
            onClick={onRefresh}
            className="flex items-center gap-1.5 text-[11px] text-white/60 hover:text-white px-2.5 py-1 rounded-lg hover:bg-white/5 transition"
          >
            <RefreshCw className="w-3 h-3" />
            Yenile
          </button>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-3">
          {devices.map((dev) => {
            const isSelected = targetIp === dev.ip && !dev.isSelf;
            return (
              <motion.button
                key={dev.id}
                whileHover={{ scale: 1.015 }}
                whileTap={{ scale: 0.99 }}
                onClick={() => onSelectDevice(dev)}
                style={{
                  borderColor: isSelected ? dev.color : undefined,
                }}
                className="glass-card rounded-2xl p-4 text-left flex items-start gap-3 shadow-card transition"
              >
                <div
                  className="w-10 h-10 rounded-xl flex items-center justify-center shrink-0"
                  style={{ backgroundColor: `${dev.color}28`, border: `1px solid ${dev.color}66` }}
                >
                  {dev.os === "windows" ? (
                    <Laptop className="w-5 h-5" style={{ color: dev.color }} />
                  ) : (
                    <Monitor className="w-5 h-5" style={{ color: dev.color }} />
                  )}
                </div>
                <div className="min-w-0 flex-1">
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-xs font-semibold truncate">{dev.name}</span>
                    <span
                      className="w-2 h-2 rounded-full shrink-0"
                      style={{ backgroundColor: dev.online !== false ? "#34d399" : "#9ca3af" }}
                    />
                  </div>
                  <div className="text-[11px] text-white/55 mt-0.5">
                    {osLabel(dev.os)} {dev.isSelf ? "• Bu cihaz" : ""}
                  </div>
                  <div className="text-[11px] text-white/40 mt-1 font-mono">
                    {dev.ip} • {dev.width}×{dev.height}
                  </div>
                </div>
              </motion.button>
            );
          })}

          {remoteCount === 0 && (
            <div className="rounded-2xl p-4 border border-dashed border-white/15 bg-white/[0.025] flex items-center gap-3 text-white/50">
              <div className="w-10 h-10 rounded-xl bg-white/5 flex items-center justify-center shrink-0">
                <Search className="w-4 h-4 animate-pulse" />
              </div>
              <div>
                <div className="text-xs font-medium text-white/75">Ağda cihaz aranıyor</div>
                <div className="text-[11px] text-white/45 mt-0.5">
                  {serviceActive
                    ? "Diğer bilgisayarlarda servis başlatıldığında burada görünür."
                    : "Keşfi başlatmak için Servisi Başlat'a tıklayın."}
                </div>
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}

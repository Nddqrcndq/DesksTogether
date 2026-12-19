import { motion } from "framer-motion";
import { Monitor, Laptop, Radio, RefreshCw, Square, Wifi, ArrowUpRight, Search, Power } from "lucide-react";
import { ScreenNode } from "../types";

interface LobbyViewProps {
  devices: ScreenNode[];
  roomActive: boolean;
  streaming: boolean;
  onStartRoom: () => void;
  onStopRoom: () => void;
  onToggleStream: () => void;
  onSelectDevice: (node: ScreenNode) => void;
  onRefresh: () => void;
  targetIp: string;
  onTargetIpChange: (ip: string) => void;
  onSendCursorPing: () => void;
}

export function LobbyView({
  devices,
  roomActive,
  streaming,
  onStartRoom,
  onStopRoom,
  onToggleStream,
  onSelectDevice,
  onRefresh,
  targetIp,
  onTargetIpChange,
  onSendCursorPing,
}: LobbyViewProps) {
  const osLabel = (os: ScreenNode["os"]) => {
    if (os === "linux-wayland") return "Linux • Wayland";
    if (os === "linux-x11") return "Linux • X11";
    return "Windows";
  };

  const remoteCount = devices.filter((d) => !d.isSelf).length;

  return (
    <div className="flex flex-col gap-5 p-6 h-full overflow-y-auto">
      {/* Üst Kontrol Kartları */}
      <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
        <motion.div
          whileHover={{ y: -2 }}
          className="glass-card rounded-2xl p-5 flex flex-col justify-between gap-4 shadow-card"
        >
          <div>
            <div className="flex items-center gap-2 text-sm font-semibold">
              <Wifi className="w-4 h-4 text-sky-400" />
              Oturum
            </div>
            <p className="text-xs text-white/60 mt-1.5 leading-relaxed">
              Yerel ağdaki DesksTogether cihazlarını otomatik keşfeder ve ekran yerleşimini senkronize eder.
            </p>
          </div>
          {roomActive ? (
            <button
              onClick={onStopRoom}
              className="w-full py-2.5 rounded-xl text-xs font-semibold flex items-center justify-center gap-2 bg-rose-500/80 hover:bg-rose-500 border border-rose-400/40 transition shadow-sm"
            >
              <Power className="w-3.5 h-3.5" />
              Oturumu Durdur
            </button>
          ) : (
            <button
              onClick={onStartRoom}
              className="w-full py-2.5 rounded-xl text-xs font-semibold bg-sky-500/85 hover:bg-sky-500 text-white transition shadow-sm"
            >
              Odayı Başlat
            </button>
          )}
        </motion.div>

        <motion.div
          whileHover={{ y: -2 }}
          className="glass-card rounded-2xl p-5 flex flex-col justify-between gap-4 shadow-card"
        >
          <div>
            <div className="flex items-center gap-2 text-sm font-semibold">
              <ArrowUpRight className="w-4 h-4 text-emerald-400" />
              İmleç Bağlantısı
            </div>
            <p className="text-xs text-white/60 mt-1.5 leading-relaxed">
              Hedef IP adresini seçin veya doğrudan girerek canlı imleç aktarımını başlatın.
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
                onClick={onSendCursorPing}
                className="px-3.5 py-2 rounded-xl text-xs font-semibold bg-white/10 hover:bg-white/20 border border-white/10 transition"
              >
                Ping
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
                  Akışı Durdur
                </>
              ) : (
                <>
                  <Radio className="w-3.5 h-3.5" />
                  Canlı Akışı Başlat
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
          {devices.map((dev) => (
            <motion.button
              key={dev.id}
              whileHover={{ scale: 1.015 }}
              whileTap={{ scale: 0.99 }}
              onClick={() => onSelectDevice(dev)}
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
                    style={{ backgroundColor: dev.online ? "#34d399" : "#9ca3af" }}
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
          ))}

          {remoteCount === 0 && (
            <div className="rounded-2xl p-4 border border-dashed border-white/15 bg-white/[0.025] flex items-center gap-3 text-white/50">
              <div className="w-10 h-10 rounded-xl bg-white/5 flex items-center justify-center shrink-0">
                <Search className="w-4 h-4 animate-pulse" />
              </div>
              <div>
                <div className="text-xs font-medium text-white/75">Ağda cihaz aranıyor</div>
                <div className="text-[11px] text-white/45 mt-0.5">
                  {roomActive
                    ? "Diğer bilgisayarlarda DesksTogether açıldığında burada görünür."
                    : "Keşfi başlatmak için Odayı Başlat'a tıklayın."}
                </div>
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}

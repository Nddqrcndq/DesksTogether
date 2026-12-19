import { getCurrentWindow } from "@tauri-apps/api/window";
import { invoke } from "@tauri-apps/api/core";
import { X, Minus, Maximize2 } from "lucide-react";

interface TitleBarProps {
  activeTab: "lobby" | "layout";
  onTabChange: (tab: "lobby" | "layout") => void;
  backendBadge: string;
}

export function TitleBar({ activeTab, onTabChange, backendBadge }: TitleBarProps) {
  const win = getCurrentWindow();

  const handleClose = async () => {
    try {
      await invoke("exit_app");
    } catch {
      await win.close();
    }
  };

  return (
    <header
      data-tauri-drag-region
      className="flex items-center justify-between h-12 px-4 border-b border-white/10 bg-black/20 select-none"
    >
      <div className="flex items-center gap-2 shrink-0">
        <button
          onClick={handleClose}
          aria-label="Kapat"
          className="group w-3.5 h-3.5 rounded-full bg-[#ff5f57] hover:brightness-105 transition flex items-center justify-center"
        >
          <X
            className="w-2.5 h-2.5 text-[#4d0000] opacity-0 group-hover:opacity-100 transition-opacity"
            strokeWidth={3}
          />
        </button>
        <button
          onClick={() => win.minimize()}
          aria-label="Küçült"
          className="group w-3.5 h-3.5 rounded-full bg-[#febc2e] hover:brightness-105 transition flex items-center justify-center"
        >
          <Minus
            className="w-2.5 h-2.5 text-[#5c3d00] opacity-0 group-hover:opacity-100 transition-opacity"
            strokeWidth={3}
          />
        </button>
        <button
          onClick={() => win.toggleMaximize()}
          aria-label="Genişlet"
          className="group w-3.5 h-3.5 rounded-full bg-[#28c840] hover:brightness-105 transition flex items-center justify-center"
        >
          <Maximize2
            className="w-2 h-2 text-[#004d0c] opacity-0 group-hover:opacity-100 transition-opacity"
            strokeWidth={3}
          />
        </button>
      </div>

      {/* Görünüm Geçişi */}
      <div className="flex items-center gap-1 p-1 rounded-xl bg-white/5 border border-white/10 shrink-0">
        {(["lobby", "layout"] as const).map((tab) => (
          <button
            key={tab}
            onClick={() => onTabChange(tab)}
            className={`px-3.5 py-1 rounded-lg text-xs font-medium transition ${
              activeTab === tab
                ? "bg-white/15 text-white shadow-sm"
                : "text-white/60 hover:text-white"
            }`}
          >
            {tab === "lobby" ? "Ana Sayfa" : "Ekran Yerleşimi"}
          </button>
        ))}
      </div>

      <div
        data-tauri-drag-region
        className="flex items-center gap-2 text-[11px] text-white/75 px-2.5 py-1 rounded-full bg-white/5 border border-white/10 shrink-0"
      >
        <span className="w-1.5 h-1.5 rounded-full bg-emerald-400" />
        <span>{backendBadge}</span>
      </div>
    </header>
  );
}

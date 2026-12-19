import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { RemoteCursor } from "./types";

interface TrackedCursor extends RemoteCursor {
  lastSeen: number;
}

const STALE_MS = 2500;

export default function Overlay() {
  const [cursors, setCursors] = useState<Record<string, TrackedCursor>>({});

  useEffect(() => {
    const unlistenMove = listen<RemoteCursor>("remote-cursor", (event) => {
      const c = event.payload;
      setCursors((prev) => ({
        ...prev,
        [c.node_id]: { ...c, lastSeen: Date.now() },
      }));
    });

    const unlistenClear = listen<string | null>("remote-cursor-clear", (event) => {
      const targetId = event.payload;
      if (!targetId) {
        setCursors({});
      } else {
        setCursors((prev) => {
          const next = { ...prev };
          delete next[targetId];
          return next;
        });
      }
    });

    const timer = window.setInterval(() => {
      const now = Date.now();
      setCursors((prev) => {
        let changed = false;
        const next: Record<string, TrackedCursor> = {};
        for (const [id, cur] of Object.entries(prev)) {
          if (now - cur.lastSeen < STALE_MS) {
            next[id] = cur;
          } else {
            changed = true;
          }
        }
        return changed ? next : prev;
      });
    }, 500);

    return () => {
      unlistenMove.then((fn) => fn());
      unlistenClear.then((fn) => fn());
      window.clearInterval(timer);
    };
  }, []);

  return (
    <div className="fixed inset-0 pointer-events-none overflow-hidden bg-transparent">
      {Object.values(cursors).map((cursor) => (
        <div
          key={cursor.node_id}
          style={{
            transform: `translate3d(${cursor.x}px, ${cursor.y}px, 0)`,
          }}
          className="absolute top-0 left-0 will-change-transform flex items-start gap-1"
        >
          <svg
            width="22"
            height="22"
            viewBox="0 0 24 24"
            fill={cursor.color}
            className="drop-shadow-[0_2px_6px_rgba(0,0,0,0.55)]"
          >
            <path
              d="M4 2L20 12L12.5 14L9.5 21.5L4 2Z"
              stroke="rgba(255,255,255,0.9)"
              strokeWidth="1.5"
              strokeLinejoin="round"
            />
          </svg>
          <span
            style={{ backgroundColor: cursor.color }}
            className="mt-4 px-2 py-0.5 rounded-full text-[11px] font-semibold text-white shadow-md whitespace-nowrap"
          >
            {cursor.name}
          </span>
        </div>
      ))}
    </div>
  );
}

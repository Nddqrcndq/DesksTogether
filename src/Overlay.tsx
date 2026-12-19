import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { RemoteCursor } from "./types";

export default function Overlay() {
  const [cursors, setCursors] = useState<Record<string, RemoteCursor>>({});

  useEffect(() => {
    const unlistenPromise = listen<RemoteCursor>("remote-cursor", (event) => {
      const c = event.payload;
      setCursors((prev) => ({ ...prev, [c.node_id]: c }));
    });
    return () => {
      unlistenPromise.then((fn) => fn());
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

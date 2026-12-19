import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { RemoteCursor } from "./types";

interface TrackedCursor extends RemoteCursor {
  lastSeen: number;
  fading: boolean;
}

const STALE_MS = 2500;
const FADE_MS = 500;

export default function Overlay() {
  const [cursors, setCursors] = useState<Record<string, TrackedCursor>>({});
  const [cursorHidden, setCursorHidden] = useState(false);

  useEffect(() => {
    const unlistenMove = listen<RemoteCursor>("remote-cursor", (event) => {
      const c = event.payload;
      setCursors((prev) => ({
        ...prev,
        [c.node_id]: { ...c, lastSeen: Date.now(), fading: false },
      }));
    });

    const unlistenClear = listen<string | null>("remote-cursor-clear", (event) => {
      const targetId = event.payload;
      if (!targetId) {
        setCursors((prev) => {
          const next: Record<string, TrackedCursor> = {};
          for (const [id, cur] of Object.entries(prev)) {
            next[id] = { ...cur, fading: true, lastSeen: Date.now() - STALE_MS };
          }
          return next;
        });
      } else {
        setCursors((prev) => {
          if (!prev[targetId]) return prev;
          return {
            ...prev,
            [targetId]: { ...prev[targetId], fading: true, lastSeen: Date.now() - STALE_MS },
          };
        });
      }
    });

    const unlistenHide = listen<boolean>("local-cursor-hidden", (event) => {
      setCursorHidden(Boolean(event.payload));
    });

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        invoke("release_remote_control").catch(() => {});
      }
    };
    window.addEventListener("keydown", onKeyDown);

    const timer = window.setInterval(() => {
      const now = Date.now();
      setCursors((prev) => {
        let changed = false;
        const next: Record<string, TrackedCursor> = {};
        for (const [id, cur] of Object.entries(prev)) {
          const age = now - cur.lastSeen;
          if (age >= STALE_MS + FADE_MS) {
            changed = true;
            continue;
          }
          if (age >= STALE_MS && !cur.fading) {
            next[id] = { ...cur, fading: true };
            changed = true;
          } else {
            next[id] = cur;
          }
        }
        return changed ? next : prev;
      });
    }, 150);

    return () => {
      unlistenMove.then((fn) => fn());
      unlistenClear.then((fn) => fn());
      unlistenHide.then((fn) => fn());
      window.removeEventListener("keydown", onKeyDown);
      window.clearInterval(timer);
    };
  }, []);

  return (
    <div
      style={{ cursor: cursorHidden ? "none" : "default" }}
      className={`fixed inset-0 overflow-hidden bg-transparent ${
        cursorHidden ? "pointer-events-auto" : "pointer-events-none"
      }`}
    >
      {Object.values(cursors).map((cursor) => (
        <div
          key={cursor.node_id}
          style={{
            transform: `translate3d(${cursor.x}px, ${cursor.y}px, 0)`,
            opacity: cursor.fading ? 0 : 1,
            transition: `opacity ${FADE_MS}ms ease-out`,
          }}
          className="absolute top-0 left-0 will-change-transform flex items-start gap-1 pointer-events-none"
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

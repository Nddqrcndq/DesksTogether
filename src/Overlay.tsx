import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { RemoteCursor } from "./types";

interface TrackedCursor extends RemoteCursor {
  lastSeen: number;
  fading: boolean;
}

const STALE_MS = 2500;
const FADE_MS = 500;

const CODE_TO_EVDEV: Record<string, number> = {
  Escape: 1,
  Digit1: 2, Digit2: 3, Digit3: 4, Digit4: 5, Digit5: 6,
  Digit6: 7, Digit7: 8, Digit8: 9, Digit9: 10, Digit0: 11,
  Minus: 12, Equal: 13, Backspace: 14, Tab: 15,
  KeyQ: 16, KeyW: 17, KeyE: 18, KeyR: 19, KeyT: 20,
  KeyY: 21, KeyU: 22, KeyI: 23, KeyO: 24, KeyP: 25,
  Enter: 28, ControlLeft: 29,
  KeyA: 30, KeyS: 31, KeyD: 32, KeyF: 33, KeyG: 34,
  KeyH: 35, KeyJ: 36, KeyK: 37, KeyL: 38,
  ShiftLeft: 42,
  KeyZ: 44, KeyX: 45, KeyC: 46, KeyV: 47, KeyB: 48,
  KeyN: 49, KeyM: 50,
  ShiftRight: 54, AltLeft: 56, Space: 57, CapsLock: 58,
  F1: 59, F2: 60, F3: 61, F4: 62, F5: 63,
  F6: 64, F7: 65, F8: 66, F9: 67, F10: 68,
  F11: 87, F12: 88,
  ControlRight: 97, AltRight: 100,
  ArrowUp: 103, ArrowLeft: 105, ArrowRight: 106, ArrowDown: 108,
  Delete: 111, MetaLeft: 125,
};

function domBtnToKvm(btn: number): number {
  if (btn === 0) return 1; // Left
  if (btn === 1) return 2; // Middle
  if (btn === 2) return 3; // Right
  return 1;
}

export default function Overlay() {
  const [cursors, setCursors] = useState<Record<string, TrackedCursor>>({});
  const [cursorHidden, setCursorHidden] = useState(false);
  const captureRef = useRef<HTMLDivElement | null>(null);
  const lastClientRef = useRef<{ x: number; y: number } | null>(null);
  const accumRef = useRef<{ dx: number; dy: number }>({ dx: 0, dy: 0 });
  const rafRef = useRef<number | null>(null);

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
      const hide = Boolean(event.payload);
      setCursorHidden(hide);
      lastClientRef.current = null;
      accumRef.current = { dx: 0, dy: 0 };
      if (!hide && document.pointerLockElement) {
        document.exitPointerLock?.();
      }
    });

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
      window.clearInterval(timer);
      if (rafRef.current !== null) cancelAnimationFrame(rafRef.current);
    };
  }, []);

  useEffect(() => {
    if (!cursorHidden) return;

    const flushDelta = () => {
      rafRef.current = null;
      const { dx, dy } = accumRef.current;
      accumRef.current = { dx: 0, dy: 0 };
      if (dx !== 0 || dy !== 0) {
        invoke("send_remote_move_delta", { dx, dy }).catch(() => {});
      }
    };

    const onPointerMove = (e: MouseEvent) => {
      let dx = 0;
      let dy = 0;
      if (document.pointerLockElement) {
        dx = e.movementX || 0;
        dy = e.movementY || 0;
      } else {
        if (lastClientRef.current) {
          dx = e.clientX - lastClientRef.current.x;
          dy = e.clientY - lastClientRef.current.y;
        }
        lastClientRef.current = { x: e.clientX, y: e.clientY };
      }
      if (dx === 0 && dy === 0) return;
      accumRef.current.dx += dx;
      accumRef.current.dy += dy;
      if (rafRef.current === null) {
        rafRef.current = requestAnimationFrame(flushDelta);
      }
    };

    const onMouseDown = (e: MouseEvent) => {
      e.preventDefault();
      if (!document.pointerLockElement && captureRef.current?.requestPointerLock) {
        try {
          captureRef.current.requestPointerLock();
        } catch {}
      }
      invoke("send_remote_click", {
        button: domBtnToKvm(e.button),
        pressed: true,
      }).catch(() => {});
    };

    const onMouseUp = (e: MouseEvent) => {
      e.preventDefault();
      invoke("send_remote_click", {
        button: domBtnToKvm(e.button),
        pressed: false,
      }).catch(() => {});
    };

    const onContextMenu = (e: MouseEvent) => {
      e.preventDefault();
    };

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        invoke("release_remote_control").catch(() => {});
        return;
      }
      const code = CODE_TO_EVDEV[e.code];
      if (code) {
        e.preventDefault();
        invoke("send_remote_key", { keycode: code, pressed: true }).catch(() => {});
      }
    };

    const onKeyUp = (e: KeyboardEvent) => {
      const code = CODE_TO_EVDEV[e.code];
      if (code) {
        e.preventDefault();
        invoke("send_remote_key", { keycode: code, pressed: false }).catch(() => {});
      }
    };

    // Request pointer lock cleanly for infinite drift-free relative motion
    if (captureRef.current?.requestPointerLock) {
      try {
        captureRef.current.requestPointerLock();
      } catch {}
    }

    window.addEventListener("mousemove", onPointerMove);
    window.addEventListener("mousedown", onMouseDown);
    window.addEventListener("mouseup", onMouseUp);
    window.addEventListener("contextmenu", onContextMenu);
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("keyup", onKeyUp);

    return () => {
      window.removeEventListener("mousemove", onPointerMove);
      window.removeEventListener("mousedown", onMouseDown);
      window.removeEventListener("mouseup", onMouseUp);
      window.removeEventListener("contextmenu", onContextMenu);
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("keyup", onKeyUp);
      if (rafRef.current !== null) {
        cancelAnimationFrame(rafRef.current);
        rafRef.current = null;
      }
    };
  }, [cursorHidden]);

  return (
    <div
      ref={captureRef}
      style={{ cursor: cursorHidden ? "none" : "default" }}
      className={`fixed inset-0 overflow-hidden bg-transparent select-none ${
        cursorHidden ? "pointer-events-auto" : "pointer-events-none"
      }`}
    >
      {cursorHidden && (
        <div className="fixed top-4 left-1/2 -translate-x-1/2 px-3 py-1 rounded-full bg-black/60 text-white/90 text-xs font-medium backdrop-blur-md pointer-events-none select-none shadow-lg">
          Uzak kontrol aktif • Çıkmak için Esc
        </div>
      )}
      {Object.values(cursors).map((cursor) => {
        const px = cursor.nx !== undefined ? cursor.nx * window.innerWidth : cursor.x;
        const py = cursor.ny !== undefined ? cursor.ny * window.innerHeight : cursor.y;
        return (
        <div
          key={cursor.node_id}
          style={{
            transform: `translate3d(${px}px, ${py}px, 0)`,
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
        );
      })}
    </div>
  );
}

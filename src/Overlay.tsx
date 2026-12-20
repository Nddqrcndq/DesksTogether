import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { RemoteCursor } from "./types";

interface TrackedCursor extends RemoteCursor {
  lastSeen: number;
  fading: boolean;
}

const STALE_MS = 2500;
const FADE_MS = 450;

const CODE_TO_EVDEV: Record<string, number> = {
  Escape: 1,
  Digit1: 2, Digit2: 3, Digit3: 4, Digit4: 5, Digit5: 6,
  Digit6: 7, Digit7: 8, Digit8: 9, Digit9: 10, Digit0: 11,
  Minus: 12, Equal: 13, Backspace: 14, Tab: 15,
  KeyQ: 16, KeyW: 17, KeyE: 18, KeyR: 19, KeyT: 20,
  KeyY: 21, KeyU: 22, KeyI: 23, KeyO: 24, KeyP: 25,
  BracketLeft: 26, BracketRight: 27, Enter: 28, ControlLeft: 29,
  KeyA: 30, KeyS: 31, KeyD: 32, KeyF: 33, KeyG: 34,
  KeyH: 35, KeyJ: 36, KeyK: 37, KeyL: 38,
  Semicolon: 39, Quote: 40, Backquote: 41, ShiftLeft: 42, Backslash: 43,
  KeyZ: 44, KeyX: 45, KeyC: 46, KeyV: 47, KeyB: 48,
  KeyN: 49, KeyM: 50,
  Comma: 51, Period: 52, Slash: 53, ShiftRight: 54,
  NumpadMultiply: 55, AltLeft: 56, Space: 57, CapsLock: 58,
  F1: 59, F2: 60, F3: 61, F4: 62, F5: 63,
  F6: 64, F7: 65, F8: 66, F9: 67, F10: 68,
  NumLock: 69, ScrollLock: 70,
  Numpad7: 71, Numpad8: 72, Numpad9: 73, NumpadSubtract: 74,
  Numpad4: 75, Numpad5: 76, Numpad6: 77, NumpadAdd: 78,
  Numpad1: 79, Numpad2: 80, Numpad3: 81, Numpad0: 82, NumpadDecimal: 83,
  IntlBackslash: 86, F11: 87, F12: 88,
  NumpadEnter: 96, ControlRight: 97, NumpadDivide: 98,
  PrintScreen: 99, AltRight: 100,
  Home: 102, ArrowUp: 103, PageUp: 104,
  ArrowLeft: 105, ArrowRight: 106,
  End: 107, ArrowDown: 108, PageDown: 109,
  Insert: 110, Delete: 111, Pause: 119,
  MetaLeft: 125, MetaRight: 126, ContextMenu: 127,
};

function domBtnToKvm(btn: number): number | null {
  if (btn === 0) return 1; // Left
  if (btn === 1) return 2; // Middle
  if (btn === 2) return 3; // Right
  return null;
}

export default function Overlay() {
  const [cursors, setCursors] = useState<Record<string, TrackedCursor>>({});
  const [cursorHidden, setCursorHidden] = useState(false);
  const captureRef = useRef<HTMLDivElement | null>(null);
  const lastClientRef = useRef<{ x: number; y: number } | null>(null);
  const accumRef = useRef<{ dx: number; dy: number }>({ dx: 0, dy: 0 });
  const rafRef = useRef<number | null>(null);
  const heldKeysRef = useRef<Set<number>>(new Set());

  const releaseAllLocalHeld = () => {
    const held = heldKeysRef.current;
    if (held.size === 0) return;
    for (const kc of Array.from(held)) {
      invoke("send_remote_key", { keycode: kc, pressed: false }).catch(() => {});
    }
    held.clear();
  };

  useEffect(() => {
    document.documentElement.style.backgroundColor = "rgba(0,0,0,0)";
    document.body.style.backgroundColor = "rgba(0,0,0,0)";

    const unlistenMove = listen<RemoteCursor>("remote-cursor", (event) => {
      const c = event.payload;
      const key = (c.node_id || "").trim().toLowerCase();
      if (!key) return;
      setCursors((prev) => ({
        ...prev,
        [key]: { ...c, node_id: key, lastSeen: Date.now(), fading: false },
      }));
    });

    const unlistenClear = listen<string | null>("remote-cursor-clear", (event) => {
      const targetId = event.payload ? event.payload.trim().toLowerCase() : null;
      if (!targetId) {
        setCursors({});
      } else {
        setCursors((prev) => {
          if (!prev[targetId]) return prev;
          const next = { ...prev };
          delete next[targetId];
          return next;
        });
      }
    });

    const unlistenHide = listen<boolean>("local-cursor-hidden", (event) => {
      const hide = Boolean(event.payload);
      setCursorHidden(hide);
      lastClientRef.current = null;
      accumRef.current = { dx: 0, dy: 0 };
      if (!hide) {
        releaseAllLocalHeld();
        if (document.pointerLockElement) {
          document.exitPointerLock?.();
        }
      }
    });

    const unlistenReset = listen<boolean>("local-capture-reset", () => {
      lastClientRef.current = null;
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
      unlistenReset.then((fn) => fn());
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
          if (Math.abs(dx) > 450 || Math.abs(dy) > 450) {
            lastClientRef.current = { x: e.clientX, y: e.clientY };
            return;
          }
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
      e.stopPropagation();
      const btn = domBtnToKvm(e.button);
      if (btn === null) return;
      invoke("send_remote_click", { button: btn, pressed: true }).catch(() => {});
    };

    const onMouseUp = (e: MouseEvent) => {
      e.preventDefault();
      e.stopPropagation();
      const btn = domBtnToKvm(e.button);
      if (btn === null) return;
      invoke("send_remote_click", { button: btn, pressed: false }).catch(() => {});
    };

    const onContextMenu = (e: MouseEvent) => {
      e.preventDefault();
      e.stopPropagation();
    };

    const onKeyDown = (e: KeyboardEvent) => {
      const hasModifier = e.ctrlKey || e.altKey || e.shiftKey || e.metaKey;
      // Plain Esc acts as instant emergency return; combos like Ctrl+Shift+Esc forward to remote!
      if (e.code === "Escape" && !hasModifier) {
        e.preventDefault();
        releaseAllLocalHeld();
        invoke("release_remote_control").catch(() => {});
        return;
      }

      const code = CODE_TO_EVDEV[e.code];
      if (!code) return;
      e.preventDefault();
      e.stopPropagation();

      // Avoid spamming duplicate keydown repeats for modifiers
      const isModifier =
        code === 29 || code === 97 || code === 42 || code === 54 ||
        code === 56 || code === 100 || code === 125 || code === 126;
      if (isModifier && heldKeysRef.current.has(code)) {
        return;
      }

      heldKeysRef.current.add(code);
      invoke("send_remote_key", { keycode: code, pressed: true }).catch(() => {});
    };

    const onKeyUp = (e: KeyboardEvent) => {
      const code = CODE_TO_EVDEV[e.code];
      if (!code) return;
      e.preventDefault();
      e.stopPropagation();
      heldKeysRef.current.delete(code);
      invoke("send_remote_key", { keycode: code, pressed: false }).catch(() => {});
    };

    const onBlur = () => {
      releaseAllLocalHeld();
    };

    window.addEventListener("mousemove", onPointerMove);
    window.addEventListener("mousedown", onMouseDown);
    window.addEventListener("mouseup", onMouseUp);
    window.addEventListener("contextmenu", onContextMenu);
    window.addEventListener("keydown", onKeyDown, true);
    window.addEventListener("keyup", onKeyUp, true);
    window.addEventListener("blur", onBlur);

    return () => {
      releaseAllLocalHeld();
      window.removeEventListener("mousemove", onPointerMove);
      window.removeEventListener("mousedown", onMouseDown);
      window.removeEventListener("mouseup", onMouseUp);
      window.removeEventListener("contextmenu", onContextMenu);
      window.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("keyup", onKeyUp, true);
      window.removeEventListener("blur", onBlur);
      if (rafRef.current !== null) {
        cancelAnimationFrame(rafRef.current);
        rafRef.current = null;
      }
    };
  }, [cursorHidden]);

  return (
    <div
      ref={captureRef}
      style={{
        cursor: cursorHidden ? "none" : "default",
        backgroundColor: "rgba(0,0,0,0)",
      }}
      className={`fixed inset-0 overflow-hidden select-none ${
        cursorHidden ? "pointer-events-auto" : "pointer-events-none"
      }`}
    >
      {cursorHidden && (
        <div className="fixed top-4 left-1/2 -translate-x-1/2 px-3 py-1 rounded-full bg-black/60 text-white/90 text-xs font-medium pointer-events-none select-none shadow-lg">
          Uzak kontrol aktif • Çıkmak için Esc
        </div>
      )}
      {Object.values(cursors).map((cursor) => {
        const px = cursor.nx !== undefined ? Math.round(cursor.nx * window.innerWidth) : Math.round(cursor.x);
        const py = cursor.ny !== undefined ? Math.round(cursor.ny * window.innerHeight) : Math.round(cursor.y);
        return (
          <div
            key={cursor.node_id}
            style={{
              left: `${px}px`,
              top: `${py}px`,
              opacity: cursor.fading ? 0 : 1,
              transition: `opacity ${FADE_MS}ms ease-out`,
            }}
            className="fixed flex items-start gap-1 pointer-events-none"
          >
            <svg width="22" height="22" viewBox="0 0 24 24" fill={cursor.color}>
              <path
                d="M4 2L20 12L12.5 14L9.5 21.5L4 2Z"
                stroke="rgba(255,255,255,0.95)"
                strokeWidth="1.5"
                strokeLinejoin="round"
              />
            </svg>
            <span
              style={{ backgroundColor: cursor.color }}
              className="mt-4 px-2 py-0.5 rounded-full text-[11px] font-semibold text-white whitespace-nowrap"
            >
              {cursor.name}
            </span>
          </div>
        );
      })}
    </div>
  );
}

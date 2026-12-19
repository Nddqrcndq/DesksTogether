import React, { useEffect, useMemo, useRef, useState } from "react";
import { motion } from "framer-motion";
import { Monitor, Laptop, Save } from "lucide-react";
import { ScreenNode } from "../types";

interface LayoutEditorProps {
  nodes: ScreenNode[];
  onNodesChange: (nodes: ScreenNode[]) => void;
  onSyncTopology: () => void;
  onWarn: (msg: string) => void;
}

const GRID = 20;
const CARD_W = 200;
const CARD_H = 120;
const MAGNET = 24;
const PADDING = GRID; // 1 snap boşluk payı

const snapToGrid = (v: number) => Math.round(v / GRID) * GRID;

const rectsOverlap = (ax: number, ay: number, bx: number, by: number) =>
  ax < bx + CARD_W && ax + CARD_W > bx && ay < by + CARD_H && ay + CARD_H > by;

const edgesTouch = (ax: number, ay: number, bx: number, by: number) => {
  const touchHorizontal =
    (ax + CARD_W === bx || bx + CARD_W === ax) && ay < by + CARD_H && ay + CARD_H > by;
  const touchVertical =
    (ay + CARD_H === by || by + CARD_H === ay) && ax < bx + CARD_W && ax + CARD_W > bx;
  return touchHorizontal || touchVertical;
};

const isLayoutConnected = (items: ScreenNode[]) => {
  if (items.length <= 1) return true;
  const visited = new Set<string>();
  const stack = [items[0].id];
  visited.add(items[0].id);

  while (stack.length > 0) {
    const curId = stack.pop()!;
    const cur = items.find((n) => n.id === curId);
    if (!cur) continue;
    for (const other of items) {
      if (visited.has(other.id)) continue;
      if (edgesTouch(cur.gridX, cur.gridY, other.gridX, other.gridY)) {
        visited.add(other.id);
        stack.push(other.id);
      }
    }
  }
  return visited.size === items.length;
};

export function LayoutEditor({ nodes, onNodesChange, onSyncTopology, onWarn }: LayoutEditorProps) {
  const canvasRef = useRef<HTMLDivElement>(null);
  const [canvasSize, setCanvasSize] = useState({ width: 900, height: 480 });
  const [dragState, setDragState] = useState<{
    id: string;
    startPointerX: number;
    startPointerY: number;
    startNodeX: number;
    startNodeY: number;
    liveX: number;
    liveY: number;
    guideX: number | null;
    guideY: number | null;
    invalid: boolean;
  } | null>(null);

  // Tuval boyutunu dinamik izle (pencere büyütme / tam ekran)
  useEffect(() => {
    const el = canvasRef.current;
    if (!el) return;
    const update = () => {
      const r = el.getBoundingClientRect();
      if (r.width > 0 && r.height > 0) {
        setCanvasSize({ width: r.width, height: r.height });
      }
    };
    update();
    const ro = new ResizeObserver(update);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // Tüm kartların sınır kutusunu hesapla → merkeze al ve gerekirse küçült
  const viewport = useMemo(() => {
    if (nodes.length === 0) {
      return { scale: 1, offsetX: 0, offsetY: 0 };
    }
    const minX = Math.min(...nodes.map((n) => n.gridX));
    const minY = Math.min(...nodes.map((n) => n.gridY));
    const maxX = Math.max(...nodes.map((n) => n.gridX + CARD_W));
    const maxY = Math.max(...nodes.map((n) => n.gridY + CARD_H));

    const boxW = Math.max(CARD_W, maxX - minX);
    const boxH = Math.max(CARD_H, maxY - minY);
    const availW = Math.max(CARD_W, canvasSize.width - PADDING * 2);
    const availH = Math.max(CARD_H, canvasSize.height - PADDING * 2);

    const scale = Math.min(1, availW / boxW, availH / boxH);
    const scaledW = boxW * scale;
    const scaledH = boxH * scale;
    const offsetX = (canvasSize.width - scaledW) / 2 - minX * scale;
    const offsetY = (canvasSize.height - scaledH) / 2 - minY * scale;

    return { scale, offsetX, offsetY };
  }, [nodes, canvasSize]);

  const computeSnappedPos = (id: string, rawX: number, rawY: number) => {
    const others = nodes.filter((n) => n.id !== id);
    let x = snapToGrid(rawX);
    let y = snapToGrid(rawY);
    let guideX: number | null = null;
    let guideY: number | null = null;

    for (const o of others) {
      const xCandidates: Array<[number, number]> = [
        [o.gridX + CARD_W, o.gridX + CARD_W],
        [o.gridX - CARD_W, o.gridX],
        [o.gridX, o.gridX],
      ];
      for (const [targetX, gX] of xCandidates) {
        if (Math.abs(rawX - targetX) <= MAGNET) {
          x = targetX;
          guideX = gX;
          break;
        }
      }

      const yCandidates: Array<[number, number]> = [
        [o.gridY + CARD_H, o.gridY + CARD_H],
        [o.gridY - CARD_H, o.gridY],
        [o.gridY, o.gridY],
      ];
      for (const [targetY, gY] of yCandidates) {
        if (Math.abs(rawY - targetY) <= MAGNET) {
          y = targetY;
          guideY = gY;
          break;
        }
      }
    }

    const overlaps = others.some((o) => rectsOverlap(x, y, o.gridX, o.gridY));
    const candidateNodes = nodes.map((n) => (n.id === id ? { ...n, gridX: x, gridY: y } : n));
    const connected = isLayoutConnected(candidateNodes);

    return { x, y, guideX, guideY, invalid: overlaps || !connected };
  };

  const handlePointerDown = (e: React.PointerEvent<HTMLDivElement>, node: ScreenNode) => {
    e.currentTarget.setPointerCapture(e.pointerId);
    setDragState({
      id: node.id,
      startPointerX: e.clientX,
      startPointerY: e.clientY,
      startNodeX: node.gridX,
      startNodeY: node.gridY,
      liveX: node.gridX,
      liveY: node.gridY,
      guideX: null,
      guideY: null,
      invalid: false,
    });
  };

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!dragState) return;
    const dx = (e.clientX - dragState.startPointerX) / viewport.scale;
    const dy = (e.clientY - dragState.startPointerY) / viewport.scale;
    const snapped = computeSnappedPos(dragState.id, dragState.startNodeX + dx, dragState.startNodeY + dy);

    setDragState((prev) =>
      prev
        ? {
            ...prev,
            liveX: snapped.x,
            liveY: snapped.y,
            guideX: snapped.guideX,
            guideY: snapped.guideY,
            invalid: snapped.invalid,
          }
        : null
    );
  };

  const handlePointerUp = (e: React.PointerEvent<HTMLDivElement>) => {
    if (!dragState) return;
    e.currentTarget.releasePointerCapture(e.pointerId);
    const { id, liveX, liveY } = dragState;
    setDragState(null);

    const others = nodes.filter((n) => n.id !== id);
    if (others.some((o) => rectsOverlap(liveX, liveY, o.gridX, o.gridY))) {
      onWarn("Ekranlar üst üste binemez; kart önceki konumuna alındı.");
      return;
    }

    const candidateNodes = nodes.map((n) => (n.id === id ? { ...n, gridX: liveX, gridY: liveY } : n));
    if (!isLayoutConnected(candidateNodes)) {
      onWarn("Ekranlar arasında boşluk bırakılamaz; kart önceki konumuna alındı.");
      return;
    }

    // Her yerleşimden sonra koordinatları sıfır tabanına normalleştir (temiz merkezleme)
    const minX = Math.min(...candidateNodes.map((n) => n.gridX));
    const minY = Math.min(...candidateNodes.map((n) => n.gridY));
    onNodesChange(
      candidateNodes.map((n) => ({
        ...n,
        gridX: n.gridX - minX,
        gridY: n.gridY - minY,
      }))
    );
  };

  return (
    <div className="flex flex-col h-full p-5 gap-3">
      <div className="flex items-center justify-between">
        <div>
          <h2 className="text-sm font-semibold">Ekran Yerleşimi</h2>
          <p className="text-[11px] text-white/55">
            Ekranları kenar kenara bitişik olacak şekilde fiziksel düzeninize göre hizalayın.
          </p>
        </div>
        <button
          onClick={onSyncTopology}
          className="flex items-center gap-1.5 px-3.5 py-2 rounded-xl text-xs font-semibold bg-sky-500/85 hover:bg-sky-500 transition"
        >
          <Save className="w-3.5 h-3.5" />
          Yerleşimi Eşitle
        </button>
      </div>

      <div
        ref={canvasRef}
        className="relative flex-1 rounded-2xl border border-white/10 bg-black/25 dot-grid overflow-hidden"
      >
        {/* Dinamik Merkezlenen ve Ölçeklenen Sahne */}
        <div
          style={{
            transform: `translate3d(${viewport.offsetX}px, ${viewport.offsetY}px, 0) scale(${viewport.scale})`,
            transformOrigin: "0 0",
          }}
          className="absolute inset-0 will-change-transform"
        >
          {dragState?.guideX !== null && dragState?.guideX !== undefined && (
            <div
              style={{ left: dragState.guideX, top: -1000, bottom: -1000 }}
              className={`absolute w-px pointer-events-none z-10 ${
                dragState.invalid ? "bg-rose-400/80" : "bg-sky-400/70"
              }`}
            />
          )}
          {dragState?.guideY !== null && dragState?.guideY !== undefined && (
            <div
              style={{ top: dragState.guideY, left: -1000, right: -1000 }}
              className={`absolute h-px pointer-events-none z-10 ${
                dragState.invalid ? "bg-rose-400/80" : "bg-sky-400/70"
              }`}
            />
          )}

          {nodes.map((node) => {
            const isDragging = dragState?.id === node.id;
            const x = isDragging ? dragState.liveX : node.gridX;
            const y = isDragging ? dragState.liveY : node.gridY;
            const isInvalid = isDragging && dragState.invalid;

            return (
              <motion.div
                key={node.id}
                onPointerDown={(e) => handlePointerDown(e, node)}
                onPointerMove={handlePointerMove}
                onPointerUp={handlePointerUp}
                animate={{ x, y, scale: isDragging ? 1.03 : 1 }}
                transition={
                  isDragging
                    ? { type: "tween", duration: 0.04 }
                    : { type: "spring", stiffness: 480, damping: 34 }
                }
                style={{
                  width: CARD_W,
                  height: CARD_H,
                  zIndex: isDragging ? 20 : 10,
                  borderColor: isInvalid ? "#fb7185" : isDragging ? node.color : `${node.color}88`,
                  boxShadow: isInvalid
                    ? "0 20px 44px rgba(244,63,94,0.32)"
                    : isDragging
                    ? `0 20px 44px ${node.color}38`
                    : "0 10px 26px rgba(0,0,0,0.35)",
                }}
                className="absolute top-0 left-0 cursor-grab active:cursor-grabbing rounded-2xl border bg-[#1c1c22]/90 backdrop-blur-xl p-3.5 flex flex-col justify-between touch-none"
              >
                <div className="flex items-center justify-between">
                  <div className="flex items-center gap-2 min-w-0">
                    {node.os === "windows" ? (
                      <Laptop className="w-4 h-4 shrink-0" style={{ color: node.color }} />
                    ) : (
                      <Monitor className="w-4 h-4 shrink-0" style={{ color: node.color }} />
                    )}
                    <span className="text-xs font-semibold truncate">{node.name}</span>
                  </div>
                  <span
                    className="w-2.5 h-2.5 rounded-full shrink-0"
                    style={{ backgroundColor: node.color }}
                  />
                </div>

                <div className="flex flex-col gap-0.5">
                  <div className="text-[11px] text-white/60 font-mono">
                    {node.width} × {node.height}
                  </div>
                  <div className="flex items-center justify-between text-[10px] text-white/40">
                    <span className="font-mono">{node.ip}</span>
                    <span>{node.isSelf ? "Bu cihaz" : "Uzak"}</span>
                  </div>
                </div>
              </motion.div>
            );
          })}
        </div>
      </div>
    </div>
  );
}

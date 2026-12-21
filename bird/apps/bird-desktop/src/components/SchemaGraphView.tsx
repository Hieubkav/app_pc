import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowUpRight,
  KeyRound,
  Link2,
  Maximize2,
  Minus,
  Plus,
  RotateCcw,
  Search,
  Table2,
} from "lucide-react";
import type { DatabaseSchemaGraph, SchemaRelationEdge, SchemaTableNode } from "../lib/types";

interface Props {
  graph: DatabaseSchemaGraph;
  selectedTable: string | null;
  onSelectTable: (table: string) => void;
  onOpenTableData: (table: string) => void;
}

interface NodePos {
  x: number;
  y: number;
  w: number;
  h: number;
  accent: string;
}

interface ClusterBox {
  id: string;
  label: string;
  x: number;
  y: number;
  w: number;
  h: number;
  tableNames: string[];
  accent: string;
}

const NODE_W = 240;
const HEADER_H = 36;
const ROW_H = 24;
const MAX_VISIBLE_COLS = 8;

function estimateNodeHeight(t: SchemaTableNode): number {
  const shown = Math.min(t.columns.length, MAX_VISIBLE_COLS);
  const hasMore = t.columns.length > MAX_VISIBLE_COLS ? 1 : 0;
  return HEADER_H + (shown + hasMore) * ROW_H + 12;
}

const CLUSTER_ACCENTS = [
  "#0f4c81", // Deep Ocean Blue
  "#0f6b5b", // Deep Emerald Teal
  "#3730a3", // Deep Indigo
  "#9a3412", // Deep Terracotta
  "#6b21a8", // Deep Plum
  "#1e293b", // Deep Slate
];

const STANDALONE_ACCENT = "#334155";

function computeLayout(
  tables: SchemaTableNode[],
  edges: SchemaRelationEdge[],
  autoGroup: boolean
): { positions: Record<string, NodePos>; clusters: ClusterBox[] } {
  const positions: Record<string, NodePos> = {};
  const clusters: ClusterBox[] = [];
  const tableByName = new Map(tables.map((t) => [t.name, t]));

  if (!autoGroup) {
    const cols = Math.max(3, Math.ceil(Math.sqrt(tables.length)));
    const gapX = 64;
    const gapY = 48;
    const colHeights = new Array<number>(cols).fill(44);
    tables.forEach((t, idx) => {
      const c = idx % cols;
      const h = estimateNodeHeight(t);
      positions[t.name] = {
        x: 44 + c * (NODE_W + gapX),
        y: colHeights[c],
        w: NODE_W,
        h,
        accent: CLUSTER_ACCENTS[0],
      };
      colHeights[c] += h + gapY;
    });
    return { positions, clusters };
  }

  const adj = new Map<string, Set<string>>();
  const inDegree = new Map<string, number>();
  for (const t of tables) {
    adj.set(t.name, new Set());
    inDegree.set(t.name, 0);
  }
  for (const e of edges) {
    if (!adj.has(e.from_table) || !adj.has(e.to_table) || e.from_table === e.to_table) continue;
    adj.get(e.from_table)!.add(e.to_table);
    adj.get(e.to_table)!.add(e.from_table);
    inDegree.set(e.to_table, (inDegree.get(e.to_table) ?? 0) + 1);
  }

  const visited = new Set<string>();
  const connectedGroups: string[][] = [];
  const standalone: string[] = [];

  for (const t of tables) {
    if (visited.has(t.name)) continue;
    if ((adj.get(t.name)?.size ?? 0) === 0) {
      visited.add(t.name);
      standalone.push(t.name);
      continue;
    }
    const queue = [t.name];
    const comp: string[] = [];
    visited.add(t.name);
    while (queue.length > 0) {
      const cur = queue.shift()!;
      comp.push(cur);
      for (const next of adj.get(cur) ?? []) {
        if (!visited.has(next)) {
          visited.add(next);
          queue.push(next);
        }
      }
    }
    connectedGroups.push(comp);
  }

  const refinedGroups: { label: string; members: string[] }[] = [];
  for (const comp of connectedGroups) {
    if (comp.length <= 9) {
      const hub = [...comp].sort(
        (a, b) =>
          (inDegree.get(b) ?? 0) - (inDegree.get(a) ?? 0) ||
          (adj.get(b)?.size ?? 0) - (adj.get(a)?.size ?? 0)
      )[0];
      refinedGroups.push({ label: hub, members: comp });
    } else {
      const hubs = [...comp]
        .filter((n) => (inDegree.get(n) ?? 0) >= 2)
        .sort((a, b) => (inDegree.get(b) ?? 0) - (inDegree.get(a) ?? 0))
        .slice(0, Math.min(6, Math.ceil(comp.length / 5)));

      if (hubs.length <= 1) {
        const hub = hubs[0] ?? comp[0];
        refinedGroups.push({ label: hub, members: comp });
      } else {
        const buckets = new Map<string, string[]>();
        for (const h of hubs) buckets.set(h, [h]);
        const assigned = new Set<string>(hubs);
        for (const node of comp) {
          if (assigned.has(node)) continue;
          const directTarget = edges.find(
            (e) => e.from_table === node && buckets.has(e.to_table)
          )?.to_table;
          const directSource = edges.find(
            (e) => e.to_table === node && buckets.has(e.from_table)
          )?.from_table;
          const chosen = directTarget ?? directSource ?? hubs[0];
          buckets.get(chosen)!.push(node);
          assigned.add(node);
        }
        for (const [hub, members] of buckets) {
          refinedGroups.push({ label: hub, members });
        }
      }
    }
  }

  refinedGroups.sort((a, b) => b.members.length - a.members.length);

  // Place connected clusters FIRST (top & center so primary business tables are immediately visible)
  const maxRowWidth = 1660;
  let cursorX = 48;
  let cursorY = 56;
  let rowMaxH = 0;

  refinedGroups.forEach((grp, gIdx) => {
    const accent = CLUSTER_ACCENTS[gIdx % CLUSTER_ACCENTS.length];
    const ordered = [...grp.members].sort((a, b) => {
      if (a === grp.label) return -1;
      if (b === grp.label) return 1;
      return a.localeCompare(b);
    });
    const innerCols = ordered.length <= 2 ? ordered.length : ordered.length <= 6 ? 2 : 3;
    const innerPad = 28;
    const gapX = 52;
    const gapY = 34;
    const innerColH = new Array<number>(innerCols).fill(innerPad + 16);

    const localPos: Record<string, { lx: number; ly: number; h: number }> = {};
    ordered.forEach((name, idx) => {
      const t = tableByName.get(name)!;
      const c = idx % innerCols;
      const h = estimateNodeHeight(t);
      localPos[name] = {
        lx: innerPad + c * (NODE_W + gapX),
        ly: innerColH[c],
        h,
      };
      innerColH[c] += h + gapY;
    });

    const boxW = innerPad * 2 + innerCols * NODE_W + (innerCols - 1) * gapX;
    const boxH = Math.max(...innerColH) + 8;

    if (cursorX > 48 && cursorX + boxW > maxRowWidth) {
      cursorX = 48;
      cursorY += rowMaxH + 64;
      rowMaxH = 0;
    }

    for (const name of ordered) {
      const lp = localPos[name];
      positions[name] = {
        x: cursorX + lp.lx,
        y: cursorY + lp.ly,
        w: NODE_W,
        h: lp.h,
        accent,
      };
    }

    clusters.push({
      id: `cluster-${gIdx}-${grp.label}`,
      label: grp.label,
      x: cursorX,
      y: cursorY,
      w: boxW,
      h: boxH,
      tableNames: ordered,
      accent,
    });

    cursorX += boxW + 52;
    rowMaxH = Math.max(rowMaxH, boxH);
  });

  // Place standalone / system tables cleanly below clusters
  if (standalone.length > 0) {
    const startY = refinedGroups.length > 0 ? cursorY + rowMaxH + 64 : 56;
    const stripCols = Math.min(standalone.length, 5);
    const innerPad = 24;
    const gapX = 28;
    const gapY = 24;
    const colY = new Array<number>(stripCols).fill(innerPad + 16);
    const localPos: Record<string, { lx: number; ly: number; h: number }> = {};

    standalone.forEach((name, i) => {
      const t = tableByName.get(name)!;
      const c = i % stripCols;
      const h = estimateNodeHeight(t);
      localPos[name] = {
        lx: innerPad + c * (NODE_W + gapX),
        ly: colY[c],
        h,
      };
      colY[c] += h + gapY;
    });

    const boxW = innerPad * 2 + stripCols * NODE_W + (stripCols - 1) * gapX;
    const boxH = Math.max(...colY) + 8;

    for (const name of standalone) {
      const lp = localPos[name];
      positions[name] = {
        x: 48 + lp.lx,
        y: startY + lp.ly,
        w: NODE_W,
        h: lp.h,
        accent: STANDALONE_ACCENT,
      };
    }

    clusters.push({
      id: "cluster-standalone",
      label: "Bảng độc lập / Hệ thống",
      x: 48,
      y: startY,
      w: boxW,
      h: boxH,
      tableNames: standalone,
      accent: STANDALONE_ACCENT,
    });
  }

  return { positions, clusters };
}

export function SchemaGraphView({
  graph,
  selectedTable,
  onSelectTable,
  onOpenTableData,
}: Props) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const [autoGroup, setAutoGroup] = useState(true);
  const [showInferred, setShowInferred] = useState(true);
  const [search, setSearch] = useState("");
  const [hoveredTable, setHoveredTable] = useState<string | null>(null);

  const [zoom, setZoom] = useState(0.85);
  const [pan, setPan] = useState({ x: 32, y: 28 });
  const [dragOverrides, setDragOverrides] = useState<Record<string, { x: number; y: number }>>({});

  const panStateRef = useRef<{ active: boolean; startX: number; startY: number; origX: number; origY: number }>({
    active: false,
    startX: 0,
    startY: 0,
    origX: 0,
    origY: 0,
  });

  const nodeDragRef = useRef<{
    table: string | null;
    startX: number;
    startY: number;
    origX: number;
    origY: number;
  }>({ table: null, startX: 0, startY: 0, origX: 0, origY: 0 });

  const tableByName = useMemo(
    () => new Map(graph.tables.map((t) => [t.name, t])),
    [graph.tables]
  );

  const visibleEdges = useMemo(
    () => (showInferred ? graph.edges : graph.edges.filter((e) => e.kind === "foreign_key")),
    [graph.edges, showInferred]
  );

  const { positions: basePositions, clusters } = useMemo(
    () => computeLayout(graph.tables, visibleEdges, autoGroup),
    [graph.tables, visibleEdges, autoGroup]
  );

  const positions = useMemo(() => {
    const merged: Record<string, NodePos> = {};
    for (const [k, v] of Object.entries(basePositions)) {
      const ov = dragOverrides[k];
      merged[k] = ov ? { ...v, x: ov.x, y: ov.y } : v;
    }
    return merged;
  }, [basePositions, dragOverrides]);

  const fitView = useCallback(() => {
    const el = containerRef.current;
    const all = Object.values(positions);
    if (!el || all.length === 0) return;

    const minX = Math.min(...all.map((p) => p.x)) - 56;
    const minY = Math.min(...all.map((p) => p.y)) - 64;
    const maxX = Math.max(...all.map((p) => p.x + p.w)) + 56;
    const maxY = Math.max(...all.map((p) => p.y + p.h)) + 64;
    const contentW = Math.max(1, maxX - minX);
    const contentH = Math.max(1, maxY - minY);

    const rect = el.getBoundingClientRect();
    const scaleX = rect.width / contentW;
    const scaleY = rect.height / contentH;
    const nextZoom = Math.min(1.0, Math.max(0.28, Math.min(scaleX, scaleY) * 0.9));

    const offsetX = (rect.width - contentW * nextZoom) / 2 - minX * nextZoom;
    const offsetY = (rect.height - contentH * nextZoom) / 2 - minY * nextZoom;

    setZoom(nextZoom);
    setPan({ x: offsetX, y: offsetY });
  }, [positions]);

  useEffect(() => {
    setDragOverrides({});
  }, [graph.database, autoGroup]);

  useEffect(() => {
    const timer = setTimeout(() => fitView(), 40);
    return () => clearTimeout(timer);
  }, [graph.database, autoGroup, fitView]);

  const focusTable = useCallback(
    (name: string) => {
      const pos = positions[name];
      const el = containerRef.current;
      if (!pos || !el) return;
      const rect = el.getBoundingClientRect();
      const targetZoom = 1.0;
      setZoom(targetZoom);
      setPan({
        x: rect.width / 2 - (pos.x + pos.w / 2) * targetZoom,
        y: rect.height / 2 - (pos.y + pos.h / 2) * targetZoom,
      });
      onSelectTable(name);
    },
    [positions, onSelectTable]
  );

  // Only softly de-emphasize unrelated tables while actively hovering a table
  const relatedOnHover = useMemo(() => {
    if (!hoveredTable) return new Set<string>();
    const set = new Set<string>([hoveredTable]);
    for (const e of visibleEdges) {
      if (e.from_table === hoveredTable) set.add(e.to_table);
      if (e.to_table === hoveredTable) set.add(e.from_table);
    }
    return set;
  }, [hoveredTable, visibleEdges]);

  const searchMatches = useMemo(() => {
    const q = search.trim().toLowerCase();
    if (!q) return [];
    return graph.tables
      .filter((t) => t.name.toLowerCase().includes(q))
      .slice(0, 8);
  }, [graph.tables, search]);

  const handleCanvasMouseDown = (e: React.MouseEvent) => {
    if ((e.target as HTMLElement).closest("[data-graph-node], [data-graph-ui]")) return;
    panStateRef.current = {
      active: true,
      startX: e.clientX,
      startY: e.clientY,
      origX: pan.x,
      origY: pan.y,
    };
  };

  const handleMouseMove = (e: React.MouseEvent) => {
    if (nodeDragRef.current.table) {
      const dx = (e.clientX - nodeDragRef.current.startX) / zoom;
      const dy = (e.clientY - nodeDragRef.current.startY) / zoom;
      const tbl = nodeDragRef.current.table;
      setDragOverrides((prev) => ({
        ...prev,
        [tbl]: {
          x: nodeDragRef.current.origX + dx,
          y: nodeDragRef.current.origY + dy,
        },
      }));
      return;
    }
    if (panStateRef.current.active) {
      setPan({
        x: panStateRef.current.origX + (e.clientX - panStateRef.current.startX),
        y: panStateRef.current.origY + (e.clientY - panStateRef.current.startY),
      });
    }
  };

  const handleMouseUp = () => {
    panStateRef.current.active = false;
    nodeDragRef.current.table = null;
  };

  const handleWheel = (e: React.WheelEvent) => {
    e.preventDefault();
    const el = containerRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const mouseX = e.clientX - rect.left;
    const mouseY = e.clientY - rect.top;

    const factor = e.deltaY < 0 ? 1.1 : 0.91;
    const nextZoom = Math.min(1.6, Math.max(0.24, zoom * factor));
    const ratio = nextZoom / zoom;

    setPan({
      x: mouseX - (mouseX - pan.x) * ratio,
      y: mouseY - (mouseY - pan.y) * ratio,
    });
    setZoom(nextZoom);
  };

  const fkCount = graph.edges.filter((e) => e.kind === "foreign_key").length;
  const inferredCount = graph.edges.filter((e) => e.kind === "inferred").length;

  return (
    <div
      ref={containerRef}
      onMouseDown={handleCanvasMouseDown}
      onMouseMove={handleMouseMove}
      onMouseUp={handleMouseUp}
      onMouseLeave={handleMouseUp}
      onWheel={handleWheel}
      className="relative flex-1 cursor-grab overflow-hidden select-none active:cursor-grabbing"
      style={{
        backgroundColor: "#e4ebf3",
        backgroundImage: "radial-gradient(#94a3b8 1.15px, transparent 1.15px)",
        backgroundSize: `${Math.max(14, 22 * zoom)}px ${Math.max(14, 22 * zoom)}px`,
        backgroundPosition: `${pan.x}px ${pan.y}px`,
      }}
    >
      {/* Top-Left Floating Search */}
      <div data-graph-ui className="absolute left-4 top-4 z-20 w-64">
        <div className="relative">
          <Search className="pointer-events-none absolute left-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-slate-500" />
          <input
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder="Tìm bảng trong sơ đồ..."
            className="w-full rounded-lg bg-white py-2 pl-8 pr-3 text-xs font-medium text-slate-900 placeholder-slate-500 shadow-md ring-1 ring-slate-300 outline-none focus:ring-2 focus:ring-sky-600"
          />
        </div>
        {searchMatches.length > 0 && (
          <div className="mt-1.5 overflow-hidden rounded-lg bg-white py-1 shadow-xl ring-1 ring-slate-300">
            {searchMatches.map((t) => (
              <button
                key={t.name}
                type="button"
                onClick={() => {
                  focusTable(t.name);
                  setSearch("");
                }}
                className="flex w-full items-center justify-between px-3 py-1.5 text-left text-xs hover:bg-sky-50"
              >
                <span className="font-mono font-bold text-slate-900">{t.name}</span>
                <span className="font-mono text-[11px] font-medium text-slate-500">
                  {t.columns.length} cols
                </span>
              </button>
            ))}
          </div>
        )}
      </div>

      {/* Top-Right Legend & Selected Table Action */}
      <div data-graph-ui className="absolute right-4 top-4 z-20 flex flex-wrap items-center gap-2">
        <div className="inline-flex items-center gap-3 rounded-lg bg-white px-3.5 py-1.5 text-xs font-medium text-slate-700 shadow-md ring-1 ring-slate-300">
          <span>
            <strong className="text-slate-950">{graph.tables.length}</strong> bảng
          </span>
          <span className="h-3.5 w-px bg-slate-300" />
          <span className="inline-flex items-center gap-1.5">
            <span className="inline-block h-0.5 w-4 bg-[#0369a1]" />
            <strong className="text-slate-950">{fkCount}</strong> FK
          </span>
          {inferredCount > 0 && (
            <>
              <span className="h-3.5 w-px bg-slate-300" />
              <label className="inline-flex cursor-pointer items-center gap-1.5 font-semibold text-indigo-800">
                <input
                  type="checkbox"
                  checked={showInferred}
                  onChange={(e) => setShowInferred(e.target.checked)}
                  className="h-3.5 w-3.5 accent-indigo-700"
                />
                <span>+{inferredCount} *_id</span>
              </label>
            </>
          )}
        </div>

        {selectedTable && (
          <button
            type="button"
            onClick={() => onOpenTableData(selectedTable)}
            className="inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-3.5 py-1.5 text-xs font-semibold text-white shadow-md transition hover:bg-slate-800"
          >
            <Table2 className="h-3.5 w-3.5 text-sky-300" />
            Mở dữ liệu {selectedTable}
            <ArrowUpRight className="h-3.5 w-3.5" />
          </button>
        )}
      </div>

      {/* Interactive World Canvas */}
      <div
        className="absolute left-0 top-0 origin-top-left"
        style={{
          transform: `translate(${pan.x}px, ${pan.y}px) scale(${zoom})`,
        }}
      >
        {/* High-Contrast Cluster Boxes */}
        {autoGroup &&
          clusters.map((box) => (
            <div
              key={box.id}
              className="pointer-events-none absolute rounded-2xl border border-slate-400/75 bg-slate-300/35"
              style={{
                left: box.x,
                top: box.y,
                width: box.w,
                height: box.h,
              }}
            >
              <div
                className="absolute -top-3.5 left-4 inline-flex items-center gap-2 rounded-md px-3 py-0.5 font-mono text-xs font-bold text-white shadow-sm"
                style={{ backgroundColor: box.accent }}
              >
                <span>{box.label}</span>
                <span className="rounded bg-white/20 px-1.5 text-[10px] font-semibold text-white">
                  {box.tableNames.length}
                </span>
              </div>
            </div>
          ))}

        {/* Crisp SVG Bezier Relation Lines */}
        <svg
          className="pointer-events-none absolute left-0 top-0 overflow-visible"
          width="1"
          height="1"
        >
          <defs>
            <marker
              id="arrow-fk-strong"
              viewBox="0 0 10 10"
              refX="8"
              refY="5"
              markerWidth="6.5"
              markerHeight="6.5"
              orient="auto-start-reverse"
            >
              <path d="M 0 1 L 10 5 L 0 9 z" fill="#0369a1" />
            </marker>
            <marker
              id="arrow-inf-strong"
              viewBox="0 0 10 10"
              refX="8"
              refY="5"
              markerWidth="6.5"
              markerHeight="6.5"
              orient="auto-start-reverse"
            >
              <path d="M 0 1 L 10 5 L 0 9 z" fill="#4338ca" />
            </marker>
            <marker
              id="arrow-active"
              viewBox="0 0 10 10"
              refX="8"
              refY="5"
              markerWidth="7"
              markerHeight="7"
              orient="auto-start-reverse"
            >
              <path d="M 0 1 L 10 5 L 0 9 z" fill="#d97706" />
            </marker>
          </defs>

          {visibleEdges.map((edge) => {
            const from = positions[edge.from_table];
            const to = positions[edge.to_table];
            if (!from || !to) return null;

            const isHoveredEdge =
              hoveredTable !== null &&
              (edge.from_table === hoveredTable || edge.to_table === hoveredTable);
            const isDimmed = hoveredTable !== null && !isHoveredEdge;

            const fromTbl = tableByName.get(edge.from_table);
            const colIdx = fromTbl
              ? Math.min(
                  MAX_VISIBLE_COLS - 1,
                  Math.max(
                    0,
                    fromTbl.columns.findIndex((c) => c.name === edge.from_column)
                  )
                )
              : 0;
            const y1 = from.y + HEADER_H + 8 + colIdx * ROW_H + ROW_H / 2;
            const y2 = to.y + HEADER_H / 2;

            // Smart side routing: if horizontally aligned (same column), route along left/right margin cleanly
            const sameColumn = Math.abs(from.x - to.x) < 40;
            let x1: number;
            let x2: number;
            let c1x: number;
            let c2x: number;

            if (sameColumn) {
              x1 = from.x;
              x2 = to.x;
              c1x = x1 - 44;
              c2x = x2 - 44;
            } else if (to.x > from.x) {
              x1 = from.x + from.w;
              x2 = to.x;
              const dx = Math.max(40, (x2 - x1) * 0.45);
              c1x = x1 + dx;
              c2x = x2 - dx;
            } else {
              x1 = from.x;
              x2 = to.x + to.w;
              const dx = Math.max(40, (x1 - x2) * 0.45);
              c1x = x1 - dx;
              c2x = x2 + dx;
            }

            const d = `M ${x1} ${y1} C ${c1x} ${y1}, ${c2x} ${y2}, ${x2} ${y2}`;

            const stroke = isHoveredEdge
              ? "#d97706"
              : edge.kind === "foreign_key"
              ? "#0369a1"
              : "#4338ca";

            return (
              <path
                key={edge.id}
                d={d}
                fill="none"
                stroke={stroke}
                strokeWidth={isHoveredEdge ? 2.8 : 1.8}
                strokeDasharray={edge.kind === "inferred" ? "6 4" : undefined}
                opacity={isDimmed ? 0.25 : 0.92}
                markerEnd={
                  isHoveredEdge
                    ? "url(#arrow-active)"
                    : edge.kind === "foreign_key"
                    ? "url(#arrow-fk-strong)"
                    : "url(#arrow-inf-strong)"
                }
              />
            );
          })}
        </svg>

        {/* High-Contrast Table Cards */}
        {graph.tables.map((tbl) => {
          const pos = positions[tbl.name];
          if (!pos) return null;

          const isSelected = selectedTable === tbl.name;
          const isRelated = relatedOnHover.has(tbl.name);
          const isSoftDimmed = hoveredTable !== null && !isRelated;
          const shownCols = tbl.columns.slice(0, MAX_VISIBLE_COLS);
          const extraCols = tbl.columns.length - shownCols.length;

          return (
            <div
              key={tbl.name}
              data-graph-node
              onMouseEnter={() => setHoveredTable(tbl.name)}
              onMouseLeave={() => setHoveredTable(null)}
              onClick={() => onSelectTable(tbl.name)}
              onDoubleClick={() => onOpenTableData(tbl.name)}
              onMouseDown={(e) => {
                e.stopPropagation();
                nodeDragRef.current = {
                  table: tbl.name,
                  startX: e.clientX,
                  startY: e.clientY,
                  origX: pos.x,
                  origY: pos.y,
                };
              }}
              className={`absolute overflow-hidden rounded-xl bg-white transition-all ${
                isSelected
                  ? "z-10 shadow-xl ring-2 ring-amber-500"
                  : isRelated && hoveredTable
                  ? "z-10 shadow-lg ring-2 ring-sky-600"
                  : "shadow-md ring-1 ring-slate-300 hover:shadow-lg"
              }`}
              style={{
                left: pos.x,
                top: pos.y,
                width: pos.w,
                opacity: isSoftDimmed ? 0.72 : 1,
              }}
            >
              <div
                className="flex items-center justify-between px-3 py-2 text-white"
                style={{ backgroundColor: pos.accent }}
              >
                <span className="truncate font-mono text-xs font-bold tracking-tight" title={tbl.name}>
                  {tbl.name}
                </span>
                <span className="ml-2 shrink-0 rounded bg-black/25 px-1.5 py-0.5 font-mono text-[10px] font-bold text-white">
                  {tbl.row_estimate}
                </span>
              </div>

              <div className="divide-y divide-slate-200/75 px-3 py-1.5">
                {shownCols.map((col) => (
                  <div
                    key={col.name}
                    className="flex h-[24px] items-center justify-between gap-2 font-mono text-[11px]"
                  >
                    <span className="flex min-w-0 items-center gap-1.5 truncate">
                      {col.is_primary ? (
                        <KeyRound className="h-3.5 w-3.5 shrink-0 text-amber-600" />
                      ) : col.is_foreign ? (
                        <Link2 className="h-3.5 w-3.5 shrink-0 text-indigo-700" />
                      ) : (
                        <span className="inline-block h-1.5 w-1.5 shrink-0 rounded-full bg-slate-400" />
                      )}
                      <span
                        className={`truncate ${
                          col.is_primary
                            ? "font-bold text-slate-950"
                            : col.is_foreign
                            ? "font-semibold text-indigo-900"
                            : "font-medium text-slate-800"
                        }`}
                      >
                        {col.name}
                      </span>
                    </span>
                    <span className="shrink-0 text-[10px] font-medium text-slate-600">
                      {col.data_type.replace(/\(.+\)/, "")}
                    </span>
                  </div>
                ))}
                {extraCols > 0 && (
                  <div className="flex h-[24px] items-center text-[11px] font-semibold text-slate-500">
                    +{extraCols} cột khác...
                  </div>
                )}
              </div>
            </div>
          );
        })}
      </div>

      {/* Bottom-Left Floating Controls */}
      <div
        data-graph-ui
        className="absolute bottom-4 left-4 z-20 flex items-center gap-2 rounded-xl bg-white px-3 py-1.5 text-xs shadow-lg ring-1 ring-slate-300"
      >
        <div className="flex items-center gap-1">
          <button
            type="button"
            onClick={() => setZoom((z) => Math.max(0.24, +(z - 0.12).toFixed(2)))}
            className="rounded-md p-1 text-slate-700 hover:bg-slate-100 hover:text-slate-950"
            title="Thu nhỏ"
          >
            <Minus className="h-3.5 w-3.5" />
          </button>
          <span className="w-10 text-center font-mono text-xs font-bold tabular-nums text-slate-900">
            {Math.round(zoom * 100)}%
          </span>
          <button
            type="button"
            onClick={() => setZoom((z) => Math.min(1.6, +(z + 0.12).toFixed(2)))}
            className="rounded-md p-1 text-slate-700 hover:bg-slate-100 hover:text-slate-950"
            title="Phóng to"
          >
            <Plus className="h-3.5 w-3.5" />
          </button>
        </div>

        <span className="h-4 w-px bg-slate-300" />

        <button
          type="button"
          onClick={fitView}
          className="rounded-md p-1 text-slate-700 hover:bg-slate-100 hover:text-slate-950"
          title="Căn vừa màn hình"
        >
          <Maximize2 className="h-3.5 w-3.5" />
        </button>

        <button
          type="button"
          onClick={() => {
            setDragOverrides({});
            setTimeout(() => fitView(), 20);
          }}
          className="rounded-md p-1 text-slate-700 hover:bg-slate-100 hover:text-slate-950"
          title="Sắp xếp lại mặc định"
        >
          <RotateCcw className="h-3.5 w-3.5" />
        </button>

        <span className="h-4 w-px bg-slate-300" />

        <button
          type="button"
          role="switch"
          aria-checked={autoGroup}
          onClick={() => setAutoGroup((v) => !v)}
          className="inline-flex items-center gap-2 pl-1 pr-1.5 text-xs font-semibold text-slate-800"
        >
          <span
            className={`relative inline-flex h-4 w-7 items-center rounded-full transition-colors ${
              autoGroup ? "bg-indigo-700" : "bg-slate-400"
            }`}
          >
            <span
              className={`inline-block h-3 w-3 transform rounded-full bg-white shadow-2xs transition-transform ${
                autoGroup ? "translate-x-3.5" : "translate-x-0.5"
              }`}
            />
          </span>
          <span>Automatic grouping</span>
        </button>
      </div>
    </div>
  );
}

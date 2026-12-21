import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  ArrowUpRight,
  Eye,
  Focus,
  KeyRound,
  Layers,
  Link2,
  Maximize2,
  Minus,
  Plus,
  RotateCcw,
  Search,
  Table2,
  X,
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

interface Camera {
  x: number;
  y: number;
  zoom: number;
}

type DensityMode = "compact" | "detailed";

const NODE_W = 244;
const HEADER_H = 34;
const ROW_H = 22;
const MAX_DETAILED_COLS = 8;
const MAX_COMPACT_COLS = 5;
const MIN_ZOOM = 0.14;
const MAX_ZOOM = 1.85;

const CLUSTER_ACCENTS = [
  "#0f4c81", // Deep Ocean
  "#0f6b5b", // Emerald Teal
  "#3730a3", // Deep Indigo
  "#9a3412", // Terracotta
  "#6b21a8", // Plum
  "#0e7490", // Cyan Slate
  "#9f1239", // Crimson Rose
  "#3f6212", // Olive Moss
];

const STANDALONE_ACCENT = "#334155";

function getVisibleColumns(t: SchemaTableNode, density: DensityMode, expanded: boolean) {
  if (expanded) {
    return { cols: t.columns, extra: 0 };
  }
  if (density === "compact") {
    const keyCols = t.columns.filter((c) => c.is_primary || c.is_foreign);
    const base = keyCols.length > 0 ? keyCols : t.columns.slice(0, 3);
    const cols = base.slice(0, MAX_COMPACT_COLS);
    return { cols, extra: Math.max(0, t.columns.length - cols.length) };
  }
  const cols = t.columns.slice(0, MAX_DETAILED_COLS);
  return { cols, extra: Math.max(0, t.columns.length - cols.length) };
}

function estimateNodeHeight(t: SchemaTableNode, density: DensityMode, expanded: boolean): number {
  const { cols, extra } = getVisibleColumns(t, density, expanded);
  const rows = cols.length + (extra > 0 ? 1 : 0);
  return HEADER_H + Math.max(1, rows) * ROW_H + 10;
}

function normalizePrefix(tableName: string): string {
  const lower = tableName.toLowerCase();
  const first = lower.split("_")[0] || lower;
  if (first.endsWith("ies") && first.length > 4) {
    return `${first.slice(0, -3)}y`;
  }
  if (first.endsWith("es") && first.length > 4 && /(s|x|z|ch|sh)es$/.test(first)) {
    return first.slice(0, -2);
  }
  if (first.endsWith("s") && first.length > 3 && !first.endsWith("ss") && !first.endsWith("us")) {
    return first.slice(0, -1);
  }
  return first;
}

function computeLayout(
  tables: SchemaTableNode[],
  edges: SchemaRelationEdge[],
  autoGroup: boolean,
  density: DensityMode,
  expandedTables: Set<string>
): { positions: Record<string, NodePos>; clusters: ClusterBox[]; bounds: { minX: number; minY: number; maxX: number; maxY: number } } {
  const positions: Record<string, NodePos> = {};
  const clusters: ClusterBox[] = [];
  const tableByName = new Map(tables.map((t) => [t.name, t]));

  if (tables.length === 0) {
    return { positions, clusters, bounds: { minX: 0, minY: 0, maxX: 800, maxY: 600 } };
  }

  if (!autoGroup) {
    const cols = Math.max(3, Math.ceil(Math.sqrt(tables.length * 1.45)));
    const gapX = 48;
    const gapY = 34;
    const colHeights = new Array<number>(cols).fill(48);
    const sorted = [...tables].sort((a, b) => a.name.localeCompare(b.name));
    sorted.forEach((t) => {
      // Shortest-column masonry placement for balanced rectangle
      let bestCol = 0;
      for (let c = 1; c < cols; c++) {
        if (colHeights[c] < colHeights[bestCol]) bestCol = c;
      }
      const h = estimateNodeHeight(t, density, expandedTables.has(t.name));
      positions[t.name] = {
        x: 48 + bestCol * (NODE_W + gapX),
        y: colHeights[bestCol],
        w: NODE_W,
        h,
        accent: CLUSTER_ACCENTS[0],
      };
      colHeights[bestCol] += h + gapY;
    });
    return { positions, clusters, bounds: computeBounds(positions, clusters) };
  }

  // Step 1: Group tables by normalized semantic prefix (e.g. candidate_*, job_*, advertisement_*)
  const prefixBuckets = new Map<string, string[]>();
  for (const t of tables) {
    const p = normalizePrefix(t.name);
    const list = prefixBuckets.get(p) ?? [];
    list.push(t.name);
    prefixBuckets.set(p, list);
  }

  // Build adjacency for assigning singletons to their strongest related cluster
  const adj = new Map<string, Map<string, number>>();
  for (const t of tables) adj.set(t.name, new Map());
  for (const e of edges) {
    if (!adj.has(e.from_table) || !adj.has(e.to_table) || e.from_table === e.to_table) continue;
    const a = adj.get(e.from_table)!;
    a.set(e.to_table, (a.get(e.to_table) ?? 0) + 1);
    const b = adj.get(e.to_table)!;
    b.set(e.from_table, (b.get(e.from_table) ?? 0) + 1);
  }

  const namedGroups = new Map<string, string[]>();
  const singletons: string[] = [];
  for (const [prefix, members] of prefixBuckets) {
    if (members.length >= 2) {
      namedGroups.set(prefix, [...members]);
    } else {
      singletons.push(members[0]);
    }
  }

  // Build quick lookup: table -> group
  const tableToGroup = new Map<string, string>();
  for (const [g, members] of namedGroups) {
    for (const m of members) tableToGroup.set(m, g);
  }

  // Try attaching connected singletons to a related group (avoiding huge super-clusters)
  const coreConnected: string[] = [];
  const standalone: string[] = [];
  for (const name of singletons) {
    const neighbors = adj.get(name);
    if (!neighbors || neighbors.size === 0) {
      standalone.push(name);
      continue;
    }
    let bestGroup: string | null = null;
    let bestScore = -1;
    for (const [nb, weight] of neighbors) {
      const g = tableToGroup.get(nb);
      if (!g) continue;
      const gSize = namedGroups.get(g)?.length ?? 0;
      if (gSize >= 18) continue;
      const score = weight * 10 - gSize * 0.2;
      if (score > bestScore) {
        bestScore = score;
        bestGroup = g;
      }
    }
    if (bestGroup) {
      namedGroups.get(bestGroup)!.push(name);
      tableToGroup.set(name, bestGroup);
    } else {
      coreConnected.push(name);
    }
  }

  const finalGroups: { label: string; members: string[]; isStandalone?: boolean }[] = [];
  for (const [label, members] of namedGroups) {
    finalGroups.push({ label, members });
  }
  if (coreConnected.length > 0) {
    finalGroups.push({ label: "Core / Liên kết chung", members: coreConnected });
  }

  // Sort clusters by member count descending for nice packing
  finalGroups.sort((a, b) => b.members.length - a.members.length);
  if (standalone.length > 0) {
    finalGroups.push({ label: "Bảng độc lập / Hệ thống", members: standalone, isStandalone: true });
  }

  // Wide landscape masonry packing across cluster rows
  const totalTables = tables.length;
  const maxRowWidth = totalTables > 60 ? 3400 : totalTables > 25 ? 2500 : 1750;
  let cursorX = 48;
  let cursorY = 56;
  let rowMaxH = 0;

  finalGroups.forEach((grp, gIdx) => {
    const accent = grp.isStandalone
      ? STANDALONE_ACCENT
      : CLUSTER_ACCENTS[gIdx % CLUSTER_ACCENTS.length];
    const ordered = [...grp.members].sort((a, b) => {
      const degDiff = (adj.get(b)?.size ?? 0) - (adj.get(a)?.size ?? 0);
      if (Math.abs(degDiff) >= 3) return degDiff;
      return a.localeCompare(b);
    });

    // Balanced inner columns so large groups stay wide instead of tall towers
    const innerCols =
      ordered.length <= 2
        ? ordered.length
        : ordered.length <= 6
          ? 2
          : ordered.length <= 12
            ? 3
            : ordered.length <= 24
              ? 4
              : 5;

    const innerPad = 24;
    const gapX = 36;
    const gapY = 24;
    const innerColH = new Array<number>(innerCols).fill(innerPad + 14);
    const localPos: Record<string, { lx: number; ly: number; h: number }> = {};

    ordered.forEach((name) => {
      const t = tableByName.get(name)!;
      let bestCol = 0;
      for (let c = 1; c < innerCols; c++) {
        if (innerColH[c] < innerColH[bestCol]) bestCol = c;
      }
      const h = estimateNodeHeight(t, density, expandedTables.has(name));
      localPos[name] = {
        lx: innerPad + bestCol * (NODE_W + gapX),
        ly: innerColH[bestCol],
        h,
      };
      innerColH[bestCol] += h + gapY;
    });

    const boxW = innerPad * 2 + innerCols * NODE_W + (innerCols - 1) * gapX;
    const boxH = Math.max(...innerColH) + 6;

    if (cursorX > 48 && cursorX + boxW > maxRowWidth) {
      cursorX = 48;
      cursorY += rowMaxH + 56;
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

    cursorX += boxW + 48;
    rowMaxH = Math.max(rowMaxH, boxH);
  });

  return { positions, clusters, bounds: computeBounds(positions, clusters) };
}

function computeBounds(
  positions: Record<string, NodePos>,
  clusters: ClusterBox[]
): { minX: number; minY: number; maxX: number; maxY: number } {
  let minX = Infinity;
  let minY = Infinity;
  let maxX = -Infinity;
  let maxY = -Infinity;

  for (const p of Object.values(positions)) {
    if (p.x < minX) minX = p.x;
    if (p.y < minY) minY = p.y;
    if (p.x + p.w > maxX) maxX = p.x + p.w;
    if (p.y + p.h > maxY) maxY = p.y + p.h;
  }
  for (const c of clusters) {
    if (c.x < minX) minX = c.x;
    if (c.y < minY) minY = c.y;
    if (c.x + c.w > maxX) maxX = c.x + c.w;
    if (c.y + c.h > maxY) maxY = c.y + c.h;
  }

  if (!Number.isFinite(minX)) {
    return { minX: 0, minY: 0, maxX: 800, maxY: 600 };
  }
  return { minX: minX - 48, minY: minY - 48, maxX: maxX + 48, maxY: maxY + 48 };
}

interface TableCardProps {
  tbl: SchemaTableNode;
  pos: NodePos;
  density: DensityMode;
  expanded: boolean;
  isSelected: boolean;
  isRelated: boolean;
  isDimmed: boolean;
  onSelect: (name: string) => void;
  onDoubleClick: (name: string) => void;
  onToggleExpand: (name: string) => void;
  onStartDrag: (name: string, e: React.MouseEvent) => void;
}

const TableNodeCard = React.memo(function TableNodeCard({
  tbl,
  pos,
  density,
  expanded,
  isSelected,
  isRelated,
  isDimmed,
  onSelect,
  onDoubleClick,
  onToggleExpand,
  onStartDrag,
}: TableCardProps) {
  const { cols, extra } = getVisibleColumns(tbl, density, expanded);

  return (
    <div
      data-graph-node
      onClick={(e) => {
        e.stopPropagation();
        onSelect(tbl.name);
      }}
      onDoubleClick={(e) => {
        e.stopPropagation();
        onDoubleClick(tbl.name);
      }}
      onMouseDown={(e) => {
        if (e.button !== 0) return;
        e.stopPropagation();
        onStartDrag(tbl.name, e);
      }}
      className={`absolute left-0 top-0 overflow-hidden rounded-xl bg-white select-none ${
        isSelected
          ? "z-20 shadow-xl ring-2 ring-amber-500"
          : isRelated
            ? "z-10 shadow-lg ring-2 ring-sky-500"
            : "shadow-sm ring-1 ring-slate-300/90 hover:ring-sky-400"
      }`}
      style={{
        width: pos.w,
        transform: `translate3d(${pos.x}px, ${pos.y}px, 0)`,
        opacity: isDimmed ? 0.38 : 1,
        contain: "layout style",
      }}
    >
      <div
        className="flex h-[34px] cursor-grab items-center justify-between px-3 text-white active:cursor-grabbing"
        style={{ backgroundColor: pos.accent }}
      >
        <span className="truncate font-mono text-[11.5px] font-bold tracking-tight" title={tbl.name}>
          {tbl.name}
        </span>
        <span className="ml-2 shrink-0 rounded bg-black/25 px-1.5 py-0.5 font-mono text-[10px] font-semibold tabular-nums text-white">
          {tbl.row_estimate.toLocaleString()}
        </span>
      </div>

      <div className="divide-y divide-slate-100 px-2.5 py-1">
        {cols.map((col) => (
          <div
            key={col.name}
            className="flex h-[22px] items-center justify-between gap-2 font-mono text-[11px]"
          >
            <span className="flex min-w-0 items-center gap-1.5 truncate">
              {col.is_primary ? (
                <KeyRound className="h-3 w-3 shrink-0 text-amber-600" />
              ) : col.is_foreign ? (
                <Link2 className="h-3 w-3 shrink-0 text-indigo-600" />
              ) : (
                <span className="inline-block h-1.5 w-1.5 shrink-0 rounded-full bg-slate-300" />
              )}
              <span
                className={`truncate ${
                  col.is_primary
                    ? "font-bold text-slate-950"
                    : col.is_foreign
                      ? "font-semibold text-indigo-900"
                      : "text-slate-700"
                }`}
              >
                {col.name}
              </span>
            </span>
            <span className="shrink-0 text-[10px] text-slate-500">
              {col.data_type.replace(/\(.+\)/, "")}
            </span>
          </div>
        ))}
        {(extra > 0 || expanded) && (
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              onToggleExpand(tbl.name);
            }}
            onMouseDown={(e) => e.stopPropagation()}
            className="flex h-[22px] w-full items-center justify-between text-left text-[10.5px] font-semibold text-sky-700 hover:text-sky-900"
          >
            <span>{expanded ? "Thu gọn cột" : `+${extra} cột khác...`}</span>
            <span className="text-[10px] text-slate-400">{tbl.columns.length} cols</span>
          </button>
        )}
      </div>
    </div>
  );
});

export function SchemaGraphView({
  graph,
  selectedTable,
  onSelectTable,
  onOpenTableData,
}: Props) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const worldRef = useRef<HTMLDivElement | null>(null);
  const zoomLabelRef = useRef<HTMLSpanElement | null>(null);
  const minimapViewportRef = useRef<HTMLDivElement | null>(null);

  const [autoGroup, setAutoGroup] = useState(true);
  const [showInferred, setShowInferred] = useState(true);
  const [density, setDensity] = useState<DensityMode>(() =>
    graph.tables.length > 35 ? "compact" : "detailed"
  );
  const [focusOnlyRelated, setFocusOnlyRelated] = useState(false);
  const [showAllEdges, setShowAllEdges] = useState(() => graph.edges.length <= 60);
  const [expandedTables, setExpandedTables] = useState<Set<string>>(() => new Set());
  const [search, setSearch] = useState("");
  const [dragOverrides, setDragOverrides] = useState<Record<string, { x: number; y: number }>>({});

  // Direct GPU camera state (zero React re-renders during pan/zoom!)
  const cameraRef = useRef<Camera>({ x: 32, y: 28, zoom: 0.75 });
  const animFrameRef = useRef<number | null>(null);
  const boundsRef = useRef({ minX: 0, minY: 0, maxX: 1000, maxY: 800 });

  const panStateRef = useRef<{
    active: boolean;
    startX: number;
    startY: number;
    origX: number;
    origY: number;
  }>({ active: false, startX: 0, startY: 0, origX: 0, origY: 0 });

  const nodeDragRef = useRef<{
    table: string | null;
    startX: number;
    startY: number;
    origX: number;
    origY: number;
    pending: { x: number; y: number } | null;
    rafId: number | null;
  }>({ table: null, startX: 0, startY: 0, origX: 0, origY: 0, pending: null, rafId: null });

  const minimapDragRef = useRef(false);

  useEffect(() => {
    setDensity(graph.tables.length > 35 ? "compact" : "detailed");
    setShowAllEdges(graph.edges.length <= 60);
    setFocusOnlyRelated(false);
    setExpandedTables(new Set());
    setDragOverrides({});
  }, [graph.database, graph.tables.length, graph.edges.length]);

  const allVisibleEdges = useMemo(
    () => (showInferred ? graph.edges : graph.edges.filter((e) => e.kind === "foreign_key")),
    [graph.edges, showInferred]
  );

  // Tables directly connected to selectedTable (1-hop neighborhood)
  const relatedToSelected = useMemo(() => {
    const set = new Set<string>();
    if (!selectedTable) return set;
    set.add(selectedTable);
    for (const e of allVisibleEdges) {
      if (e.from_table === selectedTable) set.add(e.to_table);
      if (e.to_table === selectedTable) set.add(e.from_table);
    }
    return set;
  }, [selectedTable, allVisibleEdges]);

  const displayTables = useMemo(() => {
    if (focusOnlyRelated && selectedTable && relatedToSelected.size > 0) {
      return graph.tables.filter((t) => relatedToSelected.has(t.name));
    }
    return graph.tables;
  }, [graph.tables, focusOnlyRelated, selectedTable, relatedToSelected]);

  const displayEdges = useMemo(() => {
    if (focusOnlyRelated && selectedTable) {
      return allVisibleEdges.filter(
        (e) => relatedToSelected.has(e.from_table) && relatedToSelected.has(e.to_table)
      );
    }
    return allVisibleEdges;
  }, [allVisibleEdges, focusOnlyRelated, selectedTable, relatedToSelected]);

  const tableByName = useMemo(
    () => new Map(displayTables.map((t) => [t.name, t])),
    [displayTables]
  );

  const { positions: basePositions, clusters, bounds } = useMemo(
    () => computeLayout(displayTables, displayEdges, autoGroup, density, expandedTables),
    [displayTables, displayEdges, autoGroup, density, expandedTables]
  );

  const positions = useMemo(() => {
    if (Object.keys(dragOverrides).length === 0) return basePositions;
    const merged: Record<string, NodePos> = {};
    for (const [k, v] of Object.entries(basePositions)) {
      const ov = dragOverrides[k];
      merged[k] = ov ? { ...v, x: ov.x, y: ov.y } : v;
    }
    return merged;
  }, [basePositions, dragOverrides]);

  boundsRef.current = bounds;

  const MINIMAP_W = 196;
  const MINIMAP_H = 128;

  const updateMinimapViewport = useCallback(() => {
    const vp = minimapViewportRef.current;
    const el = containerRef.current;
    if (!vp || !el) return;
    const b = boundsRef.current;
    const bw = Math.max(1, b.maxX - b.minX);
    const bh = Math.max(1, b.maxY - b.minY);
    const scale = Math.min((MINIMAP_W - 12) / bw, (MINIMAP_H - 12) / bh);
    const padX = (MINIMAP_W - bw * scale) / 2;
    const padY = (MINIMAP_H - bh * scale) / 2;

    const rect = el.getBoundingClientRect();
    const cam = cameraRef.current;
    const worldLeft = -cam.x / cam.zoom;
    const worldTop = -cam.y / cam.zoom;
    const worldW = rect.width / cam.zoom;
    const worldH = rect.height / cam.zoom;

    const vx = padX + (worldLeft - b.minX) * scale;
    const vy = padY + (worldTop - b.minY) * scale;
    const vw = Math.max(12, worldW * scale);
    const vh = Math.max(10, worldH * scale);

    vp.style.transform = `translate3d(${vx}px, ${vy}px, 0)`;
    vp.style.width = `${vw}px`;
    vp.style.height = `${vh}px`;
  }, []);

  const applyCameraTransform = useCallback(() => {
    const cam = cameraRef.current;
    if (worldRef.current) {
      worldRef.current.style.transform = `translate3d(${cam.x}px, ${cam.y}px, 0) scale(${cam.zoom})`;
    }
    if (containerRef.current) {
      const gridStep = Math.max(14, 24 * cam.zoom);
      containerRef.current.style.backgroundSize = `${gridStep}px ${gridStep}px`;
      containerRef.current.style.backgroundPosition = `${cam.x}px ${cam.y}px`;
    }
    if (zoomLabelRef.current) {
      zoomLabelRef.current.textContent = `${Math.round(cam.zoom * 100)}%`;
    }
    updateMinimapViewport();
  }, [updateMinimapViewport]);

  const animateCameraTo = useCallback(
    (target: Camera, durationMs = 220) => {
      if (animFrameRef.current !== null) {
        cancelAnimationFrame(animFrameRef.current);
        animFrameRef.current = null;
      }
      const start = { ...cameraRef.current };
      const t0 = performance.now();
      const tick = (now: number) => {
        const p = Math.min(1, (now - t0) / durationMs);
        const ease = 1 - Math.pow(1 - p, 3);
        cameraRef.current = {
          x: start.x + (target.x - start.x) * ease,
          y: start.y + (target.y - start.y) * ease,
          zoom: start.zoom + (target.zoom - start.zoom) * ease,
        };
        applyCameraTransform();
        if (p < 1) {
          animFrameRef.current = requestAnimationFrame(tick);
        } else {
          animFrameRef.current = null;
        }
      };
      animFrameRef.current = requestAnimationFrame(tick);
    },
    [applyCameraTransform]
  );

  const fitView = useCallback(
    (animate = false) => {
      const el = containerRef.current;
      if (!el) return;
      const b = boundsRef.current;
      const contentW = Math.max(1, b.maxX - b.minX);
      const contentH = Math.max(1, b.maxY - b.minY);
      const rect = el.getBoundingClientRect();
      if (rect.width < 10 || rect.height < 10) return;

      const scaleX = rect.width / contentW;
      const scaleY = rect.height / contentH;
      const nextZoom = Math.min(1.0, Math.max(MIN_ZOOM, Math.min(scaleX, scaleY) * 0.92));
      const target: Camera = {
        zoom: nextZoom,
        x: (rect.width - contentW * nextZoom) / 2 - b.minX * nextZoom,
        y: (rect.height - contentH * nextZoom) / 2 - b.minY * nextZoom,
      };
      if (animate) {
        animateCameraTo(target);
      } else {
        cameraRef.current = target;
        applyCameraTransform();
      }
    },
    [animateCameraTo, applyCameraTransform]
  );

  const focusTable = useCallback(
    (name: string, select = true) => {
      const pos = positions[name];
      const el = containerRef.current;
      if (!pos || !el) return;
      const rect = el.getBoundingClientRect();
      const targetZoom = Math.max(0.88, Math.min(1.05, cameraRef.current.zoom < 0.7 ? 0.95 : cameraRef.current.zoom));
      animateCameraTo({
        zoom: targetZoom,
        x: rect.width / 2 - (pos.x + pos.w / 2) * targetZoom,
        y: rect.height / 2 - (pos.y + pos.h / 2) * targetZoom,
      });
      if (select) onSelectTable(name);
    },
    [positions, animateCameraTo, onSelectTable]
  );

  // Fit view cleanly when database, layout grouping, or focus mode changes
  useEffect(() => {
    const id = requestAnimationFrame(() => fitView(false));
    return () => cancelAnimationFrame(id);
  }, [graph.database, autoGroup, focusOnlyRelated, density, fitView]);

  // Smoothly glide camera when selectedTable changes from sidebar
  const lastAutoFocusedRef = useRef<string | null>(null);
  useEffect(() => {
    if (!selectedTable) return;
    if (lastAutoFocusedRef.current === selectedTable) return;
    lastAutoFocusedRef.current = selectedTable;
    if (positions[selectedTable]) {
      focusTable(selectedTable, false);
    }
  }, [selectedTable, positions, focusTable]);

  // Re-sync minimap on container resize
  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    const ro = new ResizeObserver(() => updateMinimapViewport());
    ro.observe(el);
    return () => ro.disconnect();
  }, [updateMinimapViewport]);

  // Native non-passive wheel listener for silky-smooth cursor-centered zoom (or trackpad pan)
  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      e.preventDefault();
      if (animFrameRef.current !== null) {
        cancelAnimationFrame(animFrameRef.current);
        animFrameRef.current = null;
      }
      const rect = el.getBoundingClientRect();
      const mouseX = e.clientX - rect.left;
      const mouseY = e.clientY - rect.top;
      const cam = cameraRef.current;

      // Shift+wheel or horizontal trackpad swipe pans smoothly; normal wheel zooms smoothly
      if (e.shiftKey || (Math.abs(e.deltaX) > Math.abs(e.deltaY) && !e.ctrlKey)) {
        cam.x -= e.deltaX || e.deltaY;
        cam.y -= e.shiftKey ? 0 : e.deltaY;
        applyCameraTransform();
        return;
      }

      // Exponential zoom curve proportional to wheel delta (smooth for both mouse wheel & trackpad)
      const clampedDelta = Math.max(-140, Math.min(140, e.deltaY));
      const factor = Math.exp(-clampedDelta * 0.0018);
      const nextZoom = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, cam.zoom * factor));
      const ratio = nextZoom / cam.zoom;

      cam.x = mouseX - (mouseX - cam.x) * ratio;
      cam.y = mouseY - (mouseY - cam.y) * ratio;
      cam.zoom = nextZoom;
      applyCameraTransform();
    };

    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, [applyCameraTransform]);

  // Window-level mousemove/mouseup so fast dragging NEVER gets stuck outside canvas!
  useEffect(() => {
    const onMove = (e: MouseEvent) => {
      if (nodeDragRef.current.table) {
        const cam = cameraRef.current;
        const dx = (e.clientX - nodeDragRef.current.startX) / cam.zoom;
        const dy = (e.clientY - nodeDragRef.current.startY) / cam.zoom;
        nodeDragRef.current.pending = {
          x: nodeDragRef.current.origX + dx,
          y: nodeDragRef.current.origY + dy,
        };
        if (nodeDragRef.current.rafId === null) {
          nodeDragRef.current.rafId = requestAnimationFrame(() => {
            nodeDragRef.current.rafId = null;
            const tbl = nodeDragRef.current.table;
            const pt = nodeDragRef.current.pending;
            if (!tbl || !pt) return;
            setDragOverrides((prev) => ({ ...prev, [tbl]: pt }));
          });
        }
        return;
      }

      if (panStateRef.current.active) {
        cameraRef.current.x = panStateRef.current.origX + (e.clientX - panStateRef.current.startX);
        cameraRef.current.y = panStateRef.current.origY + (e.clientY - panStateRef.current.startY);
        applyCameraTransform();
      }
    };

    const onUp = () => {
      if (panStateRef.current.active) {
        panStateRef.current.active = false;
        if (containerRef.current) containerRef.current.style.cursor = "grab";
      }
      if (nodeDragRef.current.table) {
        if (nodeDragRef.current.rafId !== null) {
          cancelAnimationFrame(nodeDragRef.current.rafId);
          nodeDragRef.current.rafId = null;
        }
        nodeDragRef.current.table = null;
        nodeDragRef.current.pending = null;
      }
      minimapDragRef.current = false;
    };

    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
    return () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
  }, [applyCameraTransform]);

  const handleCanvasMouseDown = (e: React.MouseEvent) => {
    if (e.button !== 0 && e.button !== 1) return;
    if ((e.target as HTMLElement).closest("[data-graph-node], [data-graph-ui]")) return;
    if (animFrameRef.current !== null) {
      cancelAnimationFrame(animFrameRef.current);
      animFrameRef.current = null;
    }
    panStateRef.current = {
      active: true,
      startX: e.clientX,
      startY: e.clientY,
      origX: cameraRef.current.x,
      origY: cameraRef.current.y,
    };
    if (containerRef.current) containerRef.current.style.cursor = "grabbing";
  };

  const handleStartNodeDrag = useCallback(
    (tblName: string, e: React.MouseEvent) => {
      const pos = positions[tblName];
      if (!pos) return;
      nodeDragRef.current = {
        table: tblName,
        startX: e.clientX,
        startY: e.clientY,
        origX: pos.x,
        origY: pos.y,
        pending: null,
        rafId: null,
      };
    },
    [positions]
  );

  const handleSelectNode = useCallback(
    (name: string) => {
      lastAutoFocusedRef.current = name;
      onSelectTable(name);
    },
    [onSelectTable]
  );

  const handleToggleExpand = useCallback((name: string) => {
    setExpandedTables((prev) => {
      const next = new Set(prev);
      if (next.has(name)) next.delete(name);
      else next.add(name);
      return next;
    });
  }, []);

  const zoomBy = useCallback(
    (delta: number) => {
      const el = containerRef.current;
      if (!el) return;
      const rect = el.getBoundingClientRect();
      const cx = rect.width / 2;
      const cy = rect.height / 2;
      const cam = cameraRef.current;
      const nextZoom = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, +(cam.zoom + delta).toFixed(2)));
      const ratio = nextZoom / cam.zoom;
      animateCameraTo(
        {
          zoom: nextZoom,
          x: cx - (cx - cam.x) * ratio,
          y: cy - (cy - cam.y) * ratio,
        },
        140
      );
    },
    [animateCameraTo]
  );

  const jumpFromMinimap = (e: React.MouseEvent<HTMLDivElement>) => {
    const el = containerRef.current;
    if (!el) return;
    const mmRect = e.currentTarget.getBoundingClientRect();
    const mx = e.clientX - mmRect.left;
    const my = e.clientY - mmRect.top;

    const b = boundsRef.current;
    const bw = Math.max(1, b.maxX - b.minX);
    const bh = Math.max(1, b.maxY - b.minY);
    const scale = Math.min((MINIMAP_W - 12) / bw, (MINIMAP_H - 12) / bh);
    const padX = (MINIMAP_W - bw * scale) / 2;
    const padY = (MINIMAP_H - bh * scale) / 2;

    const worldX = b.minX + (mx - padX) / scale;
    const worldY = b.minY + (my - padY) / scale;

    const rect = el.getBoundingClientRect();
    const cam = cameraRef.current;
    cam.x = rect.width / 2 - worldX * cam.zoom;
    cam.y = rect.height / 2 - worldY * cam.zoom;
    applyCameraTransform();
  };

  const searchMatches = useMemo(() => {
    const q = search.trim().toLowerCase();
    if (!q) return [];
    return graph.tables
      .filter((t) => t.name.toLowerCase().includes(q))
      .slice(0, 10);
  }, [graph.tables, search]);

  // Precompute SVG edge paths only when positions or edges change (never on pan/zoom!)
  const renderedEdges = useMemo(() => {
    const list: {
      edge: SchemaRelationEdge;
      d: string;
      isActive: boolean;
    }[] = [];

    for (const edge of displayEdges) {
      const isActive =
        selectedTable !== null &&
        (edge.from_table === selectedTable || edge.to_table === selectedTable);
      if (!showAllEdges && !isActive && !focusOnlyRelated) continue;

      const from = positions[edge.from_table];
      const to = positions[edge.to_table];
      if (!from || !to) continue;

      const fromTbl = tableByName.get(edge.from_table);
      const visibleCols = fromTbl
        ? getVisibleColumns(fromTbl, density, expandedTables.has(edge.from_table)).cols
        : [];
      const rawIdx = visibleCols.findIndex((c) => c.name === edge.from_column);
      const colIdx = rawIdx >= 0 ? rawIdx : 0;

      const y1 = from.y + HEADER_H + 5 + colIdx * ROW_H + ROW_H / 2;
      const y2 = to.y + HEADER_H / 2;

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
        const dx = Math.min(180, Math.max(40, (x2 - x1) * 0.4));
        c1x = x1 + dx;
        c2x = x2 - dx;
      } else {
        x1 = from.x;
        x2 = to.x + to.w;
        const dx = Math.min(180, Math.max(40, (x1 - x2) * 0.4));
        c1x = x1 - dx;
        c2x = x2 + dx;
      }

      list.push({
        edge,
        d: `M ${x1} ${y1} C ${c1x} ${y1}, ${c2x} ${y2}, ${x2} ${y2}`,
        isActive,
      });
    }

    // Draw inactive edges first, active edges on top
    list.sort((a, b) => Number(a.isActive) - Number(b.isActive));
    return list;
  }, [displayEdges, positions, selectedTable, showAllEdges, focusOnlyRelated, tableByName, density, expandedTables]);

  const fkCount = graph.edges.filter((e) => e.kind === "foreign_key").length;
  const inferredCount = graph.edges.filter((e) => e.kind === "inferred").length;

  // Minimap coordinate helper
  const mmBw = Math.max(1, bounds.maxX - bounds.minX);
  const mmBh = Math.max(1, bounds.maxY - bounds.minY);
  const mmScale = Math.min((MINIMAP_W - 12) / mmBw, (MINIMAP_H - 12) / mmBh);
  const mmPadX = (MINIMAP_W - mmBw * mmScale) / 2;
  const mmPadY = (MINIMAP_H - mmBh * mmScale) / 2;

  return (
    <div
      ref={containerRef}
      onMouseDown={handleCanvasMouseDown}
      className="relative flex-1 cursor-grab overflow-hidden select-none"
      style={{
        backgroundColor: "#e8eef5",
        backgroundImage: "radial-gradient(#94a3b8 1px, transparent 1px)",
        backgroundSize: "20px 20px",
      }}
    >
      {/* Top-Left Floating Search & Cluster Quick-Jump */}
      <div data-graph-ui className="absolute left-3.5 top-3.5 z-20 flex w-64 flex-col gap-1.5">
        <div className="relative">
          <Search className="pointer-events-none absolute left-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-slate-500" />
          <input
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder={`Tìm trong ${graph.tables.length} bảng...`}
            className="w-full rounded-lg bg-white/95 py-2 pl-8 pr-7 text-xs font-medium text-slate-900 placeholder-slate-500 shadow-md ring-1 ring-slate-300 outline-none focus:ring-2 focus:ring-sky-600"
          />
          {search && (
            <button
              type="button"
              onClick={() => setSearch("")}
              className="absolute right-2 top-1/2 -translate-y-1/2 rounded p-0.5 text-slate-400 hover:text-slate-700"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          )}
        </div>
        {searchMatches.length > 0 && (
          <div className="max-h-64 overflow-auto rounded-lg bg-white py-1 shadow-xl ring-1 ring-slate-300">
            {searchMatches.map((t) => (
              <button
                key={t.name}
                type="button"
                onClick={() => {
                  if (focusOnlyRelated) setFocusOnlyRelated(false);
                  setSearch("");
                  setTimeout(() => focusTable(t.name, true), 10);
                }}
                className="flex w-full items-center justify-between px-3 py-1.5 text-left text-xs hover:bg-sky-50"
              >
                <span className="truncate font-mono font-bold text-slate-900">{t.name}</span>
                <span className="ml-2 shrink-0 font-mono text-[10.5px] text-slate-500">
                  {t.columns.length} cols
                </span>
              </button>
            ))}
          </div>
        )}
      </div>

      {/* Top-Right Compact Stats & Focus Actions */}
      <div data-graph-ui className="absolute right-3.5 top-3.5 z-20 flex flex-wrap items-center justify-end gap-2">
        <div className="inline-flex items-center gap-2.5 rounded-lg bg-white/95 px-3 py-1.5 text-xs font-medium text-slate-700 shadow-md ring-1 ring-slate-300">
          <span>
            <strong className="text-slate-950">{displayTables.length}</strong>
            {focusOnlyRelated && displayTables.length !== graph.tables.length
              ? `/${graph.tables.length}`
              : ""}{" "}
            bảng
          </span>
          <span className="h-3.5 w-px bg-slate-300" />
          <span className="inline-flex items-center gap-1">
            <span className="inline-block h-0.5 w-3 bg-[#0369a1]" />
            <strong className="text-slate-950">{fkCount}</strong> FK
          </span>
          {inferredCount > 0 && (
            <>
              <span className="h-3.5 w-px bg-slate-300" />
              <label className="inline-flex cursor-pointer items-center gap-1 font-semibold text-indigo-800">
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
          <>
            <button
              type="button"
              onClick={() => setFocusOnlyRelated((v) => !v)}
              className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-semibold shadow-md transition ${
                focusOnlyRelated
                  ? "bg-amber-500 text-white hover:bg-amber-600"
                  : "bg-white text-slate-800 ring-1 ring-slate-300 hover:bg-amber-50 hover:text-amber-900"
              }`}
              title="Chỉ hiện bảng đang chọn và các bảng có liên kết trực tiếp"
            >
              <Focus className="h-3.5 w-3.5" />
              {focusOnlyRelated ? "Hiện tất cả" : `Tập trung (${relatedToSelected.size})`}
            </button>

            <button
              type="button"
              onClick={() => onOpenTableData(selectedTable)}
              className="inline-flex max-w-[220px] items-center gap-1.5 rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-semibold text-white shadow-md transition hover:bg-slate-800"
              title={`Mở dữ liệu bảng ${selectedTable}`}
            >
              <Table2 className="h-3.5 w-3.5 shrink-0 text-sky-300" />
              <span className="truncate">{selectedTable}</span>
              <ArrowUpRight className="h-3.5 w-3.5 shrink-0" />
            </button>
          </>
        )}
      </div>

      {/* GPU-Accelerated World Canvas (mutated directly via ref during pan/zoom!) */}
      <div
        ref={worldRef}
        className="absolute left-0 top-0 origin-top-left"
        style={{
          transform: "translate3d(32px, 28px, 0) scale(0.75)",
          willChange: "transform",
        }}
      >
        {/* Domain Cluster Boxes */}
        {autoGroup &&
          clusters.map((box) => (
            <div
              key={box.id}
              className="pointer-events-none absolute rounded-2xl border border-slate-400/60 bg-white/45"
              style={{
                left: box.x,
                top: box.y,
                width: box.w,
                height: box.h,
              }}
            >
              <div
                className="absolute -top-3 left-3.5 inline-flex items-center gap-1.5 rounded-md px-2.5 py-0.5 font-mono text-[11px] font-bold text-white shadow-xs"
                style={{ backgroundColor: box.accent }}
              >
                <span>{box.label}</span>
                <span className="rounded bg-white/20 px-1.5 text-[10px] font-semibold">
                  {box.tableNames.length}
                </span>
              </div>
            </div>
          ))}

        {/* Clean Decluttered SVG Relation Layer */}
        <svg
          className="pointer-events-none absolute left-0 top-0 overflow-visible"
          width="1"
          height="1"
        >
          <defs>
            <marker
              id="arrow-active-fk"
              viewBox="0 0 10 10"
              refX="8"
              refY="5"
              markerWidth="6.5"
              markerHeight="6.5"
              orient="auto-start-reverse"
            >
              <path d="M 0 1 L 10 5 L 0 9 z" fill="#d97706" />
            </marker>
            <marker
              id="arrow-active-inf"
              viewBox="0 0 10 10"
              refX="8"
              refY="5"
              markerWidth="6.5"
              markerHeight="6.5"
              orient="auto-start-reverse"
            >
              <path d="M 0 1 L 10 5 L 0 9 z" fill="#4f46e5" />
            </marker>
          </defs>

          {renderedEdges.map(({ edge, d, isActive }) => {
            const stroke = isActive
              ? edge.kind === "foreign_key"
                ? "#d97706"
                : "#4f46e5"
              : edge.kind === "foreign_key"
                ? "#64748b"
                : "#818cf8";
            return (
              <path
                key={edge.id}
                d={d}
                fill="none"
                stroke={stroke}
                strokeWidth={isActive ? 2.4 : 1.15}
                strokeDasharray={edge.kind === "inferred" ? "5 4" : undefined}
                opacity={isActive ? 0.95 : focusOnlyRelated ? 0.45 : 0.22}
                markerEnd={
                  isActive
                    ? edge.kind === "foreign_key"
                      ? "url(#arrow-active-fk)"
                      : "url(#arrow-active-inf)"
                    : undefined
                }
              />
            );
          })}
        </svg>

        {/* Memoized High-Contrast Table Cards */}
        {displayTables.map((tbl) => {
          const pos = positions[tbl.name];
          if (!pos) return null;
          const isSelected = selectedTable === tbl.name;
          const isRelated = !isSelected && selectedTable !== null && relatedToSelected.has(tbl.name);
          const isDimmed =
            !focusOnlyRelated &&
            selectedTable !== null &&
            !isSelected &&
            !isRelated &&
            relatedToSelected.size > 1;

          return (
            <TableNodeCard
              key={tbl.name}
              tbl={tbl}
              pos={pos}
              density={density}
              expanded={expandedTables.has(tbl.name)}
              isSelected={isSelected}
              isRelated={isRelated}
              isDimmed={isDimmed}
              onSelect={handleSelectNode}
              onDoubleClick={onOpenTableData}
              onToggleExpand={handleToggleExpand}
              onStartDrag={handleStartNodeDrag}
            />
          );
        })}
      </div>

      {/* Bottom-Left Floating Controls */}
      <div
        data-graph-ui
        className="absolute bottom-3.5 left-3.5 z-20 flex flex-wrap items-center gap-1.5 rounded-xl bg-white/95 px-2.5 py-1.5 text-xs shadow-lg ring-1 ring-slate-300"
      >
        <div className="flex items-center gap-0.5">
          <button
            type="button"
            onClick={() => zoomBy(-0.15)}
            className="rounded-md p-1 text-slate-700 hover:bg-slate-100 hover:text-slate-950"
            title="Thu nhỏ"
          >
            <Minus className="h-3.5 w-3.5" />
          </button>
          <span
            ref={zoomLabelRef}
            className="w-10 text-center font-mono text-xs font-bold tabular-nums text-slate-900"
          >
            75%
          </span>
          <button
            type="button"
            onClick={() => zoomBy(0.15)}
            className="rounded-md p-1 text-slate-700 hover:bg-slate-100 hover:text-slate-950"
            title="Phóng to"
          >
            <Plus className="h-3.5 w-3.5" />
          </button>
        </div>

        <span className="h-4 w-px bg-slate-300" />

        <button
          type="button"
          onClick={() => fitView(true)}
          className="rounded-md p-1 text-slate-700 hover:bg-slate-100 hover:text-slate-950"
          title="Căn vừa màn hình"
        >
          <Maximize2 className="h-3.5 w-3.5" />
        </button>

        <button
          type="button"
          onClick={() => {
            setDragOverrides({});
            setFocusOnlyRelated(false);
            setExpandedTables(new Set());
            setTimeout(() => fitView(true), 20);
          }}
          className="rounded-md p-1 text-slate-700 hover:bg-slate-100 hover:text-slate-950"
          title="Sắp xếp lại mặc định"
        >
          <RotateCcw className="h-3.5 w-3.5" />
        </button>

        <span className="h-4 w-px bg-slate-300" />

        <button
          type="button"
          onClick={() => setDensity((d) => (d === "compact" ? "detailed" : "compact"))}
          className={`inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11px] font-semibold transition ${
            density === "compact"
              ? "bg-sky-50 text-sky-800 ring-1 ring-sky-200"
              : "bg-slate-100 text-slate-700 hover:bg-slate-200"
          }`}
          title="Gọn: chỉ hiện cột PK/FK. Đầy đủ: hiện thêm cột thường."
        >
          <Layers className="h-3 w-3" />
          {density === "compact" ? "Chế độ Gọn" : "Đầy đủ cột"}
        </button>

        <button
          type="button"
          onClick={() => setShowAllEdges((v) => !v)}
          className={`inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11px] font-semibold transition ${
            showAllEdges
              ? "bg-indigo-50 text-indigo-800 ring-1 ring-indigo-200"
              : "bg-slate-100 text-slate-700 hover:bg-slate-200"
          }`}
          title="Bật/tắt toàn bộ đường nối nền (giúp đỡ rối với DB nhiều bảng)"
        >
          <Eye className="h-3 w-3" />
          {showAllEdges ? "Mọi dây nối" : "Chỉ dây bảng chọn"}
        </button>

        <button
          type="button"
          role="switch"
          aria-checked={autoGroup}
          onClick={() => setAutoGroup((v) => !v)}
          className="inline-flex items-center gap-1.5 pl-1 pr-1 text-[11px] font-semibold text-slate-800"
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
          <span>Nhóm bảng</span>
        </button>
      </div>

      {/* Bottom-Right Interactive Minimap */}
      <div
        data-graph-ui
        onMouseDown={(e) => {
          e.stopPropagation();
          minimapDragRef.current = true;
          jumpFromMinimap(e);
        }}
        onMouseMove={(e) => {
          if (minimapDragRef.current) {
            e.stopPropagation();
            jumpFromMinimap(e);
          }
        }}
        className="absolute bottom-3.5 right-3.5 z-20 cursor-pointer overflow-hidden rounded-xl bg-white/92 shadow-lg ring-1 ring-slate-300"
        style={{ width: MINIMAP_W, height: MINIMAP_H }}
        title="Bấm hoặc kéo trên bản đồ thu nhỏ để di chuyển nhanh"
      >
        <div className="relative h-full w-full">
          {autoGroup &&
            clusters.map((c) => (
              <div
                key={`mm-${c.id}`}
                className="pointer-events-none absolute rounded-xs bg-slate-200/75"
                style={{
                  left: mmPadX + (c.x - bounds.minX) * mmScale,
                  top: mmPadY + (c.y - bounds.minY) * mmScale,
                  width: Math.max(3, c.w * mmScale),
                  height: Math.max(3, c.h * mmScale),
                }}
              />
            ))}
          {displayTables.map((t) => {
            const p = positions[t.name];
            if (!p) return null;
            const isSel = selectedTable === t.name;
            return (
              <div
                key={`mm-t-${t.name}`}
                className="pointer-events-none absolute rounded-[1px]"
                style={{
                  left: mmPadX + (p.x - bounds.minX) * mmScale,
                  top: mmPadY + (p.y - bounds.minY) * mmScale,
                  width: Math.max(2.5, p.w * mmScale),
                  height: Math.max(2, p.h * mmScale),
                  backgroundColor: isSel ? "#f59e0b" : p.accent,
                  opacity: isSel ? 1 : 0.78,
                }}
              />
            );
          })}
          {/* Live Viewport Frame */}
          <div
            ref={minimapViewportRef}
            className="pointer-events-none absolute left-0 top-0 rounded-xs border-2 border-sky-600 bg-sky-500/12"
            style={{ willChange: "transform, width, height" }}
          />
        </div>
      </div>
    </div>
  );
}

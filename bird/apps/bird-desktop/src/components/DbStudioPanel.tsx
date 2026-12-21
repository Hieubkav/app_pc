import { useCallback, useEffect, useRef, useState } from "react";
import { toast } from "sonner";
import {
  AlertTriangle,
  ArrowDown,
  ArrowUp,
  ArrowUpDown,
  ChevronLeft,
  ChevronRight,
  Copy,
  Database,
  Download,
  ExternalLink,
  Eye,
  FolderOpen,
  Globe,
  Home,
  LayoutList,
  Loader2,
  Network,
  PanelLeftClose,
  PanelLeftOpen,
  Play,
  Plus,
  RefreshCw,
  Search,
  Table2,
  Terminal,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import { birdApi, formatBytes } from "../lib/api";
import type {
  ColumnMeta,
  DatabaseSchemaGraph,
  DatabaseSummary,
  RuntimeSnapshot,
  SqlQueryResult,
  TableRowsPage,
  TableSummary,
} from "../lib/types";
import { SchemaGraphView } from "./SchemaGraphView";

interface Props {
  snapshot: RuntimeSnapshot;
  onStartMysql: () => Promise<void>;
  onStartProxy: () => Promise<RuntimeSnapshot | null>;
  onInstallPhpMyAdmin: () => Promise<RuntimeSnapshot | null>;
  onOpenUrl: (url: string) => void;
  onNotify: (msg: string, isError?: boolean) => void;
}

type StudioTab = "overview" | "browse" | "structure" | "schema" | "sql";
type ViewMode = "studio" | "phpmyadmin";

const STORAGE_KEY = "bird.db_studio.state.v1";

interface PersistedDbStudioState {
  selectedDb: string | null;
  selectedTableByDb: Record<string, string>;
  subTab: StudioTab;
  viewMode: ViewMode;
  sidebarOpen: boolean;
  pageSize: number;
}

function loadPersistedState(): PersistedDbStudioState {
  const fallback: PersistedDbStudioState = {
    selectedDb: null,
    selectedTableByDb: {},
    subTab: "browse",
    viewMode: "studio",
    sidebarOpen: true,
    pageSize: 50,
  };
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) return fallback;
    const parsed = JSON.parse(raw) as Partial<PersistedDbStudioState>;
    const validSubTabs: StudioTab[] = ["overview", "browse", "structure", "schema", "sql"];
    return {
      selectedDb: typeof parsed.selectedDb === "string" ? parsed.selectedDb : null,
      selectedTableByDb:
        parsed.selectedTableByDb && typeof parsed.selectedTableByDb === "object"
          ? parsed.selectedTableByDb
          : {},
      subTab: parsed.subTab && validSubTabs.includes(parsed.subTab) ? parsed.subTab : "browse",
      viewMode: parsed.viewMode === "phpmyadmin" ? "phpmyadmin" : "studio",
      sidebarOpen: typeof parsed.sidebarOpen === "boolean" ? parsed.sidebarOpen : true,
      pageSize:
        typeof parsed.pageSize === "number" && [25, 50, 100].includes(parsed.pageSize)
          ? parsed.pageSize
          : 50,
    };
  } catch {
    return fallback;
  }
}

function savePersistedState(state: PersistedDbStudioState): void {
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(state));
  } catch {
    // ignore storage quota errors
  }
}

function buildPhpMyAdminUrl(
  baseUrl: string,
  db: string | null,
  table: string | null,
  target: "auto" | "home" | "db" | "table" = "auto"
): string {
  const normalized = baseUrl.endsWith("/") ? baseUrl : `${baseUrl}/`;
  if (target === "home" || !db) return normalized;
  if ((target === "table" || (target === "auto" && table)) && table) {
    return `${normalized}index.php?route=/sql&db=${encodeURIComponent(db)}&table=${encodeURIComponent(table)}`;
  }
  return `${normalized}index.php?route=/database/structure&db=${encodeURIComponent(db)}`;
}

export function DbStudioPanel({
  snapshot,
  onStartMysql,
  onStartProxy,
  onInstallPhpMyAdmin,
  onOpenUrl,
  onNotify,
}: Props) {
  const initialStateRef = useRef<PersistedDbStudioState | null>(null);
  if (initialStateRef.current === null) {
    initialStateRef.current = loadPersistedState();
  }
  const initial = initialStateRef.current;

  const [databases, setDatabases] = useState<DatabaseSummary[]>([]);
  const [selectedDb, setSelectedDb] = useState<string | null>(initial.selectedDb);
  const selectedTableByDbRef = useRef<Record<string, string>>({ ...initial.selectedTableByDb });
  const [tables, setTables] = useState<TableSummary[]>([]);
  const [loadedTablesDb, setLoadedTablesDb] = useState<string | null>(null);
  const [selectedTable, setSelectedTable] = useState<string | null>(null);
  const [subTab, setSubTab] = useState<StudioTab>(initial.subTab);
  const [viewMode, setViewMode] = useState<ViewMode>(initial.viewMode);
  const [sidebarOpen, setSidebarOpen] = useState(initial.sidebarOpen);
  const [tableFilter, setTableFilter] = useState("");
  const [refreshNonce, setRefreshNonce] = useState(0);

  const [pmaUrl, setPmaUrl] = useState<string>(() =>
    buildPhpMyAdminUrl(snapshot.phpmyadmin_url, initial.selectedDb, null, "db")
  );
  const [pmaLiveNav, setPmaLiveNav] = useState<{
    url: string;
    db: string | null;
    table: string | null;
    route: string | null;
  }>(() => ({
    url: buildPhpMyAdminUrl(snapshot.phpmyadmin_url, initial.selectedDb, null, "db"),
    db: initial.selectedDb,
    table: null,
    route: null,
  }));
  const [pmaReloadKey, setPmaReloadKey] = useState(0);
  const lastPmaBaseRef = useRef<string>(snapshot.phpmyadmin_url);
  const [startingProxyForPma, setStartingProxyForPma] = useState(false);
  const [installingPma, setInstallingPma] = useState(false);

  const [rowsPage, setRowsPage] = useState<TableRowsPage | null>(null);
  const [columnsMeta, setColumnsMeta] = useState<ColumnMeta[]>([]);
  const [schemaGraph, setSchemaGraph] = useState<DatabaseSchemaGraph | null>(null);
  const [schemaLoading, setSchemaLoading] = useState(false);

  const [page, setPage] = useState(1);
  const [pageSize, setPageSize] = useState(initial.pageSize);
  const [searchText, setSearchText] = useState("");
  const [sortBy, setSortBy] = useState<string | null>(null);
  const [sortDir, setSortDir] = useState<"asc" | "desc">("asc");
  const [overviewSort, setOverviewSort] = useState<{
    key: "name" | "engine" | "row_estimate" | "size_bytes";
    dir: "asc" | "desc";
  }>({ key: "name", dir: "asc" });
  const [inspectRow, setInspectRow] = useState<{ columns: string[]; values: (string | null)[] } | null>(null);

  const [sqlText, setSqlText] = useState("SELECT VERSION() AS mariadb_version, NOW() AS server_time;");
  const [sqlResult, setSqlResult] = useState<SqlQueryResult | null>(null);
  const [loading, setLoading] = useState(false);
  const [newDbName, setNewDbName] = useState("");
  const [showNewDb, setShowNewDb] = useState(false);
  const [confirmDropDb, setConfirmDropDb] = useState<DatabaseSummary | null>(null);
  const [droppingDb, setDroppingDb] = useState(false);
  const [transferring, setTransferring] = useState<"import" | "export" | null>(null);
  const [lastExportedPath, setLastExportedPath] = useState<string | null>(null);

  const mysqlUp = snapshot.mysql.mode !== "stopped";

  useEffect(() => {
    if (selectedDb && selectedTable) {
      selectedTableByDbRef.current[selectedDb] = selectedTable;
    }
    savePersistedState({
      selectedDb,
      selectedTableByDb: selectedTableByDbRef.current,
      subTab,
      viewMode,
      sidebarOpen,
      pageSize,
    });
  }, [selectedDb, selectedTable, subTab, viewMode, sidebarOpen, pageSize]);

  const navigatePhpMyAdmin = useCallback(
    (db: string | null, table: string | null, target: "auto" | "home" | "db" | "table" = "auto") => {
      const nextUrl = buildPhpMyAdminUrl(snapshot.phpmyadmin_url, db, table, target);
      setPmaUrl(nextUrl);
      setPmaLiveNav({
        url: nextUrl,
        db: target === "home" ? null : db,
        table: target === "home" || target === "db" ? null : table,
        route: null,
      });
      setPmaReloadKey((k) => k + 1);
    },
    [snapshot.phpmyadmin_url]
  );

  // Only re-base phpMyAdmin iframe URL when proxy host/port itself changes
  useEffect(() => {
    if (lastPmaBaseRef.current !== snapshot.phpmyadmin_url) {
      lastPmaBaseRef.current = snapshot.phpmyadmin_url;
      if (viewMode === "phpmyadmin") {
        navigatePhpMyAdmin(pmaLiveNav.db, pmaLiveNav.table, pmaLiveNav.db ? "auto" : "home");
      }
    }
  }, [snapshot.phpmyadmin_url, viewMode, pmaLiveNav.db, pmaLiveNav.table, navigatePhpMyAdmin]);

  // Listen to real-time navigation messages from Bird's phpMyAdmin frame bridge
  useEffect(() => {
    const onMessage = (event: MessageEvent) => {
      const data = event.data as {
        type?: string;
        url?: string;
        db?: string | null;
        table?: string | null;
        route?: string | null;
      } | null;
      if (!data || data.type !== "bird-pma-nav") return;
      const nextDb = typeof data.db === "string" && data.db.length > 0 ? data.db : null;
      const nextTable = typeof data.table === "string" && data.table.length > 0 ? data.table : null;
      const nextUrl = typeof data.url === "string" && data.url.length > 0 ? data.url : pmaUrl;
      const nextRoute = typeof data.route === "string" && data.route.length > 0 ? data.route : null;
      setPmaLiveNav({ url: nextUrl, db: nextDb, table: nextTable, route: nextRoute });
      if (nextDb) {
        setSelectedDb((prev) => (prev === nextDb ? prev : nextDb));
        if (nextTable) {
          selectedTableByDbRef.current[nextDb] = nextTable;
        }
      }
    };
    window.addEventListener("message", onMessage);
    return () => window.removeEventListener("message", onMessage);
  }, [pmaUrl]);

  const loadDatabases = useCallback(
    async (preferDb?: string | null) => {
      if (!mysqlUp) return;
      setLoading(true);
      try {
        const list = await birdApi.dbListDatabases();
        setDatabases(list);
        const validNames = new Set(list.map((d) => d.name));
        for (const key of Object.keys(selectedTableByDbRef.current)) {
          if (!validNames.has(key)) {
            delete selectedTableByDbRef.current[key];
          }
        }
        setSelectedDb((prev) => {
          const target = preferDb !== undefined ? preferDb : prev;
          if (target && validNames.has(target)) return target;
          return list.find((d) => !d.is_system)?.name ?? list[0]?.name ?? null;
        });
      } catch (e) {
        onNotify(String(e), true);
      } finally {
        setLoading(false);
      }
    },
    [mysqlUp, onNotify]
  );

  useEffect(() => {
    if (mysqlUp) {
      void loadDatabases();
    } else {
      setDatabases([]);
      setTables([]);
      setLoadedTablesDb(null);
      setSelectedTable(null);
      setRowsPage(null);
      setColumnsMeta([]);
      setSchemaGraph(null);
    }
  }, [mysqlUp, loadDatabases]);

  useEffect(() => {
    if (!mysqlUp || !selectedDb) {
      setTables([]);
      setLoadedTablesDb(null);
      setSelectedTable(null);
      setRowsPage(null);
      setColumnsMeta([]);
      setSchemaGraph(null);
      return;
    }
    let cancelled = false;
    setSelectedTable(null);
    setTables([]);
    setLoadedTablesDb(null);
    setRowsPage(null);
    setColumnsMeta([]);
    setSchemaGraph(null);
    setInspectRow(null);
    setPage(1);
    setSearchText("");
    setSortBy(null);
    setSortDir("asc");
    setTableFilter("");

    (async () => {
      try {
        const list = await birdApi.dbListTables(selectedDb);
        if (cancelled) return;
        setTables(list);
        setLoadedTablesDb(selectedDb);
        const savedTable = selectedTableByDbRef.current[selectedDb];
        const nextTable =
          savedTable && list.some((t) => t.name === savedTable)
            ? savedTable
            : list[0]?.name ?? null;
        setSelectedTable(nextTable);
      } catch (e) {
        if (!cancelled) onNotify(String(e), true);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [mysqlUp, selectedDb, refreshNonce, onNotify]);

  const loadTableContent = useCallback(async () => {
    if (!mysqlUp || !selectedDb || !selectedTable || loadedTablesDb !== selectedDb) return;
    setLoading(true);
    try {
      const [pageRes, colsRes] = await Promise.all([
        birdApi.dbBrowseTable(
          selectedDb,
          selectedTable,
          page,
          pageSize,
          searchText || undefined,
          sortBy,
          sortBy ? sortDir : null
        ),
        birdApi.dbDescribeTable(selectedDb, selectedTable),
      ]);
      setRowsPage(pageRes);
      setColumnsMeta(colsRes);
    } catch (e) {
      onNotify(String(e), true);
    } finally {
      setLoading(false);
    }
  }, [mysqlUp, selectedDb, selectedTable, loadedTablesDb, page, pageSize, searchText, sortBy, sortDir, onNotify]);

  const handleToggleColumnSort = (col: string) => {
    setPage(1);
    if (sortBy !== col) {
      setSortBy(col);
      setSortDir("asc");
    } else if (sortDir === "asc") {
      setSortDir("desc");
    } else {
      setSortBy(null);
      setSortDir("asc");
    }
  };

  const handleToggleOverviewSort = (key: "name" | "engine" | "row_estimate" | "size_bytes") => {
    setOverviewSort((prev) =>
      prev.key === key
        ? { key, dir: prev.dir === "asc" ? "desc" : "asc" }
        : { key, dir: key === "row_estimate" || key === "size_bytes" ? "desc" : "asc" }
    );
  };

  useEffect(() => {
    if (
      selectedDb &&
      selectedTable &&
      loadedTablesDb === selectedDb &&
      mysqlUp &&
      (subTab === "browse" || subTab === "structure")
    ) {
      void loadTableContent();
    }
  }, [selectedDb, selectedTable, loadedTablesDb, page, pageSize, mysqlUp, subTab, loadTableContent]);

  const loadSchemaGraph = useCallback(
    async (dbName: string) => {
      setSchemaLoading(true);
      try {
        const g = await birdApi.dbGetSchemaGraph(dbName);
        setSchemaGraph(g);
      } catch (e) {
        onNotify(String(e), true);
      } finally {
        setSchemaLoading(false);
      }
    },
    [onNotify]
  );

  useEffect(() => {
    if (subTab === "schema" && mysqlUp && selectedDb && schemaGraph?.database !== selectedDb) {
      void loadSchemaGraph(selectedDb);
    }
  }, [subTab, mysqlUp, selectedDb, schemaGraph, loadSchemaGraph]);

  const handleCreateDatabase = async () => {
    const trimmed = newDbName.trim();
    if (!trimmed) return;
    try {
      await birdApi.dbCreateDatabase(trimmed);
      onNotify(`Đã tạo database '${trimmed}'`);
      setNewDbName("");
      setShowNewDb(false);
      await loadDatabases(trimmed);
    } catch (e) {
      onNotify(String(e), true);
    }
  };

  const handleDropDatabase = async () => {
    if (!confirmDropDb) return;
    const targetName = confirmDropDb.name;
    setDroppingDb(true);
    try {
      await birdApi.dbDropDatabase(targetName);
      setConfirmDropDb(null);
      setLastExportedPath(null);
      onNotify(`Đã xoá database '${targetName}'`);
      await loadDatabases(null);
    } catch (e) {
      onNotify(String(e), true);
    } finally {
      setDroppingDb(false);
    }
  };

  const handleExportSql = async () => {
    if (!selectedDb || transferring) return;
    setTransferring("export");
    const toastId = toast.loading(`Đang xuất database '${selectedDb}'...`, {
      description: "Chọn nơi lưu file .sql và chờ mysqldump hoàn tất",
    });
    try {
      const res = await birdApi.dbExportDatabaseWithDialog(selectedDb);
      if (!res) {
        toast.dismiss(toastId);
        return;
      }
      setLastExportedPath(res.file_path);
      toast.success(`Export '${res.database}' thành công`, {
        id: toastId,
        description: `${formatBytes(res.bytes)} · ${res.duration_ms} ms · ${res.file_path}`,
        duration: 7000,
        action: {
          label: "Mở thư mục",
          onClick: () => void birdApi.openInExplorer(res.file_path),
        },
      });
    } catch (e) {
      toast.error(`Export '${selectedDb}' thất bại`, {
        id: toastId,
        description: String(e),
        duration: 6000,
      });
    } finally {
      setTransferring(null);
    }
  };

  const handleImportSql = async () => {
    if (!selectedDb || transferring) return;
    setTransferring("import");
    const toastId = toast.loading(`Đang import SQL vào '${selectedDb}'...`, {
      description: "Chọn file .sql để nạp vào MariaDB",
    });
    try {
      const res = await birdApi.dbImportSqlWithDialog(selectedDb);
      if (!res) {
        toast.dismiss(toastId);
        return;
      }
      toast.success(`Import vào '${res.database}' thành công`, {
        id: toastId,
        description: `${formatBytes(res.bytes)} · ${res.duration_ms} ms`,
        duration: 5000,
      });
      await loadDatabases(selectedDb);
      setRefreshNonce((n) => n + 1);
    } catch (e) {
      toast.error(`Import vào '${selectedDb}' thất bại`, {
        id: toastId,
        description: String(e),
        duration: 6000,
      });
    } finally {
      setTransferring(null);
    }
  };

  const handleOpenPhpMyAdminInBrowser = async (urlOverride?: string) => {
    if (!snapshot.phpmyadmin_available) {
      onNotify("Chưa có phpMyAdmin độc lập — bấm Cài phpMyAdmin trước.", true);
      return;
    }
    let baseUrl = snapshot.phpmyadmin_url;
    if (!snapshot.proxy.running) {
      setStartingProxyForPma(true);
      const nextSnap = await onStartProxy();
      setStartingProxyForPma(false);
      if (!nextSnap || !nextSnap.proxy.running) return;
      baseUrl = nextSnap.phpmyadmin_url;
    }
    const targetUrl =
      urlOverride ??
      (viewMode === "phpmyadmin"
        ? pmaLiveNav.url || pmaUrl
        : buildPhpMyAdminUrl(
            baseUrl,
            selectedDb,
            subTab === "browse" || subTab === "structure" ? selectedTable : null,
            "auto"
          ));
    onOpenUrl(targetUrl);
  };

  const handleSwitchToPhpMyAdminView = async () => {
    setViewMode("phpmyadmin");
    const initialTable = subTab === "browse" || subTab === "structure" ? selectedTable : null;
    const target = buildPhpMyAdminUrl(
      snapshot.phpmyadmin_url,
      selectedDb,
      initialTable,
      selectedDb ? "auto" : "home"
    );
    setPmaUrl(target);
    setPmaLiveNav({
      url: target,
      db: selectedDb,
      table: initialTable,
      route: null,
    });
    if (!snapshot.proxy.running && snapshot.phpmyadmin_available) {
      setStartingProxyForPma(true);
      const nextSnap = await onStartProxy();
      setStartingProxyForPma(false);
      if (nextSnap?.proxy.running) {
        const liveTarget = buildPhpMyAdminUrl(
          nextSnap.phpmyadmin_url,
          selectedDb,
          initialTable,
          selectedDb ? "auto" : "home"
        );
        setPmaUrl(liveTarget);
        setPmaLiveNav({
          url: liveTarget,
          db: selectedDb,
          table: initialTable,
          route: null,
        });
      }
    }
  };

  const runSql = async () => {
    if (!sqlText.trim()) return;
    setLoading(true);
    try {
      const res = await birdApi.dbExecuteSql(selectedDb, sqlText);
      setSqlResult(res);
      onNotify(`${res.message} (${res.duration_ms} ms)`);
      if (!res.is_result_set) {
        await loadDatabases(selectedDb);
        setRefreshNonce((n) => n + 1);
      }
    } catch (e) {
      onNotify(String(e), true);
    } finally {
      setLoading(false);
    }
  };

  if (!mysqlUp) {
    return (
      <div className="mx-auto my-8 max-w-xl px-6">
        <div className="bird-card flex flex-col items-center justify-center rounded-2xl px-8 py-14 text-center">
          <div className="flex h-14 w-14 items-center justify-center rounded-2xl bg-emerald-100 text-emerald-700">
            <Database className="h-7 w-7" />
          </div>
          <h2 className="mt-4 text-base font-bold text-slate-900">
            MariaDB đang tắt — Sẵn sàng kế thừa {snapshot.mysql.database_count} DB từ XAMPP
          </h2>
          <p className="mt-1.5 max-w-md text-xs leading-relaxed text-slate-500">
            Bird dùng InnoDB Guard: không chạy trùng mysqld với XAMPP và tắt sạch bằng{" "}
            <code className="rounded bg-slate-100 px-1.5 py-0.5 text-slate-700">mysqladmin shutdown</code>.
          </p>
          <button
            type="button"
            onClick={() => void onStartMysql()}
            className="mt-5 inline-flex items-center gap-2 rounded-lg bg-sky-600 px-5 py-2.5 text-xs font-semibold text-white shadow-sm shadow-sky-600/20 hover:bg-sky-700"
          >
            <Play className="h-3.5 w-3.5 fill-current" /> Bật MariaDB (:3306) ngay
          </button>
        </div>
      </div>
    );
  }

  const totalPages = rowsPage ? Math.max(1, Math.ceil(rowsPage.total_rows / rowsPage.page_size)) : 1;
  const currentDbMeta = databases.find((d) => d.name === selectedDb);
  const filteredTables = tables.filter((t) =>
    t.name.toLowerCase().includes(tableFilter.trim().toLowerCase())
  );

  return (
    <div className="flex h-[calc(100vh-52px)] min-h-[560px] w-full overflow-hidden bg-white">
      {/* phpMyAdmin-style Collapsible Left Tree Sidebar (only in Bird Studio mode) */}
      {viewMode === "studio" && sidebarOpen && (
        <aside className="flex w-[260px] shrink-0 flex-col border-r border-slate-300/80 bg-[#edf2f7]">
          <div className="space-y-2 border-b border-slate-300/70 p-3">
            <div className="flex items-center justify-between">
              <span className="inline-flex items-center gap-1.5 text-[11px] font-bold uppercase tracking-wider text-slate-700">
                <Database className="h-3.5 w-3.5 text-emerald-700" />
                Database ({databases.length})
              </span>
              <div className="flex items-center gap-1">
                <button
                  type="button"
                  onClick={() => setShowNewDb((v) => !v)}
                  className="rounded-md p-1 text-slate-600 transition hover:bg-white hover:text-emerald-700"
                  title="Tạo Database mới"
                >
                  <Plus className="h-3.5 w-3.5" />
                </button>
                <button
                  type="button"
                  disabled={!currentDbMeta || currentDbMeta.is_system}
                  onClick={() => currentDbMeta && !currentDbMeta.is_system && setConfirmDropDb(currentDbMeta)}
                  className="rounded-md p-1 text-slate-600 transition hover:bg-rose-50 hover:text-rose-600 disabled:cursor-not-allowed disabled:opacity-35"
                  title={
                    currentDbMeta?.is_system
                      ? "Không thể xoá database hệ thống"
                      : selectedDb
                        ? `Xoá database '${selectedDb}'`
                        : "Chọn database để xoá"
                  }
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </button>
                <button
                  type="button"
                  onClick={() => {
                    void loadDatabases(selectedDb);
                    setRefreshNonce((n) => n + 1);
                  }}
                  className="rounded-md p-1 text-slate-600 transition hover:bg-white hover:text-slate-950"
                  title="Làm mới"
                >
                  <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
                </button>
                <button
                  type="button"
                  onClick={() => setSidebarOpen(false)}
                  className="rounded-md p-1 text-slate-600 transition hover:bg-white hover:text-slate-950"
                  title="Thu gọn sidebar để xem rộng tối đa"
                >
                  <PanelLeftClose className="h-3.5 w-3.5" />
                </button>
              </div>
            </div>

            <select
              value={selectedDb ?? ""}
              onChange={(e) => setSelectedDb(e.target.value)}
              className="w-full cursor-pointer rounded-lg bg-white px-2.5 py-2 font-mono text-xs font-bold text-slate-950 shadow-2xs ring-1 ring-slate-300 outline-none focus:ring-2 focus:ring-sky-600"
            >
              <optgroup label="Databases của bạn">
                {databases
                  .filter((d) => !d.is_system)
                  .map((db) => (
                    <option key={db.name} value={db.name}>
                      {db.name} ({db.table_count} bảng · {formatBytes(db.size_bytes)})
                    </option>
                  ))}
              </optgroup>
              <optgroup label="Hệ thống">
                {databases
                  .filter((d) => d.is_system)
                  .map((db) => (
                    <option key={db.name} value={db.name}>
                      {db.name} ({db.table_count} bảng)
                    </option>
                  ))}
              </optgroup>
            </select>

            {showNewDb && (
              <div className="flex gap-1.5 pt-1">
                <input
                  value={newDbName}
                  onChange={(e) => setNewDbName(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") {
                      e.preventDefault();
                      void handleCreateDatabase();
                    }
                  }}
                  placeholder="ten_db_moi"
                  className="flex-1 rounded-md bg-white px-2.5 py-1.5 text-xs text-slate-800 ring-1 ring-slate-200 outline-none focus:ring-2 focus:ring-emerald-500"
                />
                <button
                  type="button"
                  onClick={() => void handleCreateDatabase()}
                  className="rounded-md bg-emerald-600 px-2.5 py-1.5 text-xs font-semibold text-white hover:bg-emerald-700"
                >
                  Tạo
                </button>
              </div>
            )}

            <div className="relative">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-slate-500" />
              <input
                value={tableFilter}
                onChange={(e) => setTableFilter(e.target.value)}
                placeholder={`Lọc ${tables.length} bảng...`}
                className="w-full rounded-lg bg-white py-1.5 pl-8 pr-2.5 text-xs font-medium text-slate-900 placeholder-slate-500 ring-1 ring-slate-300 outline-none focus:ring-2 focus:ring-sky-600"
              />
            </div>
          </div>

          <div className="flex-1 space-y-0.5 overflow-auto p-2">
            {filteredTables.map((t) => {
              const active = t.name === selectedTable && subTab !== "overview";
              return (
                <button
                  key={t.name}
                  type="button"
                  onClick={() => {
                    if (t.name !== selectedTable) {
                      setSortBy(null);
                      setSortDir("asc");
                    }
                    setSelectedTable(t.name);
                    setPage(1);
                    if (subTab === "overview") setSubTab("browse");
                  }}
                  className={`flex w-full items-center justify-between rounded-lg px-2.5 py-1.5 text-left text-xs transition ${
                    active
                      ? "bg-[#0f4c81] font-semibold text-white shadow-xs"
                      : "font-medium text-slate-800 hover:bg-slate-200/80"
                  }`}
                >
                  <span className="flex min-w-0 items-center gap-1.5 truncate font-mono text-[11px]">
                    <Table2 className={`h-3.5 w-3.5 shrink-0 ${active ? "text-sky-200" : "text-slate-500"}`} />
                    <span className="truncate">{t.name}</span>
                  </span>
                  <span
                    className={`ml-2 shrink-0 font-mono text-[10px] font-semibold tabular-nums ${
                      active ? "text-sky-100" : "text-slate-600"
                    }`}
                  >
                    {t.row_estimate}
                  </span>
                </button>
              );
            })}
          </div>

          {selectedDb && (
            <div className="space-y-1.5 border-t border-slate-300/70 bg-white px-3 py-2 text-[11px] font-medium text-slate-700">
              <div className="flex items-center justify-between text-[10px] text-slate-500">
                <span>{currentDbMeta ? `${currentDbMeta.table_count} bảng · ${formatBytes(currentDbMeta.size_bytes)}` : ""}</span>
                {lastExportedPath && (
                  <button
                    type="button"
                    onClick={() => void birdApi.openInExplorer(lastExportedPath)}
                    className="inline-flex items-center gap-1 font-semibold text-sky-700 hover:underline"
                    title={lastExportedPath}
                  >
                    <FolderOpen className="h-3 w-3" /> Mở file
                  </button>
                )}
              </div>
              <div className="grid grid-cols-2 gap-1.5">
                <button
                  type="button"
                  disabled={transferring !== null || currentDbMeta?.is_system}
                  onClick={() => void handleImportSql()}
                  className="inline-flex items-center justify-center gap-1 rounded-md bg-emerald-50 px-2 py-1.5 font-semibold text-emerald-800 ring-1 ring-emerald-200 transition hover:bg-emerald-100 disabled:cursor-not-allowed disabled:opacity-45"
                  title={
                    currentDbMeta?.is_system
                      ? "Không import trực tiếp vào database hệ thống"
                      : `Import file .sql vào '${selectedDb}'`
                  }
                >
                  {transferring === "import" ? (
                    <Loader2 className="h-3 w-3 animate-spin" />
                  ) : (
                    <Upload className="h-3 w-3" />
                  )}
                  Import .sql
                </button>
                <button
                  type="button"
                  disabled={transferring !== null}
                  onClick={() => void handleExportSql()}
                  className="inline-flex items-center justify-center gap-1 rounded-md bg-slate-100 px-2 py-1.5 font-semibold text-slate-800 ring-1 ring-slate-200 transition hover:bg-sky-50 hover:text-sky-800 disabled:cursor-not-allowed disabled:opacity-45"
                  title={`Export '${selectedDb}' ra file .sql`}
                >
                  {transferring === "export" ? (
                    <Loader2 className="h-3 w-3 animate-spin" />
                  ) : (
                    <Download className="h-3 w-3" />
                  )}
                  Export .sql
                </button>
              </div>
            </div>
          )}
        </aside>
      )}

      {/* Main Full-Width Workspace */}
      <section className="flex min-w-0 flex-1 flex-col overflow-hidden bg-white">
        {/* Compact phpMyAdmin Action Bar */}
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200/80 bg-white px-3 py-2">
          <div className="flex flex-wrap items-center gap-1.5">
            {/* View Mode Toggle: Bird Studio vs phpMyAdmin */}
            <div className="flex items-center gap-0.5 rounded-lg bg-slate-200/75 p-0.5 ring-1 ring-slate-300/60">
              <button
                type="button"
                onClick={() => setViewMode("studio")}
                className={`inline-flex items-center gap-1 rounded-md px-2 py-1 text-xs font-bold transition ${
                  viewMode === "studio"
                    ? "bg-white text-slate-900 shadow-xs"
                    : "text-slate-600 hover:text-slate-900"
                }`}
                title="Chế độ Bird DB Studio tốc độ cao"
              >
                <Database className="h-3.5 w-3.5 text-emerald-700" />
                Studio
              </button>
              <button
                type="button"
                onClick={() => void handleSwitchToPhpMyAdminView()}
                className={`inline-flex items-center gap-1 rounded-md px-2 py-1 text-xs font-bold transition ${
                  viewMode === "phpmyadmin"
                    ? "bg-[#f89c0e] text-white shadow-xs"
                    : "text-slate-600 hover:text-slate-900"
                }`}
                title="Chế độ xem phpMyAdmin đầy đủ UI & tính năng ngay trong Bird"
              >
                <Globe className="h-3.5 w-3.5" />
                phpMyAdmin
              </button>
            </div>

            {viewMode === "studio" ? (
              <>
                {!sidebarOpen && (
                  <button
                    type="button"
                    onClick={() => setSidebarOpen(true)}
                    className="inline-flex items-center gap-1.5 rounded-lg bg-slate-100 px-2.5 py-1.5 text-xs font-semibold text-slate-700 transition hover:bg-slate-200"
                    title="Mở lại danh sách DB & Tables"
                  >
                    <PanelLeftOpen className="h-3.5 w-3.5" />
                    <span className="max-w-[140px] truncate font-mono">{selectedDb}</span>
                  </button>
                )}

                <div className="flex items-center gap-0.5 rounded-lg bg-slate-100 p-0.5">
                  {(
                    [
                      ["overview", "Tổng quan", LayoutList],
                      ["browse", "Duyệt", Table2],
                      ["structure", "Cấu trúc", Database],
                      ["sql", "SQL", Terminal],
                    ] as const
                  ).map(([key, label, Icon]) => (
                    <button
                      key={key}
                      type="button"
                      onClick={() => setSubTab(key)}
                      className={`inline-flex items-center gap-1 rounded-md px-2 py-1 text-xs font-semibold transition ${
                        subTab === key
                          ? "bg-white text-sky-700 shadow-2xs"
                          : "text-slate-600 hover:text-slate-900"
                      }`}
                    >
                      <Icon className="h-3.5 w-3.5" />
                      {label}
                    </button>
                  ))}
                </div>

                <button
                  type="button"
                  onClick={() => setSubTab("schema")}
                  className={`inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-xs font-semibold transition ${
                    subTab === "schema"
                      ? "bg-indigo-600 text-white shadow-sm shadow-indigo-600/20"
                      : "bg-indigo-50 text-indigo-800 hover:bg-indigo-100"
                  }`}
                  title="Biến toàn bộ bảng & khóa ngoại trong DB thành biểu đồ tương tác"
                >
                  <Network className="h-3.5 w-3.5" />
                  Sơ đồ Schema
                </button>
              </>
            ) : (
              <div className="flex flex-wrap items-center gap-1.5">
                <button
                  type="button"
                  onClick={() => navigatePhpMyAdmin(null, null, "home")}
                  className={`inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-xs font-semibold transition ${
                    !pmaLiveNav.db
                      ? "bg-slate-800 text-white shadow-2xs"
                      : "bg-slate-100 text-slate-700 hover:bg-slate-200"
                  }`}
                  title="Về trang chủ máy chủ MariaDB"
                >
                  <Home className="h-3.5 w-3.5" /> Trang chủ
                </button>
                <div className="inline-flex items-center gap-1 rounded-lg bg-emerald-50/90 px-2 py-1 ring-1 ring-emerald-200/90">
                  <Database className="h-3 w-3 shrink-0 text-emerald-700" />
                  <select
                    value={pmaLiveNav.db ?? ""}
                    onChange={(e) => {
                      const nextDb = e.target.value || null;
                      if (nextDb) {
                        setSelectedDb(nextDb);
                        navigatePhpMyAdmin(nextDb, null, "db");
                      } else {
                        navigatePhpMyAdmin(null, null, "home");
                      }
                    }}
                    className="max-w-[190px] cursor-pointer bg-transparent font-mono text-xs font-semibold text-emerald-900 outline-none"
                    title="Chuyển nhanh database trong phpMyAdmin"
                  >
                    <option value="">Máy chủ (tất cả DB)</option>
                    <optgroup label="Databases của bạn">
                      {databases
                        .filter((d) => !d.is_system)
                        .map((db) => (
                          <option key={db.name} value={db.name}>
                            {db.name}
                          </option>
                        ))}
                    </optgroup>
                    <optgroup label="Hệ thống">
                      {databases
                        .filter((d) => d.is_system)
                        .map((db) => (
                          <option key={db.name} value={db.name}>
                            {db.name}
                          </option>
                        ))}
                    </optgroup>
                  </select>
                </div>
                {pmaLiveNav.db && pmaLiveNav.table && (
                  <button
                    type="button"
                    onClick={() => navigatePhpMyAdmin(pmaLiveNav.db, pmaLiveNav.table, "table")}
                    className="inline-flex items-center gap-1 rounded-lg bg-sky-50 px-2.5 py-1.5 font-mono text-xs font-semibold text-sky-800 ring-1 ring-sky-200 transition hover:bg-sky-100"
                    title={`Đang mở bảng ${pmaLiveNav.db}.${pmaLiveNav.table}`}
                  >
                    <Table2 className="h-3 w-3" /> {pmaLiveNav.table}
                  </button>
                )}
                <button
                  type="button"
                  onClick={() => {
                    setPmaUrl(pmaLiveNav.url || pmaUrl);
                    setPmaReloadKey((k) => k + 1);
                  }}
                  className="inline-flex items-center gap-1 rounded-lg bg-slate-100 px-2.5 py-1.5 text-xs font-semibold text-slate-700 transition hover:bg-slate-200"
                  title="Tải lại trang phpMyAdmin hiện tại"
                >
                  <RefreshCw className="h-3.5 w-3.5" /> Tải lại
                </button>
                {snapshot.phpmyadmin_standalone && (
                  <span className="rounded-full bg-emerald-100 px-2.5 py-0.5 text-[11px] font-semibold text-emerald-900">
                    Bird Standalone {snapshot.phpmyadmin_version ? `v${snapshot.phpmyadmin_version}` : ""}
                  </span>
                )}
              </div>
            )}
          </div>

          <div className="flex shrink-0 items-center gap-2">
            {viewMode === "studio" && selectedDb && (
              <div className="hidden items-center gap-1 font-mono text-xs text-slate-500 2xl:flex">
                <button
                  type="button"
                  onClick={() => setSubTab("overview")}
                  className="font-semibold text-emerald-700 hover:underline"
                >
                  {selectedDb}
                </button>
                {selectedTable && subTab !== "overview" && subTab !== "schema" && (
                  <>
                    <span>›</span>
                    <span className="font-semibold text-slate-800">{selectedTable}</span>
                  </>
                )}
              </div>
            )}

            <button
              type="button"
              onClick={() => void handleOpenPhpMyAdminInBrowser()}
              disabled={!snapshot.phpmyadmin_available || startingProxyForPma}
              className="inline-flex items-center gap-1.5 rounded-lg bg-sky-600 px-3 py-1.5 text-xs font-semibold text-white shadow-2xs transition hover:bg-sky-700 disabled:opacity-45"
              title="Mở phpMyAdmin bản gốc trên trình duyệt (đúng DB/bảng đang chọn, không cần Apache)"
            >
              {startingProxyForPma ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <ExternalLink className="h-3.5 w-3.5" />
              )}
              Mở trình duyệt
            </button>
          </div>
        </div>

        {/* FULL PHPMYADMIN VIEW MODE */}
        {viewMode === "phpmyadmin" && (
          <div className="flex flex-1 flex-col overflow-hidden bg-[#f8fafc]">
            {!snapshot.phpmyadmin_available ? (
              <div className="flex flex-1 flex-col items-center justify-center gap-3 p-8 text-center text-xs text-slate-500">
                <p className="text-sm font-bold text-slate-900">Chưa cài đặt phpMyAdmin độc lập cho Bird</p>
                <p className="max-w-md">
                  Bird sẽ tự tải phpMyAdmin chính thức vào <code className="rounded bg-slate-200 px-1.5 py-0.5">Bird\runtime\phpmyadmin</code> và cấu hình sẵn, hoàn toàn không phụ thuộc XAMPP.
                </p>
                <button
                  type="button"
                  disabled={installingPma}
                  onClick={async () => {
                    setInstallingPma(true);
                    await onInstallPhpMyAdmin();
                    setInstallingPma(false);
                  }}
                  className="inline-flex items-center gap-2 rounded-lg bg-indigo-600 px-4 py-2 text-xs font-semibold text-white shadow-sm hover:bg-indigo-700 disabled:opacity-50"
                >
                  {installingPma ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <Download className="h-3.5 w-3.5" />
                  )}
                  Tải & cài phpMyAdmin độc lập
                </button>
              </div>
            ) : !snapshot.proxy.running ? (
              <div className="flex flex-1 flex-col items-center justify-center gap-3 p-8 text-center">
                <div className="flex h-12 w-12 items-center justify-center rounded-2xl bg-amber-100 text-amber-700">
                  <Globe className="h-6 w-6" />
                </div>
                <p className="text-sm font-bold text-slate-900">
                  Cần bật HTTP Proxy của Bird để chạy phpMyAdmin
                </p>
                <p className="max-w-md text-xs text-slate-500">
                  Bird chạy trực tiếp phpMyAdmin qua Rust FastCGI + PHP {snapshot.default_php}, không cần Apache.
                </p>
                <button
                  type="button"
                  disabled={startingProxyForPma}
                  onClick={() => void handleSwitchToPhpMyAdminView()}
                  className="inline-flex items-center gap-2 rounded-lg bg-sky-600 px-4 py-2 text-xs font-semibold text-white shadow-sm hover:bg-sky-700 disabled:opacity-50"
                >
                  {startingProxyForPma ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <Play className="h-3.5 w-3.5 fill-current" />
                  )}
                  Bật HTTP Proxy & mở phpMyAdmin
                </button>
              </div>
            ) : (
              <iframe
                key={`${pmaUrl}#${pmaReloadKey}`}
                src={pmaUrl}
                title="phpMyAdmin"
                className="h-full w-full flex-1 border-0 bg-white"
              />
            )}
          </div>
        )}

        {/* TAB 1: DB Overview (phpMyAdmin Tables Summary) */}
        {viewMode === "studio" && subTab === "overview" && (
          <div className="flex-1 overflow-auto bg-[#f8fafc] p-5">
            <div className="bird-card overflow-hidden rounded-xl">
              <div className="flex flex-wrap items-center justify-between gap-2 bg-slate-50 px-5 py-3">
                <div>
                  <h2 className="font-mono text-sm font-bold text-slate-900">
                    {selectedDb}
                  </h2>
                  <p className="text-xs text-slate-500">
                    {tables.length} bảng · Tổng dung lượng {currentDbMeta ? formatBytes(currentDbMeta.size_bytes) : "0 B"}
                  </p>
                </div>
                <div className="flex flex-wrap items-center gap-2">
                  <button
                    type="button"
                    disabled={transferring !== null || currentDbMeta?.is_system}
                    onClick={() => void handleImportSql()}
                    className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3 py-2 text-xs font-semibold text-white shadow-xs hover:bg-emerald-700 disabled:cursor-not-allowed disabled:opacity-45"
                  >
                    {transferring === "import" ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    ) : (
                      <Upload className="h-3.5 w-3.5" />
                    )}
                    Import .sql
                  </button>
                  <button
                    type="button"
                    disabled={transferring !== null}
                    onClick={() => void handleExportSql()}
                    className="inline-flex items-center gap-1.5 rounded-lg bg-white px-3 py-2 text-xs font-semibold text-slate-700 ring-1 ring-slate-200 hover:bg-sky-50 hover:text-sky-800 disabled:cursor-not-allowed disabled:opacity-45"
                  >
                    {transferring === "export" ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    ) : (
                      <Download className="h-3.5 w-3.5" />
                    )}
                    Export .sql
                  </button>
                  <button
                    type="button"
                    onClick={() => setSubTab("schema")}
                    className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3.5 py-2 text-xs font-semibold text-white shadow-xs hover:bg-indigo-700"
                  >
                    <Network className="h-3.5 w-3.5" /> Xem biểu đồ Schema
                  </button>
                  {currentDbMeta && !currentDbMeta.is_system && (
                    <button
                      type="button"
                      onClick={() => setConfirmDropDb(currentDbMeta)}
                      className="inline-flex items-center gap-1.5 rounded-lg bg-rose-50 px-3 py-2 text-xs font-semibold text-rose-700 ring-1 ring-rose-200 hover:bg-rose-100"
                    >
                      <Trash2 className="h-3.5 w-3.5" /> Xoá DB
                    </button>
                  )}
                </div>
              </div>

              <table className="w-full text-left text-xs">
                <thead className="bg-slate-50/70 text-[11px] font-semibold uppercase tracking-wider text-slate-500">
                  <tr>
                    {(
                      [
                        ["name", "Bảng", "px-5 text-left"],
                        ["engine", "Engine", "px-4 text-left"],
                        ["row_estimate", "Số dòng (ước tính)", "px-4 text-right"],
                        ["size_bytes", "Dung lượng", "px-4 text-right"],
                      ] as const
                    ).map(([key, label, cls]) => {
                      const active = overviewSort.key === key;
                      return (
                        <th
                          key={key}
                          onClick={() => handleToggleOverviewSort(key)}
                          className={`cursor-pointer select-none py-2.5 transition hover:bg-slate-100 hover:text-slate-900 ${cls} ${
                            active ? "text-sky-800" : ""
                          }`}
                        >
                          <span className={`inline-flex items-center gap-1 ${cls.includes("text-right") ? "justify-end" : ""}`}>
                            {label}
                            {active ? (
                              overviewSort.dir === "asc" ? (
                                <ArrowUp className="h-3 w-3 text-sky-600" />
                              ) : (
                                <ArrowDown className="h-3 w-3 text-sky-600" />
                              )
                            ) : (
                              <ArrowUpDown className="h-3 w-3 opacity-35" />
                            )}
                          </span>
                        </th>
                      );
                    })}
                    <th className="px-4 py-2.5">Collation</th>
                    <th className="px-5 py-2.5 text-right">Thao tác</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-slate-100 bg-white">
                  {[...tables]
                    .sort((a, b) => {
                      const mul = overviewSort.dir === "asc" ? 1 : -1;
                      if (overviewSort.key === "row_estimate") return (a.row_estimate - b.row_estimate) * mul;
                      if (overviewSort.key === "size_bytes") return (a.size_bytes - b.size_bytes) * mul;
                      return a[overviewSort.key].localeCompare(b[overviewSort.key]) * mul;
                    })
                    .map((t) => (
                    <tr key={t.name} className="transition hover:bg-sky-50/50">
                      <td className="px-5 py-2.5 font-mono font-semibold text-slate-900">
                        {t.name}
                      </td>
                      <td className="px-4 py-2.5">
                        <span className="rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-medium text-slate-600">
                          {t.engine}
                        </span>
                      </td>
                      <td className="px-4 py-2.5 text-right font-mono tabular-nums text-slate-700">
                        {t.row_estimate.toLocaleString()}
                      </td>
                      <td className="px-4 py-2.5 text-right font-mono tabular-nums text-slate-600">
                        {formatBytes(t.size_bytes)}
                      </td>
                      <td className="px-4 py-2.5 font-mono text-[11px] text-slate-500">
                        {t.collation}
                      </td>
                      <td className="whitespace-nowrap px-5 py-2.5 text-right">
                        <div className="inline-flex gap-1.5">
                          <button
                            type="button"
                            onClick={() => {
                              if (t.name !== selectedTable) {
                                setSortBy(null);
                                setSortDir("asc");
                              }
                              setSelectedTable(t.name);
                              setPage(1);
                              setSubTab("browse");
                            }}
                            className="rounded-md bg-sky-50 px-2.5 py-1 text-[11px] font-semibold text-sky-800 hover:bg-sky-100"
                          >
                            Duyệt
                          </button>
                          <button
                            type="button"
                            onClick={() => {
                              setSelectedTable(t.name);
                              setSubTab("structure");
                            }}
                            className="rounded-md bg-slate-100 px-2.5 py-1 text-[11px] font-semibold text-slate-700 hover:bg-slate-200"
                          >
                            Cấu trúc
                          </button>
                        </div>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        )}

        {/* TAB 2: Browse Data (Full-width phpMyAdmin Data Grid) */}
        {viewMode === "studio" && subTab === "browse" && (
          <div className="flex flex-1 flex-col overflow-hidden">
            <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-100 bg-[#f8fafc] px-4 py-2">
              <div className="flex items-center gap-2">
                <div className="relative">
                  <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-slate-400" />
                  <input
                    value={searchText}
                    onChange={(e) => setSearchText(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") {
                        setPage(1);
                        void loadTableContent();
                      }
                    }}
                    placeholder="Lọc nhanh mọi cột (Enter)..."
                    className="w-72 rounded-lg bg-white py-1.5 pl-8 pr-3 text-xs text-slate-800 placeholder-slate-400 ring-1 ring-slate-200/90 outline-none focus:ring-2 focus:ring-sky-500/50"
                  />
                </div>
                <button
                  type="button"
                  onClick={() => {
                    setPage(1);
                    void loadTableContent();
                  }}
                  className="rounded-lg bg-white px-3 py-1.5 text-xs font-semibold text-slate-700 ring-1 ring-slate-200/90 hover:bg-slate-50"
                >
                  Tìm
                </button>
                {sortBy && (
                  <button
                    type="button"
                    onClick={() => {
                      setSortBy(null);
                      setSortDir("asc");
                      setPage(1);
                    }}
                    className="inline-flex items-center gap-1 rounded-lg bg-sky-50 px-2.5 py-1.5 font-mono text-[11px] font-semibold text-sky-800 ring-1 ring-sky-200 transition hover:bg-sky-100"
                    title="Bấm để bỏ sắp xếp"
                  >
                    {sortDir === "asc" ? (
                      <ArrowUp className="h-3 w-3" />
                    ) : (
                      <ArrowDown className="h-3 w-3" />
                    )}
                    {sortBy} {sortDir.toUpperCase()}
                    <X className="ml-0.5 h-3 w-3 opacity-70" />
                  </button>
                )}
              </div>

              {rowsPage && (
                <div className="flex items-center gap-3 text-xs text-slate-600">
                  <span className="tabular-nums">
                    <strong className="text-slate-900">{rowsPage.total_rows.toLocaleString()}</strong> dòng ·{" "}
                    <span className="font-semibold text-emerald-700">{rowsPage.duration_ms}ms</span>
                  </span>

                  <select
                    value={pageSize}
                    onChange={(e) => {
                      setPageSize(Number(e.target.value));
                      setPage(1);
                    }}
                    className="rounded-md bg-white px-2 py-1 text-xs font-medium text-slate-700 ring-1 ring-slate-200"
                  >
                    <option value={25}>25 / trang</option>
                    <option value={50}>50 / trang</option>
                    <option value={100}>100 / trang</option>
                  </select>

                  <div className="flex items-center gap-1">
                    <button
                      type="button"
                      disabled={page <= 1}
                      onClick={() => setPage((p) => Math.max(1, p - 1))}
                      className="rounded-md bg-white p-1 text-slate-700 ring-1 ring-slate-200 hover:bg-slate-50 disabled:opacity-35"
                    >
                      <ChevronLeft className="h-4 w-4" />
                    </button>
                    <span className="px-2 font-mono text-xs font-semibold text-slate-700">
                      {page}/{totalPages}
                    </span>
                    <button
                      type="button"
                      disabled={page >= totalPages}
                      onClick={() => setPage((p) => Math.min(totalPages, p + 1))}
                      className="rounded-md bg-white p-1 text-slate-700 ring-1 ring-slate-200 hover:bg-slate-50 disabled:opacity-35"
                    >
                      <ChevronRight className="h-4 w-4" />
                    </button>
                  </div>
                </div>
              )}
            </div>

            <div className="flex-1 overflow-auto bg-white">
              {tables.length === 0 && loadedTablesDb === selectedDb ? (
                <div className="flex flex-col items-center justify-center gap-3 py-16 text-center text-xs text-slate-500">
                  <p>
                    Database <strong className="font-mono text-slate-800">{selectedDb}</strong> chưa có bảng nào.
                  </p>
                  {currentDbMeta && !currentDbMeta.is_system && (
                    <button
                      type="button"
                      disabled={transferring !== null}
                      onClick={() => void handleImportSql()}
                      className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3.5 py-2 text-xs font-semibold text-white shadow-xs hover:bg-emerald-700 disabled:opacity-50"
                    >
                      {transferring === "import" ? (
                        <Loader2 className="h-3.5 w-3.5 animate-spin" />
                      ) : (
                        <Upload className="h-3.5 w-3.5" />
                      )}
                      Import file .sql vào {selectedDb}
                    </button>
                  )}
                </div>
              ) : !rowsPage ? (
                <div className="py-12 text-center text-xs text-slate-500">
                  Chọn một bảng ở cột bên trái để xem dữ liệu.
                </div>
              ) : rowsPage.rows.length === 0 ? (
                <div className="py-12 text-center text-xs text-slate-500">
                  Bảng này không có dữ liệu khớp.
                </div>
              ) : (
                <table className="w-full border-collapse text-left text-xs">
                  <thead className="sticky top-0 z-10 bg-slate-100 font-mono text-[11px] font-bold text-slate-800">
                    <tr>
                      <th className="w-10 border-b border-r border-slate-300 px-2 py-2.5 text-center text-slate-500">
                        #
                      </th>
                      {rowsPage.columns.map((c) => {
                        const isSorted = sortBy === c;
                        return (
                          <th
                            key={c}
                            onClick={() => handleToggleColumnSort(c)}
                            className={`group/th cursor-pointer select-none whitespace-nowrap border-b border-r border-slate-300 px-3 py-2.5 transition ${
                              isSorted
                                ? "bg-sky-100/90 text-sky-950"
                                : "hover:bg-slate-200/80 hover:text-slate-950"
                            }`}
                            title={
                              isSorted
                                ? sortDir === "asc"
                                  ? `Đang sắp xếp ${c} tăng dần — bấm để giảm dần`
                                  : `Đang sắp xếp ${c} giảm dần — bấm để bỏ sắp xếp`
                                : `Sắp xếp theo cột '${c}'`
                            }
                          >
                            <span className="inline-flex items-center gap-1.5">
                              <span>{c}</span>
                              {isSorted ? (
                                sortDir === "asc" ? (
                                  <ArrowUp className="h-3.5 w-3.5 shrink-0 text-sky-700" />
                                ) : (
                                  <ArrowDown className="h-3.5 w-3.5 shrink-0 text-sky-700" />
                                )
                              ) : (
                                <ArrowUpDown className="h-3 w-3 shrink-0 text-slate-400 opacity-0 transition group-hover/th:opacity-100" />
                              )}
                            </span>
                          </th>
                        );
                      })}
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-slate-200/80 font-mono text-[11px]">
                    {rowsPage.rows.map((row, rIdx) => (
                      <tr key={rIdx} className="group transition even:bg-slate-50/75 hover:bg-sky-50">
                        <td className="border-r border-slate-200/70 px-2 py-2 text-center">
                          <button
                            type="button"
                            onClick={() => setInspectRow({ columns: rowsPage.columns, values: row })}
                            className="rounded p-0.5 text-slate-500 transition hover:bg-sky-100 hover:text-sky-800"
                            title="Xem đầy đủ toàn bộ cột của dòng này"
                          >
                            <Eye className="h-3.5 w-3.5" />
                          </button>
                        </td>
                        {row.map((val, cIdx) => (
                          <td
                            key={cIdx}
                            onClick={() => {
                              if (val !== null) {
                                void navigator.clipboard.writeText(val);
                                onNotify("Đã copy giá trị ô vào clipboard");
                              }
                            }}
                            title={val ?? "NULL"}
                            className="max-w-[320px] cursor-pointer truncate border-r border-slate-200/60 px-3 py-2"
                          >
                            {val === null ? (
                              <span className="rounded bg-slate-200/80 px-1.5 py-0.5 text-[10px] font-semibold italic text-slate-600">
                                NULL
                              </span>
                            ) : (
                              <span className="text-slate-900">{val}</span>
                            )}
                          </td>
                        ))}
                      </tr>
                    ))}
                  </tbody>
                </table>
              )}
            </div>
          </div>
        )}

        {/* TAB 3: Structure */}
        {viewMode === "studio" && subTab === "structure" && (
          <div className="flex-1 overflow-auto bg-[#f8fafc] p-5">
            <div className="bird-card overflow-hidden rounded-xl">
              <table className="w-full text-left text-xs">
                <thead className="bg-slate-50 text-[11px] font-semibold uppercase text-slate-500">
                  <tr>
                    <th className="px-4 py-3">Cột</th>
                    <th className="px-4 py-3">Kiểu dữ liệu</th>
                    <th className="px-4 py-3">Nullable</th>
                    <th className="px-4 py-3">Key</th>
                    <th className="px-4 py-3">Default</th>
                    <th className="px-4 py-3">Extra</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-slate-100 bg-white font-mono text-[11px]">
                  {columnsMeta.map((c) => (
                    <tr key={c.name} className="hover:bg-slate-50">
                      <td className="px-4 py-2.5 font-semibold text-slate-900">{c.name}</td>
                      <td className="px-4 py-2.5 text-sky-700">{c.data_type}</td>
                      <td className="px-4 py-2.5 text-slate-500">{c.nullable ? "YES" : "NO"}</td>
                      <td className="px-4 py-2.5">
                        {c.key && (
                          <span className="rounded-full bg-amber-100 px-2 py-0.5 text-[10px] font-bold text-amber-900">
                            {c.key}
                          </span>
                        )}
                      </td>
                      <td className="px-4 py-2.5 text-slate-500">{c.default_value ?? "NULL"}</td>
                      <td className="px-4 py-2.5 text-emerald-700">{c.extra}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        )}

        {/* TAB 4: Convex-style Interactive Schema Graph */}
        {viewMode === "studio" && subTab === "schema" && (
          schemaLoading || !schemaGraph ? (
            <div className="flex flex-1 items-center justify-center gap-2 bg-[#f8fafc] text-xs text-slate-500">
              <Loader2 className="h-4 w-4 animate-spin text-indigo-600" />
              Đang dựng biểu đồ Schema cho <strong>{selectedDb}</strong>...
            </div>
          ) : (
            <SchemaGraphView
              graph={schemaGraph}
              selectedTable={selectedTable}
              onSelectTable={(t) => setSelectedTable(t)}
              onOpenTableData={(t) => {
                setSelectedTable(t);
                setPage(1);
                setSubTab("browse");
              }}
            />
          )
        )}

        {/* TAB 5: SQL Console */}
        {viewMode === "studio" && subTab === "sql" && (
          <div className="flex flex-1 flex-col overflow-hidden">
            <div className="border-b border-slate-200/80 bg-[#f8fafc] p-4">
              <textarea
                value={sqlText}
                onChange={(e) => setSqlText(e.target.value)}
                onKeyDown={(e) => {
                  if (e.ctrlKey && e.key === "Enter") {
                    e.preventDefault();
                    void runSql();
                  }
                }}
                rows={5}
                spellCheck={false}
                className="w-full rounded-xl bg-white p-3.5 font-mono text-xs text-slate-900 shadow-2xs outline-none ring-1 ring-slate-200 focus:ring-2 focus:ring-sky-500/50"
                placeholder="Nhập câu lệnh SQL... (Ctrl + Enter để chạy)"
              />
              <div className="mt-3 flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2 text-xs text-slate-600">
                  <Terminal className="h-3.5 w-3.5 text-sky-600" />
                  <span>
                    DB: <strong className="text-emerald-700">{selectedDb ?? "(chưa chọn)"}</strong>
                  </span>
                  {selectedTable && (
                    <button
                      type="button"
                      onClick={() => setSqlText(`SELECT * FROM \`${selectedTable}\` LIMIT 50;`)}
                      className="rounded-md bg-white px-2.5 py-1 text-[11px] font-semibold text-slate-700 ring-1 ring-slate-200 hover:bg-sky-50 hover:text-sky-700"
                    >
                      SELECT * {selectedTable}
                    </button>
                  )}
                </div>
                <div className="flex items-center gap-2">
                  {selectedDb && !currentDbMeta?.is_system && (
                    <button
                      type="button"
                      disabled={transferring !== null}
                      onClick={() => void handleImportSql()}
                      className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-50 px-3.5 py-2 text-xs font-semibold text-emerald-800 ring-1 ring-emerald-200 hover:bg-emerald-100 disabled:opacity-50"
                    >
                      {transferring === "import" ? (
                        <Loader2 className="h-3.5 w-3.5 animate-spin" />
                      ) : (
                        <Upload className="h-3.5 w-3.5" />
                      )}
                      Import file .sql
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => void runSql()}
                    disabled={loading}
                    className="inline-flex items-center gap-1.5 rounded-lg bg-sky-600 px-4 py-2 text-xs font-semibold text-white shadow-sm hover:bg-sky-700 disabled:opacity-50"
                  >
                    <Play className="h-3.5 w-3.5 fill-current" /> Chạy SQL (Ctrl+Enter)
                  </button>
                </div>
              </div>
            </div>

            <div className="flex-1 overflow-auto bg-white p-4">
              {!sqlResult ? (
                <div className="py-10 text-center text-xs text-slate-500">
                  Kết quả câu lệnh SQL sẽ hiển thị tại đây.
                </div>
              ) : !sqlResult.is_result_set ? (
                <div className="rounded-lg border-l-4 border-emerald-500 bg-emerald-50 p-3.5 text-xs font-medium text-emerald-900">
                  {sqlResult.message} ({sqlResult.duration_ms} ms)
                </div>
              ) : (
                <div className="space-y-2.5">
                  <div className="flex items-center justify-between text-xs text-slate-600">
                    <span>
                      {sqlResult.message} · <strong className="text-emerald-700">{sqlResult.duration_ms} ms</strong>
                    </span>
                    <button
                      type="button"
                      onClick={() => {
                        void navigator.clipboard.writeText(JSON.stringify(sqlResult.rows, null, 2));
                        onNotify("Đã copy JSON kết quả");
                      }}
                      className="inline-flex items-center gap-1 rounded-md bg-slate-100 px-2.5 py-1 text-xs font-medium text-slate-700 hover:bg-slate-200"
                    >
                      <Copy className="h-3 w-3" /> Copy JSON
                    </button>
                  </div>
                  <table className="w-full border-collapse text-left font-mono text-[11px]">
                    <thead className="sticky top-0 bg-slate-50 text-slate-700">
                      <tr>
                        {sqlResult.columns.map((c) => (
                          <th key={c} className="whitespace-nowrap border border-slate-200 px-3 py-2 font-semibold">
                            {c}
                          </th>
                        ))}
                      </tr>
                    </thead>
                    <tbody>
                      {sqlResult.rows.map((r, idx) => (
                        <tr key={idx} className="hover:bg-sky-50/50">
                          {r.map((cell, ci) => (
                            <td key={ci} className="max-w-[320px] truncate border border-slate-100 px-3 py-1.5 text-slate-800">
                              {cell === null ? <span className="italic text-slate-400">NULL</span> : cell}
                            </td>
                          ))}
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}
            </div>
          </div>
        )}
      </section>

      {/* Confirm Drop Database Modal */}
      {confirmDropDb && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/35 p-6 backdrop-blur-[1px]"
          onClick={() => !droppingDb && setConfirmDropDb(null)}
        >
          <div
            className="w-full max-w-md overflow-hidden rounded-2xl bg-white shadow-2xl"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-start gap-3 border-b border-slate-100 px-5 py-4">
              <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-rose-100 text-rose-600">
                <AlertTriangle className="h-5 w-5" />
              </div>
              <div className="min-w-0 flex-1">
                <h3 className="text-sm font-bold text-slate-900">Xoá database?</h3>
                <p className="mt-1 text-xs leading-relaxed text-slate-600">
                  Bạn sắp chạy <code className="rounded bg-rose-50 px-1.5 py-0.5 font-mono text-rose-700">DROP DATABASE `{confirmDropDb.name}`</code>{" "}
                  ({confirmDropDb.table_count} bảng · {formatBytes(confirmDropDb.size_bytes)}). Toàn bộ dữ liệu sẽ bị xoá vĩnh viễn và không thể khôi phục.
                </p>
              </div>
            </div>
            <div className="flex items-center justify-end gap-2 bg-slate-50 px-5 py-3">
              <button
                type="button"
                disabled={droppingDb}
                onClick={() => setConfirmDropDb(null)}
                className="rounded-lg bg-white px-3.5 py-2 text-xs font-semibold text-slate-700 ring-1 ring-slate-200 hover:bg-slate-100 disabled:opacity-50"
              >
                Huỷ
              </button>
              <button
                type="button"
                disabled={droppingDb}
                onClick={() => void handleDropDatabase()}
                className="inline-flex items-center gap-1.5 rounded-lg bg-rose-600 px-4 py-2 text-xs font-semibold text-white shadow-xs hover:bg-rose-700 disabled:opacity-50"
              >
                {droppingDb ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <Trash2 className="h-3.5 w-3.5" />
                )}
                Xoá vĩnh viễn
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Row Inspector Modal for Long Content / JSON */}
      {inspectRow && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/25 p-6 backdrop-blur-[1px]"
          onClick={() => setInspectRow(null)}
        >
          <div
            className="flex max-h-[82vh] w-full max-w-2xl flex-col overflow-hidden rounded-2xl bg-white shadow-2xl"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-center justify-between border-b border-slate-100 px-5 py-3.5">
              <div className="font-mono text-xs font-bold text-slate-900">
                Chi tiết dòng · {selectedDb}.{selectedTable}
              </div>
              <button
                type="button"
                onClick={() => setInspectRow(null)}
                className="rounded-lg bg-slate-100 p-1 text-slate-500 hover:bg-slate-200 hover:text-slate-900"
              >
                <X className="h-4 w-4" />
              </button>
            </div>
            <div className="divide-y divide-slate-100 overflow-auto p-5">
              {inspectRow.columns.map((col, idx) => {
                const v = inspectRow.values[idx];
                return (
                  <div key={col} className="grid grid-cols-12 gap-3 py-2.5 text-xs">
                    <div className="col-span-4 font-mono font-semibold text-slate-500">{col}</div>
                    <div className="col-span-8 break-words whitespace-pre-wrap font-mono text-slate-900">
                      {v === null ? (
                        <span className="rounded bg-slate-100 px-1.5 py-0.5 text-[10px] italic text-slate-400">
                          NULL
                        </span>
                      ) : (
                        v
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

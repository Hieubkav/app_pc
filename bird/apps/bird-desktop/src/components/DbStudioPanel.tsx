import { useCallback, useEffect, useState } from "react";
import {
  ChevronLeft,
  ChevronRight,
  Copy,
  Database,
  Download,
  ExternalLink,
  Eye,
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
  onOpenUrl: (url: string) => void;
  onNotify: (msg: string, isError?: boolean) => void;
}

type StudioTab = "overview" | "browse" | "structure" | "schema" | "sql";

export function DbStudioPanel({ snapshot, onStartMysql, onOpenUrl, onNotify }: Props) {
  const [databases, setDatabases] = useState<DatabaseSummary[]>([]);
  const [selectedDb, setSelectedDb] = useState<string | null>(null);
  const [tables, setTables] = useState<TableSummary[]>([]);
  const [selectedTable, setSelectedTable] = useState<string | null>(null);
  const [subTab, setSubTab] = useState<StudioTab>("browse");
  const [sidebarOpen, setSidebarOpen] = useState(true);
  const [tableFilter, setTableFilter] = useState("");

  const [rowsPage, setRowsPage] = useState<TableRowsPage | null>(null);
  const [columnsMeta, setColumnsMeta] = useState<ColumnMeta[]>([]);
  const [schemaGraph, setSchemaGraph] = useState<DatabaseSchemaGraph | null>(null);
  const [schemaLoading, setSchemaLoading] = useState(false);

  const [page, setPage] = useState(1);
  const [pageSize, setPageSize] = useState(50);
  const [searchText, setSearchText] = useState("");
  const [inspectRow, setInspectRow] = useState<{ columns: string[]; values: (string | null)[] } | null>(null);

  const [sqlText, setSqlText] = useState("SELECT VERSION() AS mariadb_version, NOW() AS server_time;");
  const [sqlResult, setSqlResult] = useState<SqlQueryResult | null>(null);
  const [loading, setLoading] = useState(false);
  const [newDbName, setNewDbName] = useState("");
  const [showNewDb, setShowNewDb] = useState(false);

  const mysqlUp = snapshot.mysql.mode !== "stopped";

  const loadDatabases = useCallback(async () => {
    if (!mysqlUp) return;
    setLoading(true);
    try {
      const list = await birdApi.dbListDatabases();
      setDatabases(list);
      setSelectedDb((prev) => {
        if (prev && list.some((d) => d.name === prev)) return prev;
        return list.find((d) => !d.is_system)?.name ?? list[0]?.name ?? null;
      });
    } catch (e) {
      onNotify(String(e), true);
    } finally {
      setLoading(false);
    }
  }, [mysqlUp, onNotify]);

  useEffect(() => {
    if (mysqlUp) {
      void loadDatabases();
    } else {
      setDatabases([]);
      setTables([]);
      setRowsPage(null);
      setSchemaGraph(null);
    }
  }, [mysqlUp, loadDatabases]);

  useEffect(() => {
    if (!mysqlUp || !selectedDb) return;
    let cancelled = false;
    setSchemaGraph(null);
    (async () => {
      try {
        const list = await birdApi.dbListTables(selectedDb);
        if (cancelled) return;
        setTables(list);
        setSelectedTable((prev) =>
          prev && list.some((t) => t.name === prev) ? prev : list[0]?.name ?? null
        );
        setPage(1);
        setSearchText("");
        setTableFilter("");
      } catch (e) {
        if (!cancelled) onNotify(String(e), true);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [mysqlUp, selectedDb, onNotify]);

  const loadTableContent = useCallback(async () => {
    if (!mysqlUp || !selectedDb || !selectedTable) return;
    setLoading(true);
    try {
      const [pageRes, colsRes] = await Promise.all([
        birdApi.dbBrowseTable(selectedDb, selectedTable, page, pageSize, searchText || undefined),
        birdApi.dbDescribeTable(selectedDb, selectedTable),
      ]);
      setRowsPage(pageRes);
      setColumnsMeta(colsRes);
    } catch (e) {
      onNotify(String(e), true);
    } finally {
      setLoading(false);
    }
  }, [mysqlUp, selectedDb, selectedTable, page, pageSize, searchText, onNotify]);

  useEffect(() => {
    if (selectedDb && selectedTable && mysqlUp && (subTab === "browse" || subTab === "structure")) {
      void loadTableContent();
    }
  }, [selectedDb, selectedTable, page, pageSize, mysqlUp, subTab, loadTableContent]);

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

  const runSql = async () => {
    if (!sqlText.trim()) return;
    setLoading(true);
    try {
      const res = await birdApi.dbExecuteSql(selectedDb, sqlText);
      setSqlResult(res);
      onNotify(`${res.message} (${res.duration_ms} ms)`);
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
      {/* phpMyAdmin-style Collapsible Left Tree Sidebar */}
      {sidebarOpen && (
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
                  onClick={() => void loadDatabases()}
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
                  placeholder="ten_db_moi"
                  className="flex-1 rounded-md bg-white px-2.5 py-1.5 text-xs text-slate-800 ring-1 ring-slate-200 outline-none focus:ring-2 focus:ring-emerald-500"
                />
                <button
                  type="button"
                  onClick={async () => {
                    if (!newDbName.trim()) return;
                    try {
                      await birdApi.dbCreateDatabase(newDbName.trim());
                      onNotify(`Đã tạo database '${newDbName.trim()}'`);
                      setNewDbName("");
                      setShowNewDb(false);
                      await loadDatabases();
                    } catch (e) {
                      onNotify(String(e), true);
                    }
                  }}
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
            <div className="flex items-center justify-between border-t border-slate-300/70 bg-white px-3 py-2 text-[11px] font-medium text-slate-700">
              <span>{currentDbMeta ? formatBytes(currentDbMeta.size_bytes) : ""}</span>
              <button
                type="button"
                onClick={async () => {
                  try {
                    const file = await birdApi.dbBackupDatabase(selectedDb);
                    onNotify(`Backup thành công: ${file}`);
                  } catch (e) {
                    onNotify(String(e), true);
                  }
                }}
                className="inline-flex items-center gap-1 rounded-md bg-slate-100 px-2.5 py-1 font-semibold text-slate-800 ring-1 ring-slate-200 transition hover:bg-sky-50 hover:text-sky-800"
              >
                <Download className="h-3 w-3" /> Backup .sql
              </button>
            </div>
          )}
        </aside>
      )}

      {/* Main Full-Width Workspace */}
      <section className="flex min-w-0 flex-1 flex-col overflow-hidden bg-white">
        {/* Compact phpMyAdmin Action Bar */}
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200/80 bg-white px-4 py-2">
          <div className="flex flex-wrap items-center gap-2">
            {!sidebarOpen && (
              <button
                type="button"
                onClick={() => setSidebarOpen(true)}
                className="inline-flex items-center gap-1.5 rounded-lg bg-slate-100 px-2.5 py-1.5 text-xs font-semibold text-slate-700 transition hover:bg-slate-200"
                title="Mở lại danh sách DB & Tables"
              >
                <PanelLeftOpen className="h-3.5 w-3.5" />
                <span className="font-mono">{selectedDb}</span>
              </button>
            )}

            <div className="flex items-center gap-1 rounded-lg bg-slate-100 p-1">
              {(
                [
                  ["overview", "Tổng quan DB", LayoutList],
                  ["browse", "Duyệt dữ liệu", Table2],
                  ["structure", "Cấu trúc", Database],
                  ["sql", "SQL", Terminal],
                ] as const
              ).map(([key, label, Icon]) => (
                <button
                  key={key}
                  type="button"
                  onClick={() => setSubTab(key)}
                  className={`inline-flex items-center gap-1.5 rounded-md px-2.5 py-1 text-xs font-semibold transition ${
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
              className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-semibold transition ${
                subTab === "schema"
                  ? "bg-indigo-600 text-white shadow-sm shadow-indigo-600/20"
                  : "bg-indigo-50 text-indigo-800 hover:bg-indigo-100"
              }`}
              title="Biến toàn bộ bảng & khóa ngoại trong DB thành biểu đồ tương tác dạng Convex"
            >
              <Network className="h-3.5 w-3.5" />
              Sơ đồ Schema (Convex)
            </button>
          </div>

          <div className="flex items-center gap-2.5">
            {selectedDb && (
              <div className="hidden items-center gap-1 font-mono text-xs text-slate-500 xl:flex">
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
              onClick={() => onOpenUrl(snapshot.phpmyadmin_url)}
              disabled={!snapshot.proxy.running || !snapshot.phpmyadmin_available}
              className="inline-flex items-center gap-1 rounded-lg bg-slate-100 px-2.5 py-1.5 text-xs font-semibold text-slate-700 transition hover:bg-slate-200 disabled:opacity-45"
              title="Mở phpMyAdmin bản gốc (chạy qua Bird, không cần Apache)"
            >
              <ExternalLink className="h-3.5 w-3.5" /> phpMyAdmin
            </button>
          </div>
        </div>

        {/* TAB 1: DB Overview (phpMyAdmin Tables Summary) */}
        {subTab === "overview" && (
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
                <button
                  type="button"
                  onClick={() => setSubTab("schema")}
                  className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600 px-3.5 py-2 text-xs font-semibold text-white shadow-xs hover:bg-indigo-700"
                >
                  <Network className="h-3.5 w-3.5" /> Xem biểu đồ Schema
                </button>
              </div>

              <table className="w-full text-left text-xs">
                <thead className="bg-slate-50/70 text-[11px] font-semibold uppercase tracking-wider text-slate-500">
                  <tr>
                    <th className="px-5 py-2.5">Bảng</th>
                    <th className="px-4 py-2.5">Engine</th>
                    <th className="px-4 py-2.5 text-right">Số dòng (ước tính)</th>
                    <th className="px-4 py-2.5 text-right">Dung lượng</th>
                    <th className="px-4 py-2.5">Collation</th>
                    <th className="px-5 py-2.5 text-right">Thao tác</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-slate-100 bg-white">
                  {tables.map((t) => (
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
        {subTab === "browse" && (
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
              {!rowsPage ? (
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
                      {rowsPage.columns.map((c) => (
                        <th
                          key={c}
                          className="whitespace-nowrap border-b border-r border-slate-300 px-3 py-2.5"
                        >
                          {c}
                        </th>
                      ))}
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
        {subTab === "structure" && (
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
        {subTab === "schema" && (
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
        {subTab === "sql" && (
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

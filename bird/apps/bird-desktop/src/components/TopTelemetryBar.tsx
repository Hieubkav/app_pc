import {
  Activity,
  Database,
  Globe,
  Play,
  Square,
  Terminal,
  Zap,
} from "lucide-react";
import { PHP_VERSIONS, type PhpVersion, type RuntimeSnapshot } from "../lib/types";

export type TabId = "overview" | "sites" | "db" | "logs";

interface Props {
  snapshot: RuntimeSnapshot;
  activeTab: TabId;
  logCount: number;
  busy: boolean;
  onSelectTab: (tab: TabId) => void;
  onStartAll: () => void;
  onStopAll: () => void;
  onToggleProxyPort: (port: number) => void;
  onSetGlobalPhp: (version: PhpVersion) => void;
}

export function TopTelemetryBar({
  snapshot,
  activeTab,
  logCount,
  busy,
  onSelectTab,
  onStartAll,
  onStopAll,
  onToggleProxyPort,
  onSetGlobalPhp,
}: Props) {
  const isAnyRunning = snapshot.proxy.running || snapshot.mysql.mode === "owned_by_bird";

  const mysqlDot =
    snapshot.mysql.mode === "owned_by_bird"
      ? "bg-emerald-500 live-dot"
      : snapshot.mysql.mode === "attached_external"
      ? "bg-amber-500"
      : "bg-slate-400";

  const mysqlTitle =
    snapshot.mysql.mode === "owned_by_bird"
      ? "MariaDB đang chạy bởi Bird (:3306)"
      : snapshot.mysql.mode === "attached_external"
      ? "MariaDB đang kết nối ké từ XAMPP (:3306)"
      : "MariaDB đang tắt";

  return (
    <header className="sticky top-0 z-30 border-b border-slate-200/90 bg-white">
      <div className="h-[2px] w-full bg-gradient-to-r from-sky-500 via-cyan-500 to-emerald-500" />
      <div className="flex h-12 w-full items-center justify-between gap-3 px-4">
        {/* Left: Compact Brand + Inline Tabs */}
        <div className="flex h-full items-center gap-4">
          <div className="flex items-center gap-2 pr-1">
            <div className="flex h-7 w-7 items-center justify-center rounded-lg bg-gradient-to-br from-sky-500 to-cyan-600 text-white shadow-2xs">
              <Zap className="h-4 w-4 stroke-[2.4]" />
            </div>
            <span className="text-sm font-bold tracking-tight text-slate-900">Bird</span>
          </div>

          <span className="h-4 w-px bg-slate-200" />

          <nav className="flex h-full items-center gap-1" aria-label="Điều hướng chính">
            {(
              [
                ["overview", "Tổng quan", null, Activity],
                ["sites", "Sites", snapshot.sites.length, Globe],
                ["db", "DB Studio", snapshot.mysql.database_count, Database],
                ["logs", "Nhật ký", logCount > 0 ? logCount : null, Terminal],
              ] as const
            ).map(([id, label, count, Icon]) => {
              const active = activeTab === id;
              return (
                <button
                  key={id}
                  type="button"
                  onClick={() => onSelectTab(id)}
                  className={`relative inline-flex h-full items-center gap-1.5 border-b-2 px-2.5 text-xs font-semibold transition ${
                    active
                      ? "border-sky-600 text-sky-700"
                      : "border-transparent text-slate-600 hover:text-slate-950"
                  }`}
                >
                  <Icon className={`h-3.5 w-3.5 ${active ? "text-sky-600" : "text-slate-400"}`} />
                  <span>{label}</span>
                  {count !== null && (
                    <span
                      className={`rounded-full px-1.5 py-0.2 text-[10px] font-bold tabular-nums ${
                        active ? "bg-sky-100 text-sky-800" : "bg-slate-100 text-slate-600"
                      }`}
                    >
                      {count}
                    </span>
                  )}
                </button>
              );
            })}
          </nav>
        </div>

        {/* Right: Ultra-compact Controls */}
        <div className="flex items-center gap-2">
          <div
            className="inline-flex items-center gap-1 rounded-md bg-indigo-50 px-2 py-1 text-[11px] font-semibold text-indigo-900 ring-1 ring-indigo-200/70"
            title={`PHP mặc định toàn máy (php -v) · ${snapshot.global_php_bin_dir}`}
          >
            <span className="font-mono text-indigo-700">PHP</span>
            <select
              value={snapshot.global_php}
              disabled={busy}
              onChange={(e) => onSetGlobalPhp(e.target.value as PhpVersion)}
              className="cursor-pointer bg-transparent font-mono text-xs font-bold text-indigo-950 outline-none"
            >
              {PHP_VERSIONS.map((v) => {
                const inst = snapshot.php_pools.find((p) => p.version === v)?.installed;
                return (
                  <option key={v} value={v} disabled={!inst}>
                    {v}
                  </option>
                );
              })}
            </select>
          </div>

          <div className="inline-flex items-center rounded-md bg-slate-100 p-0.5 text-[11px] font-semibold text-slate-700 ring-1 ring-slate-200/80">
            <button
              type="button"
              onClick={() => onToggleProxyPort(snapshot.proxy.port === 80 ? 8080 : 80)}
              disabled={busy}
              className="inline-flex items-center gap-1.5 rounded px-2 py-0.5 transition hover:bg-white"
              title="Nhấn đổi nhanh giữa cổng 80 và 8080"
            >
              <span
                className={`h-1.5 w-1.5 rounded-full ${
                  snapshot.proxy.running ? "live-dot bg-sky-500" : "bg-slate-400"
                }`}
              />
              <span className="font-mono tabular-nums">:{snapshot.proxy.port}</span>
            </button>
            <span className="h-3 w-px bg-slate-300" />
            <button
              type="button"
              onClick={() => onSelectTab("db")}
              className="inline-flex items-center gap-1.5 rounded px-2 py-0.5 transition hover:bg-white"
              title={mysqlTitle}
            >
              <span className={`h-1.5 w-1.5 rounded-full ${mysqlDot}`} />
              <span>DB</span>
            </button>
          </div>

          {isAnyRunning ? (
            <button
              type="button"
              onClick={onStopAll}
              disabled={busy}
              className="inline-flex items-center gap-1 rounded-md bg-white px-2.5 py-1 text-xs font-semibold text-rose-700 ring-1 ring-rose-300 transition hover:bg-rose-50 disabled:opacity-50"
            >
              <Square className="h-3 w-3 fill-current" />
              Dừng
            </button>
          ) : (
            <button
              type="button"
              onClick={onStartAll}
              disabled={busy}
              className="inline-flex items-center gap-1 rounded-md bg-sky-600 px-3 py-1 text-xs font-semibold text-white shadow-2xs transition hover:bg-sky-700 disabled:opacity-50"
            >
              <Play className="h-3 w-3 fill-current" />
              Khởi động
            </button>
          )}
        </div>
      </div>
    </header>
  );
}

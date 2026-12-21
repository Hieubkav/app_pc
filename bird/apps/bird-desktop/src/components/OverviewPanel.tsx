import {
  Activity,
  Check,
  Cpu,
  Database,
  ExternalLink,
  Flame,
  Globe,
  Loader2,
  Play,
  SlidersHorizontal,
  Square,
  Terminal,
  Trash2,
} from "lucide-react";
import { formatBytes, formatTime } from "../lib/api";
import type { HttpTrace, PhpVersion, RuntimeSnapshot, TelemetryPoint } from "../lib/types";

interface Props {
  snapshot: RuntimeSnapshot;
  traces: HttpTrace[];
  telemetry: TelemetryPoint[];
  busyKey: string | null;
  onStartAll: () => void;
  onStartProxy: (port?: number) => void;
  onStopProxy: () => void;
  onStartMysql: () => void;
  onStopMysql: () => void;
  onWarmPhp: (v: PhpVersion) => void;
  onStopPhp: (v: PhpVersion) => void;
  onSetGlobalPhp: (v: PhpVersion) => void;
  onOpenPhpIni: (v: PhpVersion) => void;
  onClearTraces: () => void;
  onOpenUrl: (url: string) => void;
  onInstallPhpMyAdmin: () => void;
  onSwitchTab: (tab: "overview" | "sites" | "db" | "logs") => void;
}

function statusPill(code: number) {
  if (code >= 500) return "bg-rose-100 text-rose-900";
  if (code >= 400) return "bg-amber-100 text-amber-900";
  if (code >= 300) return "bg-sky-100 text-sky-900";
  return "bg-emerald-100 text-emerald-900";
}

export function OverviewPanel({
  snapshot,
  traces,
  telemetry,
  busyKey,
  onStartAll,
  onStartProxy,
  onStopProxy,
  onStartMysql,
  onStopMysql,
  onWarmPhp,
  onStopPhp,
  onSetGlobalPhp,
  onOpenPhpIni,
  onClearTraces,
  onOpenUrl,
  onInstallPhpMyAdmin,
  onSwitchTab,
}: Props) {
  const latest = telemetry[telemetry.length - 1];
  const installedPhpCount = snapshot.php_pools.filter((p) => p.installed).length;
  const busy = busyKey === "all";

  return (
    <div className="space-y-6">
      <div className="grid grid-cols-1 gap-5 md:grid-cols-2 xl:grid-cols-4">
        <div className="bird-card overflow-hidden rounded-xl">
          <div className="h-1 w-full bg-sky-500" />
          <div className="p-5">
            <div className="flex items-center justify-between">
              <span className="inline-flex items-center gap-2 text-xs font-semibold text-slate-600">
                <Globe className="h-4 w-4 text-sky-600" /> Rust HTTP Router
              </span>
              <span
                className={`rounded-full px-2.5 py-0.5 text-[11px] font-semibold ${
                  snapshot.proxy.running
                    ? "bg-sky-100 text-sky-900"
                    : "bg-slate-100 text-slate-600"
                }`}
              >
                {snapshot.proxy.running ? `Port ${snapshot.proxy.port}` : "Đang tắt"}
              </span>
            </div>

            <div className="mt-4 flex items-baseline justify-between">
              <div className="tabular-nums text-3xl font-bold tracking-tight text-slate-900">
                {snapshot.proxy.total_requests}
              </div>
              <span className="text-xs text-slate-500">
                {snapshot.sites.length} sites sẵn sàng
              </span>
            </div>

            <div className="mt-4 flex gap-2">
              {snapshot.proxy.running ? (
                <>
                  <button
                    type="button"
                    onClick={onStopProxy}
                    disabled={busy}
                    className="flex-1 rounded-lg bg-slate-100 py-2 text-xs font-semibold text-slate-700 transition hover:bg-slate-200"
                  >
                    Dừng Proxy
                  </button>
                  <button
                    type="button"
                    onClick={() => onOpenUrl(`http://127.0.0.1:${snapshot.proxy.port}/`)}
                    className="inline-flex items-center justify-center rounded-lg bg-sky-50 px-3 text-sky-700 transition hover:bg-sky-100"
                    title="Mở trang router của Bird"
                  >
                    <ExternalLink className="h-4 w-4" />
                  </button>
                </>
              ) : (
                <>
                  <button
                    type="button"
                    onClick={() => onStartProxy(80)}
                    disabled={busy}
                    className="flex-1 rounded-lg bg-sky-50 py-2 text-xs font-semibold text-sky-800 transition hover:bg-sky-100"
                  >
                    Bật cổng 80
                  </button>
                  <button
                    type="button"
                    onClick={() => onStartProxy(8080)}
                    disabled={busy}
                    className="rounded-lg bg-slate-100 px-3 py-2 text-xs font-semibold text-slate-700 transition hover:bg-slate-200"
                    title="Chạy song song cổng 8080 không đụng Herd"
                  >
                    :8080
                  </button>
                </>
              )}
            </div>
          </div>
        </div>

        <div className="bird-card overflow-hidden rounded-xl">
          <div className="h-1 w-full bg-emerald-500" />
          <div className="p-5">
            <div className="flex items-center justify-between">
              <span className="inline-flex items-center gap-2 text-xs font-semibold text-slate-600">
                <Database className="h-4 w-4 text-emerald-600" /> MariaDB (XAMPP)
              </span>
              <span
                className={`rounded-full px-2.5 py-0.5 text-[11px] font-semibold ${
                  snapshot.mysql.mode === "owned_by_bird"
                    ? "bg-emerald-100 text-emerald-900"
                    : snapshot.mysql.mode === "attached_external"
                    ? "bg-amber-100 text-amber-900"
                    : "bg-slate-100 text-slate-600"
                }`}
              >
                {snapshot.mysql.mode === "owned_by_bird"
                  ? "Bird Owned"
                  : snapshot.mysql.mode === "attached_external"
                  ? "Attached"
                  : "Đang tắt"}
              </span>
            </div>

            <div className="mt-4 flex items-baseline justify-between">
              <div className="tabular-nums text-3xl font-bold tracking-tight text-slate-900">
                {snapshot.mysql.database_count}
                <span className="ml-1 text-sm font-medium text-slate-500">DBs</span>
              </div>
              <span className="text-xs text-slate-500">
                {snapshot.mysql.version ?? "10.4-MariaDB"}
              </span>
            </div>

            <div className="mt-4 flex gap-2">
              {snapshot.mysql.mode === "stopped" ? (
                <button
                  type="button"
                  onClick={onStartMysql}
                  disabled={busy}
                  className="flex-1 rounded-lg bg-emerald-50 py-2 text-xs font-semibold text-emerald-800 transition hover:bg-emerald-100"
                >
                  Bật MariaDB (:3306)
                </button>
              ) : (
                <>
                  <button
                    type="button"
                    onClick={() => onSwitchTab("db")}
                    className="flex-1 rounded-lg bg-emerald-50 py-2 text-xs font-semibold text-emerald-800 transition hover:bg-emerald-100"
                  >
                    Mở DB Studio
                  </button>
                  {snapshot.mysql.mode === "owned_by_bird" && (
                    <button
                      type="button"
                      onClick={onStopMysql}
                      disabled={busy}
                      className="rounded-lg bg-slate-100 px-3 py-2 text-xs font-semibold text-slate-700 transition hover:bg-slate-200"
                    >
                      Tắt
                    </button>
                  )}
                </>
              )}
            </div>
          </div>
        </div>

        <div className="bird-card overflow-hidden rounded-xl">
          <div className="h-1 w-full bg-indigo-500" />
          <div className="p-5">
            <div className="flex items-center justify-between">
              <span className="inline-flex items-center gap-2 text-xs font-semibold text-slate-600">
                <Flame className="h-4 w-4 text-indigo-600" /> phpMyAdmin{" "}
                {snapshot.phpmyadmin_version ? `v${snapshot.phpmyadmin_version}` : ""}
              </span>
              <span
                className={`rounded-full px-2.5 py-0.5 text-[11px] font-semibold ${
                  snapshot.phpmyadmin_standalone
                    ? "bg-emerald-100 text-emerald-900"
                    : snapshot.phpmyadmin_available
                    ? "bg-amber-100 text-amber-900"
                    : "bg-slate-100 text-slate-600"
                }`}
              >
                {snapshot.phpmyadmin_standalone
                  ? "Bird Standalone"
                  : snapshot.phpmyadmin_available
                  ? "XAMPP Fallback"
                  : "Chưa cài"}
              </span>
            </div>
            <p className="mt-3 truncate text-xs leading-relaxed text-slate-500" title={snapshot.phpmyadmin_path ?? ""}>
              {snapshot.phpmyadmin_standalone ? (
                <>
                  Độc lập trong <code className="rounded bg-slate-100 px-1 py-0.5 text-slate-700">Bird\runtime\phpmyadmin</code>
                </>
              ) : snapshot.phpmyadmin_available ? (
                <>
                  Đang mượn từ XAMPP — bấm cài bản độc lập để tách hẳn XAMPP.
                </>
              ) : (
                <>Tải & cài phpMyAdmin độc lập ngay trong Bird, không cần XAMPP/Apache.</>
              )}
            </p>
            <div className="mt-4 flex gap-2">
              {snapshot.phpmyadmin_standalone ? (
                <button
                  type="button"
                  onClick={() => onOpenUrl(snapshot.phpmyadmin_url)}
                  disabled={!snapshot.proxy.running}
                  className="inline-flex flex-1 items-center justify-center gap-1.5 rounded-lg bg-indigo-50 py-2 text-xs font-semibold text-indigo-800 transition hover:bg-indigo-100 disabled:opacity-45"
                >
                  <ExternalLink className="h-3.5 w-3.5" /> Mở phpMyAdmin
                </button>
              ) : (
                <>
                  <button
                    type="button"
                    onClick={onInstallPhpMyAdmin}
                    disabled={busyKey === "pma-install"}
                    className="inline-flex flex-1 items-center justify-center gap-1.5 rounded-lg bg-indigo-600 py-2 text-xs font-semibold text-white transition hover:bg-indigo-700 disabled:opacity-50"
                  >
                    {busyKey === "pma-install" ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    ) : (
                      <Flame className="h-3.5 w-3.5" />
                    )}
                    Cài bản độc lập
                  </button>
                  {snapshot.phpmyadmin_available && (
                    <button
                      type="button"
                      onClick={() => onOpenUrl(snapshot.phpmyadmin_url)}
                      disabled={!snapshot.proxy.running}
                      className="inline-flex items-center justify-center rounded-lg bg-indigo-50 px-3 text-indigo-700 transition hover:bg-indigo-100 disabled:opacity-45"
                      title="Mở phpMyAdmin hiện có"
                    >
                      <ExternalLink className="h-4 w-4" />
                    </button>
                  )}
                </>
              )}
            </div>
          </div>
        </div>

        <div className="bird-card overflow-hidden rounded-xl">
          <div className="h-1 w-full bg-cyan-500" />
          <div className="p-5">
            <div className="flex items-center justify-between">
              <span className="inline-flex items-center gap-2 text-xs font-semibold text-slate-600">
                <Cpu className="h-4 w-4 text-cyan-600" /> Tài nguyên máy
              </span>
              <span className="rounded-full bg-slate-100 px-2.5 py-0.5 text-[11px] font-semibold text-slate-600">
                {installedPhpCount}/5 bản PHP
              </span>
            </div>
            <div className="mt-4 grid grid-cols-2 gap-3">
              <div className="rounded-lg bg-slate-50 px-3 py-2.5">
                <div className="text-[11px] font-medium text-slate-500">CPU</div>
                <div className="mt-0.5 tabular-nums text-xl font-bold text-slate-900">
                  {(latest?.cpu_percent ?? 0).toFixed(0)}%
                </div>
              </div>
              <div className="rounded-lg bg-slate-50 px-3 py-2.5">
                <div className="text-[11px] font-medium text-slate-500">RAM máy</div>
                <div className="mt-0.5 tabular-nums text-xl font-bold text-slate-900">
                  {latest ? `${(latest.memory_used_mb / 1024).toFixed(1)}G` : "—"}
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>

      <section className="bird-card rounded-xl p-5">
        <div className="mb-4 flex flex-wrap items-center justify-between gap-2">
          <div>
            <h2 className="text-sm font-bold text-slate-900">
              PHP Standalone & Current CLI (8.1 → 8.5)
            </h2>
            <p className="mt-0.5 text-xs text-slate-500">
              Chọn bản <strong>Current php -v</strong> để mọi terminal (PowerShell, CMD, Git Bash, Composer) dùng tức thì; FastCGI pool chạy riêng theo từng site.
            </p>
          </div>
          <div className="inline-flex items-center gap-1.5 rounded-full bg-slate-100 px-3 py-1 font-mono text-[11px] text-slate-600">
            <Terminal className="h-3.5 w-3.5 text-indigo-600" />
            <span>CLI: <strong className="text-indigo-800">PHP {snapshot.global_php}</strong></span>
            <span className={`ml-1 rounded-full px-1.5 py-0.5 text-[10px] font-bold ${snapshot.global_php_on_path ? "bg-emerald-100 text-emerald-800" : "bg-amber-100 text-amber-800"}`}>
              {snapshot.global_php_on_path ? "PATH ✓" : "Chưa có PATH"}
            </span>
          </div>
        </div>

        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-5">
          {snapshot.php_pools.map((pool) => {
            const active = pool.running_workers > 0;
            const isCurrentCli = snapshot.global_php === pool.version;
            const isPoolBusy = busyKey === `php:${pool.version}` || busyKey === "all";
            return (
              <div
                key={pool.version}
                className={`rounded-xl p-3.5 transition ${
                  isCurrentCli
                    ? "bg-indigo-50/90 ring-2 ring-inset ring-indigo-300"
                    : active
                    ? "bg-sky-50/90 ring-1 ring-inset ring-sky-200"
                    : "bg-slate-50"
                }`}
              >
                <div className="flex items-center justify-between">
                  <span className="text-sm font-bold text-slate-900">PHP {pool.version}</span>
                  <span
                    className={`inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-semibold ${
                      active
                        ? "bg-emerald-100 text-emerald-900"
                        : pool.installed
                        ? "bg-white text-slate-600"
                        : "bg-rose-100 text-rose-800"
                    }`}
                  >
                    <span
                      className={`h-1.5 w-1.5 rounded-full ${
                        active ? "live-dot bg-emerald-500" : pool.installed ? "bg-sky-400" : "bg-rose-500"
                      }`}
                    />
                    {active ? `${pool.running_workers}/${pool.target_workers} chạy` : pool.installed ? "Auto" : "Thiếu"}
                  </span>
                </div>

                <div className="mt-1 flex items-center justify-between gap-2">
                  <span className="truncate font-mono text-[11px] text-slate-500" title={pool.full_version}>
                    v{pool.full_version}
                  </span>
                  {pool.installed && (
                    <button
                      type="button"
                      onClick={() => onOpenPhpIni(pool.version)}
                      className="inline-flex shrink-0 items-center gap-1 rounded-md bg-white px-1.5 py-0.5 text-[10px] font-semibold text-slate-600 shadow-2xs transition hover:bg-sky-50 hover:text-sky-700"
                      title={`Xem & chỉnh php.ini / bật tắt extension cho PHP ${pool.version}`}
                    >
                      <SlidersHorizontal className="h-3 w-3" /> php.ini
                    </button>
                  )}
                </div>

                <div className="mt-3 flex items-center justify-between text-[11px] text-slate-500">
                  <span>{active ? "FastCGI đang mở" : "Tự bật khi gọi"}</span>
                  <span className="tabular-nums font-medium text-slate-600">{pool.total_requests} req</span>
                </div>

                <div className="mt-3 flex gap-1.5">
                  <button
                    type="button"
                    onClick={() => onSetGlobalPhp(pool.version)}
                    disabled={!pool.installed || isCurrentCli}
                    className={`inline-flex flex-1 items-center justify-center gap-1 rounded-lg py-1.5 text-[11px] font-semibold transition ${
                      isCurrentCli
                        ? "bg-indigo-600 text-white shadow-2xs"
                        : "bg-white text-indigo-700 shadow-2xs hover:bg-indigo-50 disabled:opacity-45"
                    }`}
                    title="Đặt phiên bản này làm php -v mặc định toàn máy"
                  >
                    {isCurrentCli ? (
                      <>
                        <Check className="h-3 w-3 stroke-[2.5]" /> Current CLI
                      </>
                    ) : (
                      "Đặt php -v"
                    )}
                  </button>

                  {active ? (
                    <button
                      type="button"
                      onClick={() => onStopPhp(pool.version)}
                      disabled={isPoolBusy}
                      className="inline-flex items-center justify-center gap-1 rounded-lg bg-white px-2.5 py-1.5 text-[11px] font-semibold text-slate-700 shadow-2xs transition hover:bg-slate-100 disabled:opacity-50"
                      title="Dừng FastCGI workers"
                    >
                      {isPoolBusy ? <Loader2 className="h-3 w-3 animate-spin" /> : <Square className="h-3 w-3" />}
                    </button>
                  ) : (
                    <button
                      type="button"
                      onClick={() => onWarmPhp(pool.version)}
                      disabled={isPoolBusy || !pool.installed}
                      className="inline-flex items-center justify-center gap-1 rounded-lg bg-white px-2.5 py-1.5 text-[11px] font-semibold text-sky-700 shadow-2xs transition hover:bg-sky-50 disabled:opacity-45"
                      title="Khởi động sẵn 3 FastCGI workers"
                    >
                      {isPoolBusy ? <Loader2 className="h-3 w-3 animate-spin" /> : <Play className="h-3 w-3 fill-current" />}
                      <span>Bật</span>
                    </button>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      </section>

      <section className="bird-card rounded-xl p-5">
        <div className="mb-4 flex items-center justify-between">
          <div className="flex items-center gap-2.5">
            <Activity className="h-4 w-4 text-sky-600" />
            <h2 className="text-sm font-bold text-slate-900">Luồng HTTP Realtime</h2>
            {traces.length > 0 && (
              <span className="rounded-full bg-slate-100 px-2 py-0.5 text-[11px] font-semibold tabular-nums text-slate-600">
                {traces.length}
              </span>
            )}
          </div>
          {traces.length > 0 && (
            <button
              type="button"
              onClick={onClearTraces}
              className="inline-flex items-center gap-1.5 rounded-lg bg-slate-100 px-3 py-1.5 text-xs font-medium text-slate-600 transition hover:bg-slate-200 hover:text-slate-900"
            >
              <Trash2 className="h-3.5 w-3.5" /> Xóa danh sách
            </button>
          )}
        </div>

        {traces.length === 0 ? (
          <div className="flex flex-col items-center justify-center rounded-xl bg-slate-50 px-6 py-10 text-center">
            <div className="flex h-11 w-11 items-center justify-center rounded-full bg-sky-100 text-sky-700">
              <Activity className="h-5 w-5" />
            </div>
            <h3 className="mt-3 text-sm font-semibold text-slate-900">
              Sẵn sàng ghi nhận request thời gian thực
            </h3>
            <p className="mt-1 max-w-md text-xs leading-relaxed text-slate-500">
              Mọi lượt gọi vào Laravel, Apiato hay phpMyAdmin sẽ hiện ngay tại đây kèm độ trễ (ms) và phiên bản PHP đang xử lý.
            </p>
            {!snapshot.proxy.running && (
              <button
                type="button"
                onClick={onStartAll}
                disabled={busy}
                className="mt-4 inline-flex items-center gap-1.5 rounded-lg bg-sky-600 px-4 py-2 text-xs font-semibold text-white shadow-sm hover:bg-sky-700"
              >
                <Play className="h-3.5 w-3.5 fill-current" /> Khởi động Bird ngay
              </button>
            )}
          </div>
        ) : (
          <div className="max-h-[340px] overflow-auto rounded-lg bg-slate-50/70">
            <table className="w-full text-left text-xs">
              <thead className="sticky top-0 bg-slate-100/95 text-[11px] font-semibold uppercase tracking-wider text-slate-500">
                <tr>
                  <th className="px-4 py-2.5">Giờ</th>
                  <th className="px-4 py-2.5">Request</th>
                  <th className="px-4 py-2.5">PHP</th>
                  <th className="px-4 py-2.5">Status</th>
                  <th className="px-4 py-2.5 text-right">Độ trễ</th>
                  <th className="px-4 py-2.5 text-right">Dung lượng</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-slate-200/60 bg-white">
                {[...traces].reverse().map((t) => (
                  <tr key={t.id} className="transition hover:bg-sky-50/50">
                    <td className="whitespace-nowrap px-4 py-2.5 font-mono text-[11px] text-slate-500">
                      {formatTime(t.timestamp)}
                    </td>
                    <td className="max-w-[420px] truncate px-4 py-2.5" title={`${t.host}${t.path}`}>
                      <span className="mr-2 rounded bg-slate-100 px-1.5 py-0.5 font-mono text-[11px] font-bold text-slate-700">
                        {t.method}
                      </span>
                      <span className="font-semibold text-slate-800">{t.site_name}</span>
                      <span className="ml-1.5 font-mono text-slate-500">{t.path}</span>
                    </td>
                    <td className="px-4 py-2.5">
                      {t.php_version ? (
                        <span className="rounded-full bg-indigo-100 px-2 py-0.5 font-mono text-[11px] font-semibold text-indigo-900">
                          {t.php_version}
                        </span>
                      ) : (
                        <span className="text-[11px] text-slate-400">static</span>
                      )}
                    </td>
                    <td className="px-4 py-2.5">
                      <span className={`rounded-full px-2 py-0.5 font-mono text-[11px] font-bold ${statusPill(t.status)}`}>
                        {t.status}
                      </span>
                    </td>
                    <td className="whitespace-nowrap px-4 py-2.5 text-right font-mono font-semibold tabular-nums text-slate-800">
                      {t.duration_ms} ms
                    </td>
                    <td className="whitespace-nowrap px-4 py-2.5 text-right font-mono tabular-nums text-slate-500">
                      {formatBytes(t.bytes)}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>
    </div>
  );
}

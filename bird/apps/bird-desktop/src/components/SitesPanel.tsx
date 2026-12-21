import { useState } from "react";
import {
  ExternalLink,
  FolderOpen,
  Globe,
  Plus,
  RefreshCw,
  Search,
  ShieldAlert,
  ShieldCheck,
} from "lucide-react";
import { PHP_VERSIONS, type PhpVersion, type RuntimeSnapshot } from "../lib/types";

interface Props {
  snapshot: RuntimeSnapshot;
  busy: boolean;
  onSetSitePhp: (siteId: string, version: PhpVersion) => void;
  onToggleSite: (siteId: string, enabled: boolean) => void;
  onAddParkPath: (path: string) => Promise<void>;
  onAddManualSite: (name: string, rootPath: string, php: PhpVersion) => Promise<void>;
  onRescan: () => void;
  onSyncHosts: () => void;
  onOpenUrl: (url: string) => void;
  onOpenFolder: (path: string) => void;
}

const FRAMEWORK_BADGE: Record<string, string> = {
  laravel: "bg-rose-100 text-rose-900",
  apiato: "bg-purple-100 text-purple-900",
  word_press: "bg-blue-100 text-blue-900",
  php_my_admin: "bg-indigo-100 text-indigo-900",
  generic_php: "bg-slate-100 text-slate-700",
};

export function SitesPanel({
  snapshot,
  busy,
  onSetSitePhp,
  onToggleSite,
  onAddParkPath,
  onAddManualSite,
  onRescan,
  onSyncHosts,
  onOpenUrl,
  onOpenFolder,
}: Props) {
  const [query, setQuery] = useState("");
  const [showAdd, setShowAdd] = useState(false);
  const [parkInput, setParkInput] = useState("");
  const [siteName, setSiteName] = useState("");
  const [sitePath, setSitePath] = useState("");
  const [sitePhp, setSitePhp] = useState<PhpVersion>(snapshot.default_php);

  const installedSet = new Set(
    snapshot.php_pools.filter((p) => p.installed).map((p) => p.version)
  );

  const filtered = snapshot.sites.filter((s) => {
    const q = query.trim().toLowerCase();
    if (!q) return true;
    return (
      s.name.toLowerCase().includes(q) ||
      s.domain.toLowerCase().includes(q) ||
      s.root_path.toLowerCase().includes(q)
    );
  });

  const buildSiteUrl = (domain: string, inHosts: boolean) => {
    const port = snapshot.proxy.port;
    if (inHosts) {
      return port === 80 ? `http://${domain}` : `http://${domain}:${port}`;
    }
    return `http://127.0.0.1:${port}/_site/${domain}/`;
  };

  return (
    <div className="space-y-5">
      <div className="bird-card flex flex-wrap items-center justify-between gap-3 rounded-xl p-4">
        <div className="relative min-w-[260px] flex-1 max-w-md">
          <Search className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-slate-400" />
          <input
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Tìm theo tên site, domain .test hoặc đường dẫn..."
            className="w-full rounded-lg bg-slate-100 py-2 pl-9 pr-3 text-xs text-slate-800 placeholder-slate-500 outline-none transition focus:bg-white focus:ring-2 focus:ring-sky-500/40"
          />
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={onSyncHosts}
            disabled={busy}
            className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-2 text-xs font-semibold transition ${
              snapshot.hosts_writable
                ? "bg-emerald-50 text-emerald-800 hover:bg-emerald-100"
                : "bg-amber-50 text-amber-900 hover:bg-amber-100"
            }`}
            title="Chỉ cập nhật block riêng # BIRD MANAGED trong hosts, giữ nguyên các dòng của Herd"
          >
            {snapshot.hosts_writable ? (
              <ShieldCheck className="h-3.5 w-3.5 text-emerald-600" />
            ) : (
              <ShieldAlert className="h-3.5 w-3.5 text-amber-600" />
            )}
            Sync hosts (.test)
          </button>

          <button
            type="button"
            onClick={onRescan}
            disabled={busy}
            className="inline-flex items-center gap-1.5 rounded-lg bg-slate-100 px-3 py-2 text-xs font-semibold text-slate-700 transition hover:bg-slate-200"
          >
            <RefreshCw className="h-3.5 w-3.5" /> Quét lại
          </button>

          <button
            type="button"
            onClick={() => setShowAdd((v) => !v)}
            className="inline-flex items-center gap-1.5 rounded-lg bg-sky-600 px-3.5 py-2 text-xs font-semibold text-white shadow-sm shadow-sky-600/20 transition hover:bg-sky-700"
          >
            <Plus className="h-3.5 w-3.5" /> Thêm Site / Park
          </button>
        </div>
      </div>

      {showAdd && (
        <div className="bird-card grid grid-cols-1 gap-5 rounded-xl p-5 lg:grid-cols-2">
          <div className="space-y-3">
            <h3 className="text-xs font-bold uppercase tracking-wider text-sky-700">
              Link 1 dự án cụ thể
            </h3>
            <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-3">
              <input
                value={siteName}
                onChange={(e) => setSiteName(e.target.value)}
                placeholder="Tên (vd: shop-api)"
                className="rounded-lg bg-slate-100 px-3 py-2 text-xs text-slate-800 placeholder-slate-500 outline-none focus:bg-white focus:ring-2 focus:ring-sky-500/40"
              />
              <input
                value={sitePath}
                onChange={(e) => setSitePath(e.target.value)}
                placeholder="Đường dẫn (vd: E:\Laravel\shop)"
                className="rounded-lg bg-slate-100 px-3 py-2 text-xs text-slate-800 placeholder-slate-500 outline-none focus:bg-white focus:ring-2 focus:ring-sky-500/40 sm:col-span-2"
              />
            </div>
            <div className="flex items-center gap-2.5">
              <select
                value={sitePhp}
                onChange={(e) => setSitePhp(e.target.value as PhpVersion)}
                className="rounded-lg bg-slate-100 px-3 py-2 text-xs font-medium text-slate-800 outline-none focus:ring-2 focus:ring-sky-500/40"
              >
                {PHP_VERSIONS.map((v) => (
                  <option key={v} value={v}>
                    PHP {v}
                  </option>
                ))}
              </select>
              <button
                type="button"
                onClick={async () => {
                  if (!siteName.trim() || !sitePath.trim()) return;
                  await onAddManualSite(siteName.trim(), sitePath.trim(), sitePhp);
                  setSiteName("");
                  setSitePath("");
                  setShowAdd(false);
                }}
                className="rounded-lg bg-sky-600 px-3.5 py-2 text-xs font-semibold text-white hover:bg-sky-700"
              >
                Lưu Link Site
              </button>
            </div>
          </div>

          <div className="space-y-3 rounded-xl bg-slate-50 p-4">
            <h3 className="text-xs font-bold uppercase tracking-wider text-emerald-700">
              Park thư mục cha (tự quét project bên trong)
            </h3>
            <div className="flex gap-2">
              <input
                value={parkInput}
                onChange={(e) => setParkInput(e.target.value)}
                placeholder="Ví dụ: E:\cty hoặc D:\projects"
                className="flex-1 rounded-lg bg-white px-3 py-2 text-xs text-slate-800 placeholder-slate-400 shadow-2xs outline-none focus:ring-2 focus:ring-emerald-500/40"
              />
              <button
                type="button"
                onClick={async () => {
                  if (!parkInput.trim()) return;
                  await onAddParkPath(parkInput.trim());
                  setParkInput("");
                  setShowAdd(false);
                }}
                className="rounded-lg bg-emerald-600 px-4 py-2 text-xs font-semibold text-white hover:bg-emerald-700"
              >
                Park
              </button>
            </div>
            <div className="flex flex-wrap items-center gap-1.5 text-[11px] text-slate-500">
              <span>Đang park:</span>
              {snapshot.park_paths.map((p) => (
                <span key={p} className="rounded-md bg-white px-2 py-0.5 font-mono text-slate-700 shadow-2xs">
                  {p}
                </span>
              ))}
            </div>
          </div>
        </div>
      )}

      <div className="bird-card overflow-hidden rounded-xl">
        <table className="w-full text-left text-xs">
          <thead className="bg-slate-50 text-[11px] font-semibold uppercase tracking-wider text-slate-500">
            <tr>
              <th className="px-5 py-3.5">Dự án & Đường dẫn</th>
              <th className="px-4 py-3.5">Loại</th>
              <th className="px-4 py-3.5">Phiên bản PHP (đổi trực tiếp)</th>
              <th className="px-5 py-3.5 text-right">Thao tác</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-slate-100">
            {filtered.map((site) => {
              const url = buildSiteUrl(site.domain, site.in_hosts);
              return (
                <tr
                  key={site.id}
                  className={`transition hover:bg-sky-50/40 ${!site.enabled ? "opacity-50" : ""}`}
                >
                  <td className="px-5 py-3.5">
                    <div className="flex items-start gap-3">
                      <input
                        type="checkbox"
                        checked={site.enabled}
                        onChange={(e) => onToggleSite(site.id, e.target.checked)}
                        className="mt-1 h-4 w-4 rounded accent-sky-600"
                      />
                      <div className="min-w-0">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="text-sm font-semibold text-slate-900">{site.name}</span>
                          <span className="inline-flex items-center gap-1 font-mono text-xs font-medium text-sky-700">
                            <Globe className="h-3 w-3 text-sky-500" />
                            {site.domain}
                          </span>
                          <span
                            className={`rounded-full px-2 py-0.5 text-[10px] font-semibold ${
                              site.in_hosts
                                ? "bg-emerald-100 text-emerald-900"
                                : "bg-slate-100 text-slate-600"
                            }`}
                          >
                            {site.in_hosts ? "hosts" : "direct"}
                          </span>
                        </div>
                        <div className="mt-0.5 max-w-[420px] truncate font-mono text-[11px] text-slate-500" title={site.root_path}>
                          {site.root_path}
                        </div>
                      </div>
                    </div>
                  </td>

                  <td className="px-4 py-3.5">
                    <span
                      className={`inline-block rounded-full px-2.5 py-0.5 text-[11px] font-semibold ${
                        FRAMEWORK_BADGE[site.framework] ?? FRAMEWORK_BADGE.generic_php
                      }`}
                    >
                      {site.framework}
                    </span>
                    {site.composer_php_constraint && (
                      <div className="mt-1 font-mono text-[10px] text-slate-500">
                        composer {site.composer_php_constraint}
                      </div>
                    )}
                  </td>

                  <td className="px-4 py-3.5">
                    <div className="inline-flex rounded-lg bg-slate-100 p-1">
                      {PHP_VERSIONS.map((v) => {
                        const selected = site.php_version === v;
                        const installed = installedSet.has(v);
                        return (
                          <button
                            key={v}
                            type="button"
                            disabled={!installed || busy}
                            onClick={() => onSetSitePhp(site.id, v)}
                            className={`rounded-md px-2.5 py-1 font-mono text-xs font-semibold transition ${
                              selected
                                ? "bg-white text-sky-700 shadow-xs"
                                : installed
                                ? "text-slate-600 hover:text-slate-900"
                                : "cursor-not-allowed text-slate-300"
                            }`}
                          >
                            {v}
                          </button>
                        );
                      })}
                    </div>
                  </td>

                  <td className="whitespace-nowrap px-5 py-3.5 text-right">
                    <div className="inline-flex items-center gap-2">
                      <button
                        type="button"
                        onClick={() => onOpenUrl(url)}
                        disabled={!snapshot.proxy.running}
                        className="inline-flex items-center gap-1.5 rounded-lg bg-sky-50 px-3 py-1.5 text-xs font-semibold text-sky-800 transition hover:bg-sky-100 disabled:opacity-45"
                        title={url}
                      >
                        <ExternalLink className="h-3.5 w-3.5" /> Mở
                      </button>
                      <button
                        type="button"
                        onClick={() => onOpenFolder(site.root_path)}
                        className="inline-flex items-center rounded-lg bg-slate-100 p-1.5 text-slate-600 transition hover:bg-slate-200 hover:text-slate-900"
                        title="Mở thư mục trong Explorer"
                      >
                        <FolderOpen className="h-4 w-4" />
                      </button>
                    </div>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
    </div>
  );
}

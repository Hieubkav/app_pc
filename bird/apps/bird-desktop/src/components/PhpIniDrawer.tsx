import { useCallback, useEffect, useState } from "react";
import {
  FileCode2,
  FolderOpen,
  Loader2,
  Puzzle,
  Save,
  Search,
  SlidersHorizontal,
  Sparkles,
  X,
} from "lucide-react";
import { birdApi } from "../lib/api";
import {
  PHP_VERSIONS,
  type PhpIniProfile,
  type PhpQuickSettings,
  type PhpVersion,
} from "../lib/types";

interface Props {
  version: PhpVersion | null;
  installedVersions: Set<PhpVersion>;
  onChangeVersion: (v: PhpVersion) => void;
  onClose: () => void;
  onNotify: (msg: string, isError?: boolean) => void;
}

type DrawerTab = "extensions" | "settings" | "raw";

export function PhpIniDrawer({
  version,
  installedVersions,
  onChangeVersion,
  onClose,
  onNotify,
}: Props) {
  const [profile, setProfile] = useState<PhpIniProfile | null>(null);
  const [tab, setTab] = useState<DrawerTab>("extensions");
  const [loading, setLoading] = useState(false);
  const [togglingExt, setTogglingExt] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  const [extSearch, setExtSearch] = useState("");
  const [extFilter, setExtFilter] = useState<"all" | "on" | "off">("all");
  const [formSettings, setFormSettings] = useState<PhpQuickSettings | null>(null);
  const [rawDraft, setRawDraft] = useState("");

  const loadProfile = useCallback(
    async (ver: PhpVersion) => {
      setLoading(true);
      try {
        const data = await birdApi.phpIniRead(ver);
        setProfile(data);
        setFormSettings(data.settings);
        setRawDraft(data.raw_content);
      } catch (e) {
        onNotify(String(e), true);
      } finally {
        setLoading(false);
      }
    },
    [onNotify]
  );

  useEffect(() => {
    if (version) {
      void loadProfile(version);
    }
  }, [version, loadProfile]);

  useEffect(() => {
    if (!version) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [version, onClose]);

  if (!version) return null;

  const enabledCount = profile?.extensions.filter((e) => e.enabled).length ?? 0;
  const totalCount = profile?.extensions.length ?? 0;

  const filteredExts = (profile?.extensions ?? []).filter((ext) => {
    if (extFilter === "on" && !ext.enabled) return false;
    if (extFilter === "off" && ext.enabled) return false;
    const q = extSearch.trim().toLowerCase();
    if (!q) return true;
    return (
      ext.name.toLowerCase().includes(q) ||
      ext.description.toLowerCase().includes(q) ||
      ext.dll_file.toLowerCase().includes(q)
    );
  });

  const handleToggleExt = async (extName: string, nextEnabled: boolean) => {
    if (!profile) return;
    setTogglingExt(extName);
    setProfile((prev) =>
      prev
        ? {
            ...prev,
            extensions: prev.extensions.map((item) =>
              item.name === extName ? { ...item, enabled: nextEnabled } : item
            ),
          }
        : prev
    );
    try {
      const updated = await birdApi.phpIniToggleExtension(version, extName, nextEnabled);
      setProfile(updated);
      setFormSettings(updated.settings);
      setRawDraft(updated.raw_content);
      onNotify(
        `PHP ${version}: Đã ${nextEnabled ? "bật" : "tắt"} extension ${extName} (đã áp dụng)`
      );
    } catch (e) {
      onNotify(String(e), true);
      await loadProfile(version);
    } finally {
      setTogglingExt(null);
    }
  };

  const handleSaveSettings = async () => {
    if (!formSettings) return;
    setSaving(true);
    try {
      const updated = await birdApi.phpIniUpdateSettings(version, formSettings);
      setProfile(updated);
      setFormSettings(updated.settings);
      setRawDraft(updated.raw_content);
      onNotify(`Đã lưu cấu hình PHP ${version} và áp dụng cho worker`);
    } catch (e) {
      onNotify(String(e), true);
    } finally {
      setSaving(false);
    }
  };

  const handleSaveRaw = async () => {
    setSaving(true);
    try {
      const updated = await birdApi.phpIniSaveRaw(version, rawDraft);
      setProfile(updated);
      setFormSettings(updated.settings);
      setRawDraft(updated.raw_content);
      onNotify(`Đã lưu file php.ini của PHP ${version}`);
    } catch (e) {
      onNotify(String(e), true);
    } finally {
      setSaving(false);
    }
  };

  const applyLaravelPreset = () => {
    setFormSettings({
      memory_limit: "512M",
      upload_max_filesize: "64M",
      post_max_size: "64M",
      max_execution_time: "120",
      max_input_vars: "5000",
      display_errors: "On",
      date_timezone: "Asia/Ho_Chi_Minh",
    });
  };

  const rawDirty = profile !== null && rawDraft !== profile.raw_content;

  return (
    <div className="fixed inset-0 z-50 flex justify-end bg-slate-900/25 backdrop-blur-[1px]">
      <div className="flex-1" onClick={onClose} />
      <aside className="flex h-full w-full max-w-2xl flex-col bg-white shadow-2xl">
        <div className="h-[3px] w-full bg-gradient-to-r from-sky-500 to-indigo-500" />
        <div className="flex items-start justify-between gap-3 border-b border-slate-100 px-6 py-4">
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-2">
              <h2 className="text-base font-bold text-slate-900">
                Cấu hình PHP {version}
              </h2>
              {profile && (
                <span className="rounded-full bg-slate-100 px-2.5 py-0.5 font-mono text-[11px] font-semibold text-slate-600">
                  v{profile.full_version}
                </span>
              )}
            </div>
            {profile && (
              <div className="mt-1 flex items-center gap-2 text-xs text-slate-500">
                <span className="truncate font-mono" title={profile.ini_path}>
                  {profile.ini_path}
                </span>
                <button
                  type="button"
                  onClick={() => {
                    const folder = profile.ini_path.replace(/[\\/][^\\/]+$/, "");
                    void birdApi.openInExplorer(folder);
                  }}
                  className="shrink-0 rounded bg-slate-100 p-1 text-slate-600 hover:bg-slate-200 hover:text-slate-900"
                  title="Mở thư mục chứa php.ini"
                >
                  <FolderOpen className="h-3.5 w-3.5" />
                </button>
              </div>
            )}
          </div>

          <button
            type="button"
            onClick={onClose}
            className="rounded-lg bg-slate-100 p-1.5 text-slate-500 transition hover:bg-slate-200 hover:text-slate-900"
            aria-label="Đóng"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-slate-100 bg-slate-50/70 px-6 py-2.5">
          <div className="inline-flex rounded-lg bg-slate-200/70 p-1">
            {PHP_VERSIONS.map((v) => {
              const selected = v === version;
              const installed = installedVersions.has(v);
              return (
                <button
                  key={v}
                  type="button"
                  disabled={!installed}
                  onClick={() => onChangeVersion(v)}
                  className={`rounded-md px-2.5 py-1 font-mono text-xs font-semibold transition ${
                    selected
                      ? "bg-white text-sky-700 shadow-2xs"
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

          <div className="flex items-center gap-1 rounded-lg bg-slate-200/70 p-1">
            {(
              [
                ["extensions", `Extensions (${enabledCount}/${totalCount})`, Puzzle],
                ["settings", "Cấu hình nhanh", SlidersHorizontal],
                ["raw", "File php.ini", FileCode2],
              ] as const
            ).map(([id, label, Icon]) => (
              <button
                key={id}
                type="button"
                onClick={() => setTab(id)}
                className={`inline-flex items-center gap-1.5 rounded-md px-2.5 py-1 text-xs font-semibold transition ${
                  tab === id
                    ? "bg-white text-sky-700 shadow-2xs"
                    : "text-slate-600 hover:text-slate-900"
                }`}
              >
                <Icon className="h-3.5 w-3.5" />
                {label}
              </button>
            ))}
          </div>
        </div>

        <div className="flex-1 overflow-auto p-6">
          {loading || !profile ? (
            <div className="flex items-center justify-center gap-2 py-16 text-xs text-slate-500">
              <Loader2 className="h-4 w-4 animate-spin text-sky-600" />
              Đang đọc php.ini của PHP {version}...
            </div>
          ) : tab === "extensions" ? (
            <div className="space-y-4">
              <div className="flex flex-wrap items-center justify-between gap-2.5">
                <div className="relative min-w-[220px] flex-1">
                  <Search className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-slate-400" />
                  <input
                    value={extSearch}
                    onChange={(e) => setExtSearch(e.target.value)}
                    placeholder="Tìm nhanh extension (vd: gd, intl, pgsql, soap, opcache)..."
                    className="w-full rounded-lg bg-slate-100 py-2 pl-9 pr-3 text-xs text-slate-800 placeholder-slate-500 outline-none focus:bg-white focus:ring-2 focus:ring-sky-500/40"
                  />
                </div>
                <div className="inline-flex rounded-lg bg-slate-100 p-1 text-xs font-semibold">
                  {(
                    [
                      ["all", "Tất cả"],
                      ["on", `Đang bật (${enabledCount})`],
                      ["off", `Đang tắt (${totalCount - enabledCount})`],
                    ] as const
                  ).map(([id, label]) => (
                    <button
                      key={id}
                      type="button"
                      onClick={() => setExtFilter(id)}
                      className={`rounded-md px-2.5 py-1 transition ${
                        extFilter === id
                          ? "bg-white text-slate-900 shadow-2xs"
                          : "text-slate-500 hover:text-slate-800"
                      }`}
                    >
                      {label}
                    </button>
                  ))}
                </div>
              </div>

              <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
                {filteredExts.map((ext) => {
                  const busy = togglingExt === ext.name;
                  return (
                    <div
                      key={ext.name}
                      className={`flex items-center justify-between gap-3 rounded-xl px-3.5 py-3 transition ${
                        ext.enabled
                          ? "bg-emerald-50/70 ring-1 ring-inset ring-emerald-200/80"
                          : "bg-slate-50"
                      }`}
                    >
                      <div className="min-w-0">
                        <div className="flex items-center gap-1.5">
                          <span className="font-mono text-xs font-bold text-slate-900">
                            {ext.name}
                          </span>
                          {ext.is_zend && (
                            <span className="rounded-full bg-indigo-100 px-1.5 py-0.5 text-[10px] font-bold text-indigo-800">
                              Zend
                            </span>
                          )}
                        </div>
                        <p className="mt-0.5 truncate text-[11px] text-slate-500" title={ext.description}>
                          {ext.description}
                        </p>
                      </div>

                      <button
                        type="button"
                        role="switch"
                        aria-checked={ext.enabled}
                        aria-label={`Bật hoặc tắt extension ${ext.name}`}
                        disabled={busy}
                        onClick={() => void handleToggleExt(ext.name, !ext.enabled)}
                        className={`relative inline-flex h-6 w-11 shrink-0 cursor-pointer items-center rounded-full transition-colors focus-visible:outline-2 focus-visible:outline-sky-500 disabled:opacity-60 ${
                          ext.enabled ? "bg-emerald-500" : "bg-slate-300"
                        }`}
                      >
                        <span
                          className={`inline-block h-4 w-4 transform rounded-full bg-white shadow-xs transition-transform ${
                            ext.enabled ? "translate-x-6" : "translate-x-1"
                          }`}
                        />
                      </button>
                    </div>
                  );
                })}
              </div>
            </div>
          ) : tab === "settings" && formSettings ? (
            <div className="space-y-5">
              <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl bg-sky-50/80 p-4">
                <div>
                  <div className="text-xs font-bold text-sky-950">
                    Bộ thông số đề xuất cho Laravel / Upload lớn
                  </div>
                  <p className="mt-0.5 text-[11px] text-sky-800">
                    memory_limit=512M · upload/post=64M · timeout=120s · Asia/Ho_Chi_Minh
                  </p>
                </div>
                <button
                  type="button"
                  onClick={applyLaravelPreset}
                  className="inline-flex items-center gap-1.5 rounded-lg bg-white px-3 py-1.5 text-xs font-semibold text-sky-700 shadow-2xs transition hover:bg-sky-100"
                >
                  <Sparkles className="h-3.5 w-3.5" /> Điền Preset
                </button>
              </div>

              <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                {(
                  [
                    ["memory_limit", "Giới hạn RAM (memory_limit)", "512M"],
                    ["upload_max_filesize", "File upload tối đa (upload_max_filesize)", "64M"],
                    ["post_max_size", "Kích thước POST (post_max_size)", "64M"],
                    ["max_execution_time", "Thời gian chạy tối đa (giây)", "120"],
                    ["max_input_vars", "Số biến input tối đa (max_input_vars)", "5000"],
                    ["date_timezone", "Múi giờ (date.timezone)", "Asia/Ho_Chi_Minh"],
                  ] as const
                ).map(([field, label, placeholder]) => (
                  <label key={field} className="block space-y-1.5">
                    <span className="text-xs font-semibold text-slate-700">{label}</span>
                    <input
                      value={formSettings[field]}
                      onChange={(e) =>
                        setFormSettings({ ...formSettings, [field]: e.target.value })
                      }
                      placeholder={placeholder}
                      className="w-full rounded-lg bg-slate-100 px-3 py-2 font-mono text-xs text-slate-900 outline-none focus:bg-white focus:ring-2 focus:ring-sky-500/40"
                    />
                  </label>
                ))}

                <label className="block space-y-1.5">
                  <span className="text-xs font-semibold text-slate-700">
                    Hiển thị lỗi (display_errors)
                  </span>
                  <select
                    value={formSettings.display_errors}
                    onChange={(e) =>
                      setFormSettings({ ...formSettings, display_errors: e.target.value })
                    }
                    className="w-full rounded-lg bg-slate-100 px-3 py-2 font-mono text-xs text-slate-900 outline-none focus:bg-white focus:ring-2 focus:ring-sky-500/40"
                  >
                    <option value="On">On (Dev)</option>
                    <option value="Off">Off (Production-like)</option>
                  </select>
                </label>
              </div>

              <div className="flex items-center justify-end gap-2 pt-2">
                <button
                  type="button"
                  onClick={() => void handleSaveSettings()}
                  disabled={saving}
                  className="inline-flex items-center gap-1.5 rounded-lg bg-sky-600 px-4 py-2 text-xs font-semibold text-white shadow-sm hover:bg-sky-700 disabled:opacity-50"
                >
                  {saving ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <Save className="h-3.5 w-3.5" />
                  )}
                  Lưu & Áp dụng ngay
                </button>
              </div>
            </div>
          ) : (
            <div className="flex h-full flex-col gap-3">
              <div className="flex items-center justify-between text-xs text-slate-500">
                <span>
                  Chỉnh sửa trực tiếp nội dung file <code className="text-slate-700">php.ini</code> (tự backup bản gốc tại <code className="text-slate-700">.bird-backup</code>).
                </span>
                <button
                  type="button"
                  onClick={() => void handleSaveRaw()}
                  disabled={saving || !rawDirty}
                  className="inline-flex items-center gap-1.5 rounded-lg bg-sky-600 px-3.5 py-1.5 text-xs font-semibold text-white shadow-sm hover:bg-sky-700 disabled:opacity-45"
                >
                  {saving ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <Save className="h-3.5 w-3.5" />
                  )}
                  Lưu file php.ini
                </button>
              </div>
              <textarea
                value={rawDraft}
                onChange={(e) => setRawDraft(e.target.value)}
                spellCheck={false}
                className="min-h-[460px] flex-1 rounded-xl bg-slate-50 p-4 font-mono text-xs leading-relaxed text-slate-900 outline-none ring-1 ring-slate-200 focus:bg-white focus:ring-2 focus:ring-sky-500/40"
              />
            </div>
          )}
        </div>
      </aside>
    </div>
  );
}

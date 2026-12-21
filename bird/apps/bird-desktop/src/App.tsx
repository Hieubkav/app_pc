import { useCallback, useEffect, useState } from "react";
import { Toaster, toast } from "sonner";
import { birdApi, formatBytes, subscribeBirdEvents } from "./lib/api";
import type { HttpTrace, LogEntry, PhpVersion, RuntimeSnapshot, TelemetryPoint } from "./lib/types";
import { TopTelemetryBar, type TabId } from "./components/TopTelemetryBar";
import { OverviewPanel } from "./components/OverviewPanel";
import { SitesPanel } from "./components/SitesPanel";
import { DbStudioPanel } from "./components/DbStudioPanel";
import { LogsPanel } from "./components/LogsPanel";
import { PhpIniDrawer } from "./components/PhpIniDrawer";

export function App() {
  const [snapshot, setSnapshot] = useState<RuntimeSnapshot | null>(null);
  const [traces, setTraces] = useState<HttpTrace[]>([]);
  const [logs, setLogs] = useState<LogEntry[]>([]);
  const [telemetry, setTelemetry] = useState<TelemetryPoint[]>([]);
  const [tab, setTab] = useState<TabId>("overview");
  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [iniDrawerPhp, setIniDrawerPhp] = useState<PhpVersion | null>(null);
  const busy = busyKey !== null;

  const notify = useCallback((text: string, isError = false) => {
    if (isError) {
      toast.error(text, { duration: 5000 });
    } else {
      toast.success(text, { duration: 3600 });
    }
  }, []);

  const applySnapshot = useCallback((snap: RuntimeSnapshot) => {
    setSnapshot(snap);
    setTraces(snap.recent_traces);
    setLogs(snap.recent_logs);
    setTelemetry(snap.telemetry_history);
  }, []);

  useEffect(() => {
    let mounted = true;
    let unlisteners: (() => void)[] = [];

    (async () => {
      try {
        const snap = await birdApi.getSnapshot();
        if (mounted) applySnapshot(snap);
        unlisteners = await subscribeBirdEvents({
          onSnapshot: (s) => {
            if (mounted) setSnapshot(s);
          },
          onTrace: (tr) => {
            if (!mounted) return;
            setTraces((prev) => [...prev.slice(-199), tr]);
            setSnapshot((prev) =>
              prev
                ? {
                    ...prev,
                    proxy: {
                      ...prev.proxy,
                      total_requests: prev.proxy.total_requests + 1,
                    },
                  }
                : prev
            );
          },
          onTelemetry: (pt) => {
            if (!mounted) return;
            setTelemetry((prev) => [...prev.slice(-59), pt]);
            setSnapshot((prev) => {
              if (!prev) return prev;
              if (
                prev.proxy.running === pt.proxy_running &&
                prev.mysql.mode === pt.mysql_mode
              ) {
                return prev;
              }
              return {
                ...prev,
                proxy: { ...prev.proxy, running: pt.proxy_running },
                mysql: { ...prev.mysql, mode: pt.mysql_mode },
              };
            });
          },
          onLog: (entry) => {
            if (mounted) setLogs((prev) => [...prev.slice(-299), entry]);
          },
          onDownload: (dl) => {
            if (!mounted) return;
            const toastId = `dl:${dl.url}`;
            if (dl.stage === "started") {
              toast.loading(`Đang tải xuống ${dl.filename}...`, {
                id: toastId,
                description: dl.path || "Đang lưu vào thư mục Downloads",
              });
            } else if (dl.success) {
              toast.success(`Đã xuất xong ${dl.filename}`, {
                id: toastId,
                description: `${dl.bytes ? `${formatBytes(dl.bytes)} · ` : ""}${dl.path || "Downloads"}`,
                duration: 7000,
                action: dl.path
                  ? {
                      label: "Mở thư mục",
                      onClick: () => void birdApi.openInExplorer(dl.path),
                    }
                  : undefined,
              });
            } else {
              toast.error(`Tải xuống ${dl.filename} thất bại`, {
                id: toastId,
                duration: 5000,
              });
            }
          },
        });
      } catch (e) {
        if (mounted) notify(`Không kết nối được Bird Rust Core: ${String(e)}`, true);
      }
    })();

    return () => {
      mounted = false;
      for (const u of unlisteners) u();
    };
  }, [applySnapshot, notify]);

  const runAction = async (
    key: string,
    fn: () => Promise<RuntimeSnapshot>,
    okMsg?: string
  ): Promise<RuntimeSnapshot | null> => {
    setBusyKey(key);
    try {
      const snap = await fn();
      setSnapshot(snap);
      if (okMsg) notify(okMsg);
      return snap;
    } catch (e) {
      notify(String(e), true);
      return null;
    } finally {
      setBusyKey(null);
    }
  };

  const handleSetGlobalPhp = (v: PhpVersion) => {
    setSnapshot((prev) => (prev ? { ...prev, global_php: v } : prev));
    void runAction(
      `cli:${v}`,
      () => birdApi.setGlobalPhp(v),
      `Đã đặt php -v toàn máy → PHP ${v}`
    );
  };

  if (!snapshot) {
    return (
      <div className="flex min-h-screen items-center justify-center bg-[#eaeff5] text-sm font-medium text-slate-600">
        Đang khởi tạo Bird Rust Core...
      </div>
    );
  }

  return (
    <div className="flex min-h-screen flex-col bg-[#eaeff5] text-slate-900">
      <TopTelemetryBar
        snapshot={snapshot}
        activeTab={tab}
        logCount={logs.length}
        busy={busyKey === "all" || busyKey === "proxy"}
        onSelectTab={setTab}
        onStartAll={() => void runAction("all", () => birdApi.startAll(), "Đã khởi động Bird Stack")}
        onStopAll={() => void runAction("all", () => birdApi.stopAll(), "Đã dừng toàn bộ dịch vụ")}
        onToggleProxyPort={(port) =>
          void runAction("proxy", () => birdApi.startProxy(port), `HTTP Proxy chuyển sang cổng ${port}`)
        }
        onSetGlobalPhp={handleSetGlobalPhp}
      />

      <main
        className={
          tab === "db"
            ? "flex w-full flex-1 flex-col overflow-hidden"
            : "mx-auto w-full max-w-[1440px] flex-1 px-5 py-5"
        }
      >
        {tab === "overview" && (
          <OverviewPanel
            snapshot={snapshot}
            traces={traces}
            telemetry={telemetry}
            busyKey={busyKey}
            onStartAll={() => void runAction("all", () => birdApi.startAll(), "Đã khởi động Bird Stack")}
            onStartProxy={(p) =>
              void runAction(
                "proxy",
                () => birdApi.startProxy(p),
                `HTTP Proxy đã bật${p ? ` trên cổng ${p}` : ""}`
              )
            }
            onStopProxy={() => void runAction("proxy", () => birdApi.stopProxy(), "Đã dừng HTTP Proxy")}
            onStartMysql={() => void runAction("mysql", () => birdApi.startMysql(), "MariaDB đã sẵn sàng")}
            onStopMysql={() => void runAction("mysql", () => birdApi.stopMysql(), "Đã tắt MariaDB an toàn")}
            onWarmPhp={(v: PhpVersion) =>
              void runAction(`php:${v}`, () => birdApi.warmPhp(v), `Đã bật 3 workers PHP ${v}`)
            }
            onStopPhp={(v: PhpVersion) =>
              void runAction(`php:${v}`, () => birdApi.stopPhp(v), `Đã dừng workers PHP ${v}`)
            }
            onSetGlobalPhp={handleSetGlobalPhp}
            onOpenPhpIni={(v: PhpVersion) => setIniDrawerPhp(v)}
            onClearTraces={() => {
              void birdApi.clearTraces();
              setTraces([]);
            }}
            onOpenUrl={(url) => void birdApi.openUrl(url)}
            onInstallPhpMyAdmin={() =>
              void runAction(
                "pma-install",
                () => birdApi.installPhpMyAdmin(),
                "Đã cài đặt phpMyAdmin độc lập cho Bird"
              )
            }
            onSwitchTab={setTab}
          />
        )}

        {tab === "sites" && (
          <SitesPanel
            snapshot={snapshot}
            busy={busy}
            onSetSitePhp={(id, v) =>
              void runAction(`site:${id}`, () => birdApi.setSitePhp(id, v), `Đã đổi ${id} → PHP ${v}`)
            }
            onToggleSite={(id, enabled) =>
              void runAction(`site:${id}`, () => birdApi.toggleSite(id, enabled))
            }
            onAddParkPath={async (p) => {
              await runAction("park", () => birdApi.addParkPath(p), `Đã park thư mục ${p}`);
            }}
            onAddManualSite={async (name, rootPath, php) => {
              await runAction(
                "add-site",
                () => birdApi.addManualSite(name, rootPath, php),
                `Đã link site ${name}`
              );
            }}
            onRescan={() => void runAction("rescan", () => birdApi.rescanSites(), "Đã quét lại danh sách sites")}
            onSyncHosts={() => {
              setBusyKey("hosts");
              birdApi
                .syncHosts()
                .then(([count, snap]) => {
                  setSnapshot(snap);
                  notify(`Đã sync ${count} domain vào block Bird trong hosts`);
                })
                .catch((e) => notify(String(e), true))
                .finally(() => setBusyKey(null));
            }}
            onOpenUrl={(url) => void birdApi.openUrl(url)}
            onOpenFolder={(path) => void birdApi.openInExplorer(path)}
          />
        )}

        <div
          className={
            tab === "db"
              ? "flex w-full flex-1 flex-col overflow-hidden"
              : "hidden"
          }
        >
          <DbStudioPanel
            snapshot={snapshot}
            onStartMysql={async () => {
              await runAction("mysql", () => birdApi.startMysql(), "MariaDB đã sẵn sàng");
            }}
            onStartProxy={() =>
              runAction("proxy", () => birdApi.startProxy(null), "HTTP Proxy đã bật")
            }
            onInstallPhpMyAdmin={() =>
              runAction(
                "pma-install",
                () => birdApi.installPhpMyAdmin(),
                "Đã cài đặt phpMyAdmin độc lập cho Bird"
              )
            }
            onOpenUrl={(url) => void birdApi.openUrl(url)}
            onNotify={notify}
          />
        </div>

        {tab === "logs" && (
          <LogsPanel
            snapshot={snapshot}
            logs={logs}
            onClearLogs={() => {
              void birdApi.clearLogs();
              setLogs([]);
            }}
          />
        )}
      </main>

      <Toaster
        position="bottom-right"
        richColors
        closeButton
        expand
        visibleToasts={4}
      />

      <PhpIniDrawer
        version={iniDrawerPhp}
        installedVersions={
          new Set(snapshot.php_pools.filter((p) => p.installed).map((p) => p.version))
        }
        onChangeVersion={(v) => setIniDrawerPhp(v)}
        onClose={() => setIniDrawerPhp(null)}
        onNotify={notify}
      />
    </div>
  );
}

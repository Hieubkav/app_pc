import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  BirdEventEnvelope,
  ColumnMeta,
  DatabaseSchemaGraph,
  DatabaseSummary,
  DownloadProgressEvent,
  HttpTrace,
  LogEntry,
  PhpIniProfile,
  PhpQuickSettings,
  PhpVersion,
  RuntimeSnapshot,
  SqlQueryResult,
  SqlTransferResult,
  TableRowsPage,
  TableSummary,
  TelemetryPoint,
} from "./types";

export const birdApi = {
  getSnapshot: () => invoke<RuntimeSnapshot>("get_snapshot"),
  startAll: () => invoke<RuntimeSnapshot>("start_all"),
  stopAll: () => invoke<RuntimeSnapshot>("stop_all"),
  startProxy: (port?: number | null) =>
    invoke<RuntimeSnapshot>("start_proxy", { port: port ?? null }),
  stopProxy: () => invoke<RuntimeSnapshot>("stop_proxy"),
  setGlobalPhp: (version: PhpVersion) =>
    invoke<RuntimeSnapshot>("set_global_php", { version }),
  warmPhp: (version: PhpVersion) => invoke<RuntimeSnapshot>("warm_php", { version }),
  stopPhp: (version: PhpVersion) => invoke<RuntimeSnapshot>("stop_php", { version }),
  setSitePhp: (siteId: string, version: PhpVersion) =>
    invoke<RuntimeSnapshot>("set_site_php", { siteId, version }),
  toggleSite: (siteId: string, enabled: boolean) =>
    invoke<RuntimeSnapshot>("toggle_site", { siteId, enabled }),
  addParkPath: (path: string) => invoke<RuntimeSnapshot>("add_park_path", { path }),
  addManualSite: (name: string, rootPath: string, phpVersion: PhpVersion) =>
    invoke<RuntimeSnapshot>("add_manual_site", { name, rootPath, phpVersion }),
  rescanSites: () => invoke<RuntimeSnapshot>("rescan_sites"),
  installPhpMyAdmin: () => invoke<RuntimeSnapshot>("install_phpmyadmin"),
  syncHosts: () => invoke<[number, RuntimeSnapshot]>("sync_hosts"),
  startMysql: () => invoke<RuntimeSnapshot>("start_mysql"),
  stopMysql: () => invoke<RuntimeSnapshot>("stop_mysql"),
  clearTraces: () => invoke<void>("clear_traces"),
  clearLogs: () => invoke<void>("clear_logs"),
  dbListDatabases: () => invoke<DatabaseSummary[]>("db_list_databases"),
  dbListTables: (database: string) =>
    invoke<TableSummary[]>("db_list_tables", { database }),
  dbDescribeTable: (database: string, table: string) =>
    invoke<ColumnMeta[]>("db_describe_table", { database, table }),
  dbBrowseTable: (
    database: string,
    table: string,
    page: number,
    pageSize: number,
    search?: string,
    sortBy?: string | null,
    sortDir?: "asc" | "desc" | null
  ) =>
    invoke<TableRowsPage>("db_browse_table", {
      database,
      table,
      page,
      pageSize,
      search: search ?? null,
      sortBy: sortBy ?? null,
      sortDir: sortDir ?? null,
    }),
  dbExecuteSql: (database: string | null, sql: string) =>
    invoke<SqlQueryResult>("db_execute_sql", { database, sql }),
  dbCreateDatabase: (name: string) => invoke<void>("db_create_database", { name }),
  dbDropDatabase: (name: string) => invoke<void>("db_drop_database", { name }),
  dbBackupDatabase: (database: string) =>
    invoke<string>("db_backup_database", { database }),
  dbExportDatabase: (database: string, destPath?: string | null) =>
    invoke<SqlTransferResult>("db_export_database", {
      database,
      destPath: destPath ?? null,
    }),
  dbExportDatabaseWithDialog: (database: string) =>
    invoke<SqlTransferResult | null>("db_export_database_with_dialog", { database }),
  dbImportSqlFile: (database: string, sqlPath: string) =>
    invoke<SqlTransferResult>("db_import_sql_file", { database, sqlPath }),
  dbImportSqlWithDialog: (database: string) =>
    invoke<SqlTransferResult | null>("db_import_sql_with_dialog", { database }),
  dbGetSchemaGraph: (database: string) =>
    invoke<DatabaseSchemaGraph>("db_get_schema_graph", { database }),
  phpIniRead: (version: PhpVersion) =>
    invoke<PhpIniProfile>("php_ini_read", { version }),
  phpIniToggleExtension: (version: PhpVersion, name: string, enabled: boolean) =>
    invoke<PhpIniProfile>("php_ini_toggle_extension", { version, name, enabled }),
  phpIniUpdateSettings: (version: PhpVersion, settings: PhpQuickSettings) =>
    invoke<PhpIniProfile>("php_ini_update_settings", { version, settings }),
  phpIniSaveRaw: (version: PhpVersion, content: string) =>
    invoke<PhpIniProfile>("php_ini_save_raw", { version, content }),
  openInExplorer: (path: string) => invoke<void>("open_in_explorer", { path }),
  openUrl: (url: string) => invoke<void>("open_url", { url }),
};

export async function subscribeBirdEvents(handlers: {
  onSnapshot: (snap: RuntimeSnapshot) => void;
  onTrace: (trace: HttpTrace) => void;
  onTelemetry: (point: TelemetryPoint) => void;
  onLog: (log: LogEntry) => void;
  onDownload?: (dl: DownloadProgressEvent) => void;
}): Promise<UnlistenFn[]> {
  const listeners: Promise<UnlistenFn>[] = [
    listen<BirdEventEnvelope<RuntimeSnapshot>>("bird:snapshot", (e) => {
      handlers.onSnapshot(e.payload.payload);
    }),
    listen<BirdEventEnvelope<HttpTrace>>("bird:trace", (e) => {
      handlers.onTrace(e.payload.payload);
    }),
    listen<BirdEventEnvelope<TelemetryPoint>>("bird:telemetry", (e) => {
      handlers.onTelemetry(e.payload.payload);
    }),
    listen<BirdEventEnvelope<LogEntry>>("bird:log", (e) => {
      handlers.onLog(e.payload.payload);
    }),
  ];
  if (handlers.onDownload) {
    const onDl = handlers.onDownload;
    listeners.push(
      listen<DownloadProgressEvent>("bird:download", (e) => {
        onDl(e.payload);
      })
    );
  }
  return Promise.all(listeners);
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export function formatTime(iso: string): string {
  const d = new Date(iso);
  return d.toLocaleTimeString("vi-VN", {
    hour12: false,
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
}

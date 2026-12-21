export type PhpVersion = "8.1" | "8.2" | "8.3" | "8.4" | "8.5";

export const PHP_VERSIONS: PhpVersion[] = ["8.1", "8.2", "8.3", "8.4", "8.5"];

export type FrameworkKind =
  | "laravel"
  | "apiato"
  | "word_press"
  | "php_my_admin"
  | "generic_php";

export type SiteOrigin =
  | "herd_linked"
  | "parked_dir"
  | "manual"
  | "system_builtin";

export type MysqlMode = "stopped" | "owned_by_bird" | "attached_external";

export type LogLevel = "info" | "warn" | "error" | "debug";

export interface SiteEntry {
  id: string;
  name: string;
  domain: string;
  root_path: string;
  document_root: string;
  php_version: PhpVersion;
  framework: FrameworkKind;
  origin: SiteOrigin;
  composer_php_constraint: string | null;
  enabled: boolean;
  in_hosts: boolean;
}

export interface MysqlStatus {
  mode: MysqlMode;
  port: number;
  version: string | null;
  binary_path: string | null;
  data_dir: string | null;
  pid: number | null;
  database_count: number;
  message: string;
}

export interface PhpPoolStatus {
  version: PhpVersion;
  installed: boolean;
  full_version: string;
  running_workers: number;
  target_workers: number;
  base_port: number;
  total_requests: number;
}

export interface ProxyStatus {
  running: boolean;
  port: number;
  coexistence_mode: boolean;
  port_80_owner: string | null;
  total_requests: number;
  active_requests: number;
}

export interface PortConflict {
  port: number;
  pid: number | null;
  process_name: string;
}

export interface HttpTrace {
  id: string;
  timestamp: string;
  method: string;
  host: string;
  site_name: string;
  path: string;
  status: number;
  duration_ms: number;
  bytes: number;
  php_version: PhpVersion | null;
  is_static: boolean;
  error: string | null;
}

export interface LogEntry {
  id: string;
  timestamp: string;
  source: string;
  level: LogLevel;
  message: string;
}

export interface TelemetryPoint {
  timestamp: string;
  cpu_percent: number;
  memory_used_mb: number;
  memory_total_mb: number;
  requests_per_sec: number;
  active_php_workers: number;
  mysql_mode: MysqlMode;
  proxy_running: boolean;
}

export interface RuntimeSnapshot {
  proxy: ProxyStatus;
  mysql: MysqlStatus;
  php_pools: PhpPoolStatus[];
  sites: SiteEntry[];
  park_paths: string[];
  phpmyadmin_available: boolean;
  phpmyadmin_standalone: boolean;
  phpmyadmin_version: string | null;
  phpmyadmin_path: string | null;
  phpmyadmin_url: string;
  port_conflicts: PortConflict[];
  recent_traces: HttpTrace[];
  recent_logs: LogEntry[];
  telemetry_history: TelemetryPoint[];
  hosts_writable: boolean;
  default_php: PhpVersion;
  global_php: PhpVersion;
  global_php_bin_dir: string;
  global_php_on_path: boolean;
}

export interface BirdEventEnvelope<T> {
  type: "snapshot" | "http_trace" | "telemetry" | "log";
  payload: T;
}

export interface DownloadProgressEvent {
  stage: "started" | "finished";
  filename: string;
  path: string;
  url: string;
  success?: boolean;
  bytes?: number;
}

export interface DatabaseSummary {
  name: string;
  table_count: number;
  size_bytes: number;
  is_system: boolean;
}

export interface TableSummary {
  name: string;
  engine: string;
  row_estimate: number;
  size_bytes: number;
  collation: string;
}

export interface ColumnMeta {
  name: string;
  data_type: string;
  nullable: boolean;
  key: string;
  default_value: string | null;
  extra: string;
}

export interface TableRowsPage {
  database: string;
  table: string;
  columns: string[];
  rows: (string | null)[][];
  total_rows: number;
  page: number;
  page_size: number;
  duration_ms: number;
}

export interface SqlQueryResult {
  columns: string[];
  rows: (string | null)[][];
  rows_affected: number;
  duration_ms: number;
  is_result_set: boolean;
  message: string;
}

export interface PhpExtensionItem {
  name: string;
  dll_file: string;
  enabled: boolean;
  is_zend: boolean;
  description: string;
}

export interface PhpQuickSettings {
  memory_limit: string;
  upload_max_filesize: string;
  post_max_size: string;
  max_execution_time: string;
  max_input_vars: string;
  display_errors: string;
  date_timezone: string;
}

export interface PhpIniProfile {
  version: PhpVersion;
  full_version: string;
  ini_path: string;
  ext_dir: string;
  extensions: PhpExtensionItem[];
  settings: PhpQuickSettings;
  raw_content: string;
}

export interface SchemaColumnNode {
  name: string;
  data_type: string;
  is_primary: boolean;
  is_foreign: boolean;
  nullable: boolean;
}

export interface SchemaTableNode {
  name: string;
  engine: string;
  row_estimate: number;
  size_bytes: number;
  columns: SchemaColumnNode[];
}

export type SchemaEdgeKind = "foreign_key" | "inferred";

export interface SchemaRelationEdge {
  id: string;
  from_table: string;
  from_column: string;
  to_table: string;
  to_column: string;
  kind: SchemaEdgeKind;
}

export interface DatabaseSchemaGraph {
  database: string;
  tables: SchemaTableNode[];
  edges: SchemaRelationEdge[];
}

export interface SqlTransferResult {
  database: string;
  file_path: string;
  bytes: number;
  duration_ms: number;
}

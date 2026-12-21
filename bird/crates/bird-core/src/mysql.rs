use crate::discovery::XamppDiscovery;
use crate::types::{
    ColumnMeta, DatabaseSchemaGraph, DatabaseSummary, LogLevel, MysqlMode, MysqlStatus,
    SchemaColumnNode, SchemaEdgeKind, SchemaRelationEdge, SchemaTableNode, SqlQueryResult,
    SqlTransferResult, TableRowsPage, TableSummary,
};
use anyhow::{Context, Result, anyhow};
use chrono::{NaiveDate, NaiveDateTime, NaiveTime, Utc};
use parking_lot::Mutex;
use sqlx::mysql::{MySqlConnectOptions, MySqlPoolOptions, MySqlRow};
use sqlx::{Column, Executor, MySqlPool, Row, TypeInfo, ValueRef};
use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};
use sysinfo::{ProcessesToUpdate, System};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub type LogFn = Arc<dyn Fn(&str, LogLevel, String) + Send + Sync>;

struct MysqlProcessState {
    mode: MysqlMode,
    child: Option<Child>,
    pid: Option<u32>,
    message: String,
}

pub struct MysqlGuardian {
    runtime_dir: PathBuf,
    port: u16,
    user: String,
    password: String,
    xampp: Option<XamppDiscovery>,
    state: Mutex<MysqlProcessState>,
    on_log: LogFn,
}

impl MysqlGuardian {
    pub fn new(
        runtime_dir: PathBuf,
        port: u16,
        user: String,
        password: String,
        xampp: Option<XamppDiscovery>,
        on_log: LogFn,
    ) -> Self {
        let mut initial_mode = MysqlMode::Stopped;
        let mut initial_pid = None;
        let mut initial_msg = "MariaDB đang tắt. Sẵn sàng khởi động an toàn với dữ liệu XAMPP.".to_string();

        if is_tcp_open(port) {
            initial_mode = MysqlMode::AttachedExternal;
            initial_pid = find_external_mysqld_pid();
            initial_msg = format!(
                "Phát hiện MySQL/MariaDB bên ngoài đang chạy trên cổng {port} (XAMPP). Bird tự động Attach để bảo vệ InnoDB."
            );
        }

        Self {
            runtime_dir,
            port,
            user,
            password,
            xampp,
            state: Mutex::new(MysqlProcessState {
                mode: initial_mode,
                child: None,
                pid: initial_pid,
                message: initial_msg,
            }),
            on_log,
        }
    }

    pub fn refresh_status(&self) -> MysqlStatus {
        let mut guard = self.state.lock();

        match guard.mode {
            MysqlMode::OwnedByBird => {
                let alive = guard
                    .child
                    .as_mut()
                    .is_some_and(|c| matches!(c.try_wait(), Ok(None)));
                if !alive && !is_tcp_open(self.port) {
                    guard.mode = MysqlMode::Stopped;
                    guard.child = None;
                    guard.pid = None;
                    guard.message = "MariaDB đã dừng.".to_string();
                }
            }
            MysqlMode::AttachedExternal => {
                if !is_tcp_open(self.port) {
                    guard.mode = MysqlMode::Stopped;
                    guard.pid = None;
                    guard.message = "MySQL bên ngoài đã tắt.".to_string();
                }
            }
            MysqlMode::Stopped => {
                if is_tcp_open(self.port) {
                    guard.mode = MysqlMode::AttachedExternal;
                    guard.pid = find_external_mysqld_pid();
                    guard.message = format!(
                        "Tự động Attach vào MySQL/MariaDB đang mở sẵn trên cổng {}.",
                        self.port
                    );
                }
            }
        }

        let (version, binary_path, data_dir, db_count) = match &self.xampp {
            Some(x) => {
                let live_count = x
                    .mysql_data_dir
                    .as_ref()
                    .and_then(|dir| count_user_databases_in_dir(dir))
                    .unwrap_or(x.database_dirs.len());
                (
                    x.mysql_version.clone(),
                    x.mysqld_exe.clone(),
                    x.mysql_data_dir.clone(),
                    live_count,
                )
            }
            None => (None, None, None, 0),
        };

        MysqlStatus {
            mode: guard.mode,
            port: self.port,
            version,
            binary_path,
            data_dir,
            pid: guard.pid,
            database_count: db_count,
            message: guard.message.clone(),
        }
    }

    pub fn start(&self) -> Result<MysqlStatus> {
        {
            let mut guard = self.state.lock();
            if is_tcp_open(self.port) {
                if guard.mode != MysqlMode::OwnedByBird {
                    guard.mode = MysqlMode::AttachedExternal;
                    guard.pid = find_external_mysqld_pid();
                    guard.message = format!(
                        "InnoDB Guard: Đã có mysqld chạy trên cổng {}. Bird chuyển sang chế độ Attach (không spawn trùng).",
                        self.port
                    );
                    (self.on_log)("mysql", LogLevel::Info, guard.message.clone());
                }
                drop(guard);
                return Ok(self.refresh_status());
            }

            if let Some(ext_pid) = find_external_mysqld_pid() {
                return Err(anyhow!(
                    "InnoDB Guard chặn khởi chạy: phát hiện tiến trình mysqld.exe (PID {ext_pid}) đang chạy nền. Hãy chờ nó mở cổng hoặc tắt từ XAMPP trước."
                ));
            }
        }

        let xampp = self
            .xampp
            .as_ref()
            .ok_or_else(|| anyhow!("Không tìm thấy thư mục XAMPP (C:\\xampp) để kế thừa MariaDB."))?;
        let mysqld = xampp
            .mysqld_exe
            .as_ref()
            .ok_or_else(|| anyhow!("Không tìm thấy C:\\xampp\\mysql\\bin\\mysqld.exe"))?;
        let data_dir = xampp
            .mysql_data_dir
            .as_ref()
            .ok_or_else(|| anyhow!("Không tìm thấy thư mục data C:\\xampp\\mysql\\data"))?;

        let mysql_runtime = self.runtime_dir.join("mysql");
        fs::create_dir_all(&mysql_runtime)?;
        let ini_path = mysql_runtime.join("my-bird.ini");
        let err_log = mysql_runtime.join("bird-mysql.err");
        let pid_file = mysql_runtime.join("bird-mysql.pid");

        let basedir = xampp.root.join("mysql");
        let ini_content = format!(
            "[mysqld]\r\n\
             port={port}\r\n\
             basedir=\"{basedir}\"\r\n\
             datadir=\"{datadir}\"\r\n\
             pid-file=\"{pid_file}\"\r\n\
             log-error=\"{err_log}\"\r\n\
             bind-address=127.0.0.1\r\n\
             max_allowed_packet=64M\r\n\
             innodb_data_home_dir=\"{datadir}\"\r\n\
             innodb_data_file_path=ibdata1:10M:autoextend\r\n\
             innodb_log_group_home_dir=\"{datadir}\"\r\n\
             innodb_buffer_pool_size=64M\r\n\
             innodb_log_file_size=5M\r\n\
             innodb_log_buffer_size=8M\r\n\
             innodb_flush_log_at_trx_commit=1\r\n\
             innodb_lock_wait_timeout=50\r\n\
             character-set-server=utf8mb4\r\n\
             collation-server=utf8mb4_general_ci\r\n",
            port = self.port,
            basedir = to_forward_slash(&basedir),
            datadir = to_forward_slash(data_dir),
            pid_file = to_forward_slash(&pid_file),
            err_log = to_forward_slash(&err_log),
        );
        fs::write(&ini_path, ini_content)?;

        (self.on_log)(
            "mysql",
            LogLevel::Info,
            format!(
                "Đang khởi chạy MariaDB ({}) dùng dữ liệu {}",
                mysqld.display(),
                data_dir.display()
            ),
        );

        let mut cmd = Command::new(mysqld);
        cmd.arg(format!("--defaults-file={}", ini_path.display()))
            .arg("--standalone")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let mut child = cmd
            .spawn()
            .with_context(|| format!("Không khởi chạy được {}", mysqld.display()))?;
        let pid = child.id();

        let started = Instant::now();
        let timeout = Duration::from_secs(15);
        while started.elapsed() < timeout {
            if is_tcp_open(self.port) {
                let mut guard = self.state.lock();
                guard.mode = MysqlMode::OwnedByBird;
                guard.child = Some(child);
                guard.pid = Some(pid);
                guard.message = format!(
                    "MariaDB đang chạy (PID {pid}) trên cổng {}, kế thừa toàn bộ dữ liệu XAMPP.",
                    self.port
                );
                (self.on_log)("mysql", LogLevel::Info, guard.message.clone());
                drop(guard);
                return Ok(self.refresh_status());
            }
            if let Ok(Some(exit_status)) = child.try_wait() {
                let err_tail = fs::read_to_string(&err_log).unwrap_or_default();
                let snippet: String = err_tail
                    .lines()
                    .rev()
                    .take(8)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect::<Vec<_>>()
                    .join("\n");
                return Err(anyhow!(
                    "mysqld.exe thoát sớm ({exit_status}). Log lỗi:\n{snippet}"
                ));
            }
            std::thread::sleep(Duration::from_millis(120));
        }

        let _ = self.graceful_shutdown_command();
        Err(anyhow!(
            "MariaDB không mở cổng {} sau {} giây.",
            self.port,
            timeout.as_secs()
        ))
    }

    pub fn stop(&self) -> Result<MysqlStatus> {
        let mode = self.state.lock().mode;
        match mode {
            MysqlMode::Stopped => return Ok(self.refresh_status()),
            MysqlMode::AttachedExternal => {
                (self.on_log)(
                    "mysql",
                    LogLevel::Warn,
                    "MySQL đang do XAMPP/bên ngoài quản lý — Bird không tắt tiến trình ngoài để bảo vệ dữ liệu.".to_string(),
                );
                return Ok(self.refresh_status());
            }
            MysqlMode::OwnedByBird => {}
        }

        (self.on_log)(
            "mysql",
            LogLevel::Info,
            "Đang tắt MariaDB an toàn bằng mysqladmin shutdown (bảo vệ InnoDB)...".to_string(),
        );

        let _ = self.graceful_shutdown_command();

        let deadline = Instant::now() + Duration::from_secs(12);
        let mut exited_cleanly = false;
        while Instant::now() < deadline {
            let done = {
                let mut guard = self.state.lock();
                if let Some(child) = guard.child.as_mut() {
                    matches!(child.try_wait(), Ok(Some(_)))
                } else {
                    !is_tcp_open(self.port)
                }
            };
            if done && !is_tcp_open(self.port) {
                exited_cleanly = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(150));
        }

        let mut guard = self.state.lock();
        if exited_cleanly {
            guard.child = None;
            guard.pid = None;
            guard.mode = MysqlMode::Stopped;
            guard.message = "MariaDB đã tắt sạch sẽ (InnoDB flushed).".to_string();
            (self.on_log)("mysql", LogLevel::Info, guard.message.clone());
        } else {
            guard.message = "Cảnh báo: MariaDB phản hồi chậm khi shutdown — Bird không force-kill để tránh hỏng InnoDB.".to_string();
            (self.on_log)("mysql", LogLevel::Warn, guard.message.clone());
        }
        drop(guard);
        Ok(self.refresh_status())
    }

    fn graceful_shutdown_command(&self) -> Result<()> {
        let Some(admin) = self.xampp.as_ref().and_then(|x| x.mysqladmin_exe.as_ref()) else {
            return Err(anyhow!("Không tìm thấy mysqladmin.exe"));
        };
        let mut cmd = Command::new(admin);
        cmd.arg("-h")
            .arg("127.0.0.1")
            .arg("-P")
            .arg(self.port.to_string())
            .arg("-u")
            .arg(&self.user);
        if !self.password.is_empty() {
            cmd.arg(format!("-p{}", self.password));
        }
        cmd.arg("shutdown")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        let _ = cmd.status()?;
        Ok(())
    }

    async fn connect_pool(&self, database: Option<&str>) -> Result<MySqlPool> {
        if !is_tcp_open(self.port) {
            return Err(anyhow!(
                "MariaDB chưa chạy trên cổng {}. Hãy bật MariaDB trong Bird trước.",
                self.port
            ));
        }
        let mut opts = MySqlConnectOptions::new()
            .host("127.0.0.1")
            .port(self.port)
            .username(&self.user);
        if !self.password.is_empty() {
            opts = opts.password(&self.password);
        }
        if let Some(db) = database {
            if !db.trim().is_empty() {
                opts = opts.database(db);
            }
        }
        MySqlPoolOptions::new()
            .max_connections(3)
            .acquire_timeout(Duration::from_secs(6))
            .connect_with(opts)
            .await
            .context("Không kết nối được MariaDB bằng sqlx")
    }

    pub async fn list_databases(&self) -> Result<Vec<DatabaseSummary>> {
        let pool = self.connect_pool(None).await?;
        let rows = sqlx::query(
            "SELECT s.SCHEMA_NAME AS name, \
                    COUNT(t.TABLE_NAME) AS table_count, \
                    CAST(COALESCE(SUM(COALESCE(t.DATA_LENGTH, 0) + COALESCE(t.INDEX_LENGTH, 0)), 0) AS SIGNED) AS size_bytes \
             FROM information_schema.SCHEMATA s \
             LEFT JOIN information_schema.TABLES t ON t.TABLE_SCHEMA = s.SCHEMA_NAME \
             GROUP BY s.SCHEMA_NAME \
             ORDER BY s.SCHEMA_NAME ASC",
        )
        .fetch_all(&pool)
        .await?;
        pool.close().await;

        let mut list = Vec::with_capacity(rows.len());
        for row in rows {
            let name = extract_cell(&row, 0).unwrap_or_default();
            let table_count = extract_cell(&row, 1)
                .and_then(|v| v.parse::<i64>().ok())
                .unwrap_or(0);
            let size_bytes = extract_cell(&row, 2)
                .and_then(|v| v.parse::<i64>().ok())
                .unwrap_or(0);
            let is_system = matches!(
                name.as_str(),
                "information_schema" | "mysql" | "performance_schema" | "phpmyadmin" | "sys"
            );
            list.push(DatabaseSummary {
                name,
                table_count,
                size_bytes,
                is_system,
            });
        }
        list.sort_by(|a, b| a.is_system.cmp(&b.is_system).then(a.name.cmp(&b.name)));
        Ok(list)
    }

    pub async fn list_tables(&self, database: &str) -> Result<Vec<TableSummary>> {
        let pool = self.connect_pool(Some(database)).await?;
        let rows = sqlx::query(
            "SELECT TABLE_NAME, \
                    COALESCE(ENGINE, 'VIEW') AS engine, \
                    CAST(COALESCE(TABLE_ROWS, 0) AS SIGNED) AS row_estimate, \
                    CAST(COALESCE(DATA_LENGTH, 0) + COALESCE(INDEX_LENGTH, 0) AS SIGNED) AS size_bytes, \
                    COALESCE(TABLE_COLLATION, '') AS collation \
             FROM information_schema.TABLES \
             WHERE TABLE_SCHEMA = ? \
             ORDER BY TABLE_NAME ASC",
        )
        .bind(database)
        .fetch_all(&pool)
        .await?;
        pool.close().await;

        let mut tables = Vec::with_capacity(rows.len());
        for row in rows {
            tables.push(TableSummary {
                name: extract_cell(&row, 0).unwrap_or_default(),
                engine: extract_cell(&row, 1).unwrap_or_else(|| "InnoDB".to_string()),
                row_estimate: extract_cell(&row, 2)
                    .and_then(|v| v.parse::<i64>().ok())
                    .unwrap_or(0),
                size_bytes: extract_cell(&row, 3)
                    .and_then(|v| v.parse::<i64>().ok())
                    .unwrap_or(0),
                collation: extract_cell(&row, 4).unwrap_or_default(),
            });
        }
        Ok(tables)
    }

    pub async fn describe_table(&self, database: &str, table: &str) -> Result<Vec<ColumnMeta>> {
        let pool = self.connect_pool(Some(database)).await?;
        let rows = sqlx::query(
            "SELECT COLUMN_NAME, COLUMN_TYPE, IS_NULLABLE, COLUMN_KEY, COLUMN_DEFAULT, EXTRA \
             FROM information_schema.COLUMNS \
             WHERE TABLE_SCHEMA = ? AND TABLE_NAME = ? \
             ORDER BY ORDINAL_POSITION ASC",
        )
        .bind(database)
        .bind(table)
        .fetch_all(&pool)
        .await?;
        pool.close().await;

        let mut cols = Vec::with_capacity(rows.len());
        for row in rows {
            cols.push(ColumnMeta {
                name: extract_cell(&row, 0).unwrap_or_default(),
                data_type: extract_cell(&row, 1).unwrap_or_default(),
                nullable: extract_cell(&row, 2)
                    .is_some_and(|v| v.eq_ignore_ascii_case("YES")),
                key: extract_cell(&row, 3).unwrap_or_default(),
                default_value: extract_cell(&row, 4),
                extra: extract_cell(&row, 5).unwrap_or_default(),
            });
        }
        Ok(cols)
    }

    pub async fn browse_table(
        &self,
        database: &str,
        table: &str,
        page: u64,
        page_size: u64,
        search: Option<&str>,
        sort_by: Option<&str>,
        sort_dir: Option<&str>,
    ) -> Result<TableRowsPage> {
        let started = Instant::now();
        let safe_page = page.max(1);
        let safe_size = page_size.clamp(10, 200);
        let offset = (safe_page - 1) * safe_size;

        let db_ident = quote_ident(database)?;
        let tbl_ident = quote_ident(table)?;

        let pool = self.connect_pool(Some(database)).await?;
        let col_metas = self.describe_table(database, table).await?;
        let col_names: Vec<String> = col_metas.iter().map(|c| c.name.clone()).collect();

        let search_trimmed = search.unwrap_or("").trim();
        let (where_clause, like_val) = if !search_trimmed.is_empty() && !col_names.is_empty() {
            let conds: Vec<String> = col_names
                .iter()
                .filter_map(|c| quote_ident(c).ok())
                .map(|q| format!("CAST({q} AS CHAR) LIKE ?"))
                .collect();
            (
                format!(" WHERE {}", conds.join(" OR ")),
                Some(format!("%{search_trimmed}%")),
            )
        } else {
            (String::new(), None)
        };

        let order_clause = match sort_by.map(str::trim).filter(|s| !s.is_empty()) {
            Some(col) if col_names.iter().any(|c| c == col) => {
                let col_ident = quote_ident(col)?;
                let dir = if sort_dir.is_some_and(|d| d.eq_ignore_ascii_case("desc")) {
                    "DESC"
                } else {
                    "ASC"
                };
                format!(" ORDER BY {col_ident} {dir}")
            }
            _ => String::new(),
        };

        let count_sql = format!("SELECT COUNT(*) FROM {db_ident}.{tbl_ident}{where_clause}");
        let mut count_q = sqlx::query(&count_sql);
        if let Some(lv) = &like_val {
            for _ in &col_names {
                count_q = count_q.bind(lv);
            }
        }
        let count_row = count_q.fetch_one(&pool).await?;
        let total_rows = extract_cell(&count_row, 0)
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(0);

        let data_sql = format!(
            "SELECT * FROM {db_ident}.{tbl_ident}{where_clause}{order_clause} LIMIT {safe_size} OFFSET {offset}"
        );
        let mut data_q = sqlx::query(&data_sql);
        if let Some(lv) = &like_val {
            for _ in &col_names {
                data_q = data_q.bind(lv);
            }
        }
        let fetched = data_q.fetch_all(&pool).await?;
        pool.close().await;

        let columns: Vec<String> = if let Some(first) = fetched.first() {
            first
                .columns()
                .iter()
                .map(|c| c.name().to_string())
                .collect()
        } else {
            col_names
        };

        let mut rows = Vec::with_capacity(fetched.len());
        for row in fetched {
            let mut vals = Vec::with_capacity(row.len());
            for i in 0..row.len() {
                vals.push(extract_cell(&row, i));
            }
            rows.push(vals);
        }

        Ok(TableRowsPage {
            database: database.to_string(),
            table: table.to_string(),
            columns,
            rows,
            total_rows,
            page: safe_page,
            page_size: safe_size,
            duration_ms: started.elapsed().as_millis() as u64,
        })
    }

    pub async fn execute_sql(&self, database: Option<&str>, sql: &str) -> Result<SqlQueryResult> {
        let trimmed = sql.trim();
        if trimmed.is_empty() {
            return Err(anyhow!("Câu lệnh SQL đang trống."));
        }
        let started = Instant::now();
        let pool = self.connect_pool(database).await?;

        let first_word = trimmed
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_ascii_uppercase();
        let expects_rows = matches!(
            first_word.as_str(),
            "SELECT" | "SHOW" | "DESCRIBE" | "DESC" | "EXPLAIN" | "WITH"
        );

        let result = if expects_rows {
            let fetched = pool.fetch_all(trimmed).await?;
            let columns: Vec<String> = fetched
                .first()
                .map(|r| r.columns().iter().map(|c| c.name().to_string()).collect())
                .unwrap_or_default();
            let mut rows = Vec::with_capacity(fetched.len());
            for row in fetched {
                let mut vals = Vec::with_capacity(row.len());
                for i in 0..row.len() {
                    vals.push(extract_cell(&row, i));
                }
                rows.push(vals);
            }
            let count = rows.len() as u64;
            SqlQueryResult {
                columns,
                rows,
                rows_affected: count,
                duration_ms: started.elapsed().as_millis() as u64,
                is_result_set: true,
                message: format!("Trả về {count} dòng."),
            }
        } else {
            let done = pool.execute(trimmed).await?;
            let affected = done.rows_affected();
            SqlQueryResult {
                columns: Vec::new(),
                rows: Vec::new(),
                rows_affected: affected,
                duration_ms: started.elapsed().as_millis() as u64,
                is_result_set: false,
                message: format!("Thực thi thành công ({affected} dòng bị ảnh hưởng)."),
            }
        };

        pool.close().await;
        Ok(result)
    }

    pub async fn create_database(&self, name: &str) -> Result<()> {
        let safe = quote_ident(name)?;
        let sql = format!(
            "CREATE DATABASE {safe} CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci"
        );
        self.execute_sql(None, &sql).await?;
        (self.on_log)("mysql", LogLevel::Info, format!("Đã tạo database '{name}'"));
        Ok(())
    }

    pub async fn drop_database(&self, name: &str) -> Result<()> {
        let trimmed = name.trim();
        if is_system_database(trimmed) {
            return Err(anyhow!(
                "Không được phép xoá database hệ thống '{trimmed}'."
            ));
        }
        let safe = quote_ident(trimmed)?;
        let sql = format!("DROP DATABASE {safe}");
        self.execute_sql(None, &sql).await?;
        (self.on_log)(
            "mysql",
            LogLevel::Warn,
            format!("Đã xoá database '{trimmed}'"),
        );
        Ok(())
    }

    fn resolve_mysql_tool(&self, exe_name: &str) -> Result<PathBuf> {
        if let Some(xampp) = &self.xampp {
            if exe_name.eq_ignore_ascii_case("mysql.exe") {
                if let Some(p) = &xampp.mysql_exe {
                    if p.exists() {
                        return Ok(p.clone());
                    }
                }
            } else if exe_name.eq_ignore_ascii_case("mysqldump.exe") {
                if let Some(p) = &xampp.mysqldump_exe {
                    if p.exists() {
                        return Ok(p.clone());
                    }
                }
            }
            let direct = xampp.root.join("mysql").join("bin").join(exe_name);
            if direct.exists() {
                return Ok(direct);
            }
        }
        if let Some(path_var) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path_var) {
                let candidate = dir.join(exe_name);
                if candidate.is_file() {
                    return Ok(candidate);
                }
            }
        }
        let extra_roots = [
            self.runtime_dir.join("mysql").join("bin"),
            PathBuf::from(r"C:\Program Files"),
            PathBuf::from(r"C:\Program Files\MySQL"),
            PathBuf::from(r"C:\laragon\bin\mysql"),
            PathBuf::from(r"D:\laragon\bin\mysql"),
        ];
        for root in &extra_roots {
            let direct = root.join(exe_name);
            if direct.is_file() {
                return Ok(direct);
            }
            if let Ok(entries) = fs::read_dir(root) {
                for entry in entries.flatten() {
                    let dir = entry.path();
                    if !dir.is_dir() {
                        continue;
                    }
                    let name_lower = entry.file_name().to_string_lossy().to_ascii_lowercase();
                    if name_lower.contains("mariadb") || name_lower.contains("mysql") {
                        let cand = dir.join("bin").join(exe_name);
                        if cand.is_file() {
                            return Ok(cand);
                        }
                    }
                }
            }
        }
        Err(anyhow!(
            "Không tìm thấy {exe_name} trong XAMPP, MariaDB/MySQL, Laragon hoặc PATH hệ thống."
        ))
    }

    pub fn backup_database(&self, database: &str) -> Result<PathBuf> {
        let res = self.export_database_to_path(database, None)?;
        Ok(PathBuf::from(res.file_path))
    }

    pub fn export_database_to_path(
        &self,
        database: &str,
        dest_path: Option<&Path>,
    ) -> Result<SqlTransferResult> {
        let _ = quote_ident(database)?;
        if !is_tcp_open(self.port) {
            return Err(anyhow!(
                "MariaDB chưa chạy trên cổng {}. Hãy bật MariaDB trước khi export.",
                self.port
            ));
        }
        let started = Instant::now();
        let dump_exe = self.resolve_mysql_tool("mysqldump.exe")?;

        let file_path = match dest_path {
            Some(p) => {
                if let Some(parent) = p.parent() {
                    if !parent.as_os_str().is_empty() {
                        fs::create_dir_all(parent)?;
                    }
                }
                p.to_path_buf()
            }
            None => {
                let backup_dir = self.runtime_dir.join("backups");
                fs::create_dir_all(&backup_dir)?;
                let stamp = Utc::now().format("%Y%m%d_%H%M%S");
                backup_dir.join(format!("{database}_{stamp}.sql"))
            }
        };

        let out_file = fs::File::create(&file_path)
            .with_context(|| format!("Không thể tạo file xuất SQL: {}", file_path.display()))?;

        let mut cmd = Command::new(&dump_exe);
        cmd.arg("-h")
            .arg("127.0.0.1")
            .arg("-P")
            .arg(self.port.to_string())
            .arg("-u")
            .arg(&self.user);
        if !self.password.is_empty() {
            cmd.arg(format!("-p{}", self.password));
        }
        cmd.arg("--default-character-set=utf8mb4")
            .arg("--single-transaction")
            .arg("--add-drop-table")
            .arg("--routines")
            .arg("--triggers")
            .arg("--hex-blob")
            .arg(database)
            .stdin(Stdio::null())
            .stdout(Stdio::from(out_file))
            .stderr(Stdio::piped());
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let output = cmd.output().context("Chạy mysqldump thất bại")?;
        if !output.status.success() {
            let _ = fs::remove_file(&file_path);
            let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(anyhow!("Export SQL (mysqldump) lỗi: {err}"));
        }

        let bytes = fs::metadata(&file_path).map(|m| m.len()).unwrap_or(0);
        let duration_ms = started.elapsed().as_millis() as u64;
        (self.on_log)(
            "mysql",
            LogLevel::Info,
            format!(
                "Đã export database '{database}' -> {} ({bytes} bytes, {duration_ms}ms)",
                file_path.display()
            ),
        );
        Ok(SqlTransferResult {
            database: database.to_string(),
            file_path: file_path.to_string_lossy().to_string(),
            bytes,
            duration_ms,
        })
    }

    pub fn import_sql_file(&self, database: &str, sql_path: &Path) -> Result<SqlTransferResult> {
        let _ = quote_ident(database)?;
        if is_system_database(database.trim()) {
            return Err(anyhow!(
                "Không nên import trực tiếp vào database hệ thống '{database}'."
            ));
        }
        if !is_tcp_open(self.port) {
            return Err(anyhow!(
                "MariaDB chưa chạy trên cổng {}. Hãy bật MariaDB trước khi import.",
                self.port
            ));
        }
        if !sql_path.is_file() {
            return Err(anyhow!(
                "File SQL không tồn tại: {}",
                sql_path.display()
            ));
        }

        let started = Instant::now();
        let bytes = fs::metadata(sql_path).map(|m| m.len()).unwrap_or(0);
        let mysql_exe = self.resolve_mysql_tool("mysql.exe")?;
        let in_file = fs::File::open(sql_path)
            .with_context(|| format!("Không mở được file SQL: {}", sql_path.display()))?;

        let mut cmd = Command::new(&mysql_exe);
        cmd.arg("-h")
            .arg("127.0.0.1")
            .arg("-P")
            .arg(self.port.to_string())
            .arg("-u")
            .arg(&self.user);
        if !self.password.is_empty() {
            cmd.arg(format!("-p{}", self.password));
        }
        cmd.arg("--default-character-set=utf8mb4")
            .arg(database)
            .stdin(Stdio::from(in_file))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let output = cmd.output().context("Chạy mysql.exe import thất bại")?;
        if !output.status.success() {
            let err_raw = String::from_utf8_lossy(&output.stderr).trim().to_string();
            let err_short = if err_raw.chars().count() > 600 {
                let s: String = err_raw.chars().take(600).collect();
                format!("{s}...")
            } else {
                err_raw
            };
            return Err(anyhow!("Import SQL lỗi: {err_short}"));
        }

        let duration_ms = started.elapsed().as_millis() as u64;
        (self.on_log)(
            "mysql",
            LogLevel::Info,
            format!(
                "Đã import {} ({bytes} bytes) vào database '{database}' ({duration_ms}ms)",
                sql_path.display()
            ),
        );
        Ok(SqlTransferResult {
            database: database.to_string(),
            file_path: sql_path.to_string_lossy().to_string(),
            bytes,
            duration_ms,
        })
    }

    pub async fn get_schema_graph(&self, database: &str) -> Result<DatabaseSchemaGraph> {
        use std::collections::{BTreeMap, HashMap, HashSet};

        let pool = self.connect_pool(Some(database)).await?;

        let table_rows = sqlx::query(
            "SELECT TABLE_NAME, \
                    COALESCE(ENGINE, 'VIEW') AS engine, \
                    CAST(COALESCE(TABLE_ROWS, 0) AS SIGNED) AS row_estimate, \
                    CAST(COALESCE(DATA_LENGTH, 0) + COALESCE(INDEX_LENGTH, 0) AS SIGNED) AS size_bytes \
             FROM information_schema.TABLES \
             WHERE TABLE_SCHEMA = ? \
             ORDER BY TABLE_NAME ASC",
        )
        .bind(database)
        .fetch_all(&pool)
        .await?;

        let col_rows = sqlx::query(
            "SELECT TABLE_NAME, COLUMN_NAME, COLUMN_TYPE, COLUMN_KEY, IS_NULLABLE \
             FROM information_schema.COLUMNS \
             WHERE TABLE_SCHEMA = ? \
             ORDER BY TABLE_NAME ASC, ORDINAL_POSITION ASC",
        )
        .bind(database)
        .fetch_all(&pool)
        .await?;

        let fk_rows = sqlx::query(
            "SELECT TABLE_NAME, COLUMN_NAME, REFERENCED_TABLE_NAME, REFERENCED_COLUMN_NAME \
             FROM information_schema.KEY_COLUMN_USAGE \
             WHERE TABLE_SCHEMA = ? AND REFERENCED_TABLE_NAME IS NOT NULL",
        )
        .bind(database)
        .fetch_all(&pool)
        .await?;

        pool.close().await;

        let mut table_map: BTreeMap<String, SchemaTableNode> = BTreeMap::new();
        let mut table_lookup_lower: HashMap<String, String> = HashMap::new();

        for r in table_rows {
            let name = extract_cell(&r, 0).unwrap_or_default();
            if name.is_empty() {
                continue;
            }
            table_lookup_lower.insert(name.to_ascii_lowercase(), name.clone());
            table_map.insert(
                name.clone(),
                SchemaTableNode {
                    name,
                    engine: extract_cell(&r, 1).unwrap_or_else(|| "InnoDB".to_string()),
                    row_estimate: extract_cell(&r, 2)
                        .and_then(|v| v.parse::<i64>().ok())
                        .unwrap_or(0),
                    size_bytes: extract_cell(&r, 3)
                        .and_then(|v| v.parse::<i64>().ok())
                        .unwrap_or(0),
                    columns: Vec::new(),
                },
            );
        }

        let mut fk_pairs: HashSet<(String, String)> = HashSet::new();
        let mut edges: Vec<SchemaRelationEdge> = Vec::new();

        for r in fk_rows {
            let from_table = extract_cell(&r, 0).unwrap_or_default();
            let from_column = extract_cell(&r, 1).unwrap_or_default();
            let to_table = extract_cell(&r, 2).unwrap_or_default();
            let to_column = extract_cell(&r, 3).unwrap_or_else(|| "id".to_string());
            if from_table.is_empty() || to_table.is_empty() || !table_map.contains_key(&to_table) {
                continue;
            }
            if fk_pairs.insert((from_table.clone(), from_column.clone())) {
                edges.push(SchemaRelationEdge {
                    id: format!("fk:{from_table}.{from_column}->{to_table}.{to_column}"),
                    from_table,
                    from_column,
                    to_table,
                    to_column,
                    kind: SchemaEdgeKind::ForeignKey,
                });
            }
        }

        for r in col_rows {
            let tbl = extract_cell(&r, 0).unwrap_or_default();
            let col_name = extract_cell(&r, 1).unwrap_or_default();
            let data_type = extract_cell(&r, 2).unwrap_or_default();
            let col_key = extract_cell(&r, 3).unwrap_or_default();
            let nullable = extract_cell(&r, 4).is_some_and(|v| v.eq_ignore_ascii_case("YES"));

            let mut is_foreign = fk_pairs.contains(&(tbl.clone(), col_name.clone()));

            if !is_foreign && col_name.ends_with("_id") && col_name.len() > 3 {
                let stem = &col_name[..col_name.len() - 3];
                if let Some(target_tbl) = infer_target_table(stem, &table_lookup_lower) {
                    if target_tbl != tbl && fk_pairs.insert((tbl.clone(), col_name.clone())) {
                        is_foreign = true;
                        edges.push(SchemaRelationEdge {
                            id: format!("inf:{tbl}.{col_name}->{target_tbl}.id"),
                            from_table: tbl.clone(),
                            from_column: col_name.clone(),
                            to_table: target_tbl,
                            to_column: "id".to_string(),
                            kind: SchemaEdgeKind::Inferred,
                        });
                    }
                }
            }

            if let Some(node) = table_map.get_mut(&tbl) {
                node.columns.push(SchemaColumnNode {
                    name: col_name,
                    data_type,
                    is_primary: col_key.eq_ignore_ascii_case("PRI"),
                    is_foreign,
                    nullable,
                });
            }
        }

        Ok(DatabaseSchemaGraph {
            database: database.to_string(),
            tables: table_map.into_values().collect(),
            edges,
        })
    }
}

fn infer_target_table(
    stem: &str,
    lookup: &std::collections::HashMap<String, String>,
) -> Option<String> {
    let base = stem.to_ascii_lowercase();
    let mut candidates = vec![base.clone(), format!("{base}s"), format!("{base}es")];
    if let Some(prefix) = base.strip_suffix('y') {
        candidates.push(format!("{prefix}ies"));
    }
    if let Some((_, last_seg)) = base.rsplit_once('_') {
        candidates.push(last_seg.to_string());
        candidates.push(format!("{last_seg}s"));
        if let Some(prefix) = last_seg.strip_suffix('y') {
            candidates.push(format!("{prefix}ies"));
        }
    }
    for cand in candidates {
        if let Some(actual) = lookup.get(&cand) {
            return Some(actual.clone());
        }
    }
    None
}

impl Drop for MysqlGuardian {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

fn is_system_database(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "information_schema" | "mysql" | "performance_schema" | "phpmyadmin" | "sys"
    )
}

fn count_user_databases_in_dir(data_dir: &Path) -> Option<usize> {
    let entries = fs::read_dir(data_dir).ok()?;
    let mut count = 0usize;
    for entry in entries.flatten() {
        if entry.path().is_dir() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !is_system_database(&name) {
                count += 1;
            }
        }
    }
    Some(count)
}

fn quote_ident(name: &str) -> Result<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 128 || trimmed.contains('`') || trimmed.contains('\0')
    {
        return Err(anyhow!("Tên định danh SQL không hợp lệ: '{name}'"));
    }
    Ok(format!("`{trimmed}`"))
}

fn extract_cell(row: &MySqlRow, idx: usize) -> Option<String> {
    let raw = row.try_get_raw(idx).ok()?;
    if raw.is_null() {
        return None;
    }

    let type_name = row.column(idx).type_info().name();
    match type_name {
        "BOOLEAN" => row
            .try_get::<bool, _>(idx)
            .ok()
            .map(|v| v.to_string()),
        "TINYINT" => row
            .try_get::<i8, _>(idx)
            .ok()
            .map(|v| v.to_string()),
        "SMALLINT" => row
            .try_get::<i16, _>(idx)
            .ok()
            .map(|v| v.to_string()),
        "INT" | "MEDIUMINT" => row
            .try_get::<i32, _>(idx)
            .ok()
            .map(|v| v.to_string()),
        "BIGINT" => row
            .try_get::<i64, _>(idx)
            .ok()
            .map(|v| v.to_string()),
        "TINYINT UNSIGNED" => row
            .try_get::<u8, _>(idx)
            .ok()
            .map(|v| v.to_string()),
        "SMALLINT UNSIGNED" => row
            .try_get::<u16, _>(idx)
            .ok()
            .map(|v| v.to_string()),
        "INT UNSIGNED" | "MEDIUMINT UNSIGNED" => row
            .try_get::<u32, _>(idx)
            .ok()
            .map(|v| v.to_string()),
        "BIGINT UNSIGNED" => row
            .try_get::<u64, _>(idx)
            .ok()
            .map(|v| v.to_string()),
        "FLOAT" => row
            .try_get::<f32, _>(idx)
            .ok()
            .map(|v| v.to_string()),
        "DOUBLE" => row
            .try_get::<f64, _>(idx)
            .ok()
            .map(|v| v.to_string()),
        "DATETIME" | "TIMESTAMP" => row
            .try_get::<NaiveDateTime, _>(idx)
            .ok()
            .map(|v| v.format("%Y-%m-%d %H:%M:%S").to_string())
            .or_else(|| row.try_get::<String, _>(idx).ok()),
        "DATE" => row
            .try_get::<NaiveDate, _>(idx)
            .ok()
            .map(|v| v.format("%Y-%m-%d").to_string())
            .or_else(|| row.try_get::<String, _>(idx).ok()),
        "TIME" => row
            .try_get::<NaiveTime, _>(idx)
            .ok()
            .map(|v| v.format("%H:%M:%S").to_string())
            .or_else(|| row.try_get::<String, _>(idx).ok()),
        "VARCHAR" | "CHAR" | "TEXT" | "TINYTEXT" | "MEDIUMTEXT" | "LONGTEXT" | "ENUM" | "SET"
        | "JSON" => row.try_get::<String, _>(idx).ok(),
        _ => {
            if let Ok(s) = row.try_get::<String, _>(idx) {
                return Some(s);
            }
            if let Ok(bytes) = row.try_get::<Vec<u8>, _>(idx) {
                return Some(match String::from_utf8(bytes) {
                    Ok(s) => s,
                    Err(e) => {
                        let b = e.into_bytes();
                        format!("<BLOB {} bytes>", b.len())
                    }
                });
            }
            row.try_get::<&[u8], _>(idx)
                .ok()
                .map(|b| String::from_utf8_lossy(b).to_string())
        }
    }
}

pub fn is_tcp_open(port: u16) -> bool {
    let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port);
    TcpStream::connect_timeout(&addr, Duration::from_millis(120)).is_ok()
}

pub fn find_external_mysqld_pid() -> Option<u32> {
    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);
    for (pid, proc_) in sys.processes() {
        let name = proc_.name().to_string_lossy().to_ascii_lowercase();
        if name == "mysqld.exe" || name == "mariadbd.exe" {
            return Some(pid.as_u32());
        }
    }
    None
}

fn to_forward_slash(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

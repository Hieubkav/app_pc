use crate::fastcgi::execute_fastcgi;
use crate::php_pool::PhpPoolManager;
use crate::types::{FrameworkKind, HttpTrace, LogLevel, PhpVersion, SiteEntry};
use anyhow::{Context, Result};
use bytes::Bytes;
use chrono::Utc;
use http::{HeaderName, HeaderValue, Request, Response, StatusCode};
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use hyper_util::server::conn::auto::Builder as ConnBuilder;
use parking_lot::RwLock;
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use uuid::Uuid;

pub type TraceCallback = Arc<dyn Fn(HttpTrace) + Send + Sync>;
pub type LogCallback = Arc<dyn Fn(&str, LogLevel, String) + Send + Sync>;

pub struct ProxyHandle {
    pub port: u16,
    alive: Arc<AtomicBool>,
    shutdown_tx: Option<oneshot::Sender<()>>,
}

impl ProxyHandle {
    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Relaxed)
    }

    pub fn stop(mut self) {
        self.alive.store(false, Ordering::Relaxed);
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

pub struct ProxyContext {
    pub port: u16,
    pub sites: Arc<RwLock<Vec<SiteEntry>>>,
    pub php_pools: Arc<PhpPoolManager>,
    pub total_requests: Arc<AtomicU64>,
    pub active_requests: Arc<AtomicU64>,
    pub on_trace: TraceCallback,
    pub on_log: LogCallback,
}

pub async fn start_http_proxy(
    port: u16,
    sites: Arc<RwLock<Vec<SiteEntry>>>,
    php_pools: Arc<PhpPoolManager>,
    total_requests: Arc<AtomicU64>,
    active_requests: Arc<AtomicU64>,
    on_trace: TraceCallback,
    on_log: LogCallback,
) -> Result<ProxyHandle> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| format!("Không mở được cổng HTTP {port} (có thể đang bị ứng dụng khác chiếm)"))?;

    let (shutdown_tx, mut shutdown_rx) = oneshot::channel::<()>();
    let alive = Arc::new(AtomicBool::new(true));
    let loop_alive = Arc::clone(&alive);
    let ctx = Arc::new(ProxyContext {
        port,
        sites,
        php_pools,
        total_requests,
        active_requests,
        on_trace,
        on_log: on_log.clone(),
    });

    (on_log)(
        "proxy",
        LogLevel::Info,
        format!("Bird HTTP Proxy đã lắng nghe tại http://127.0.0.1:{port}"),
    );

    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = &mut shutdown_rx => {
                    (ctx.on_log)("proxy", LogLevel::Info, format!("Đã dừng Bird HTTP Proxy trên cổng {port}"));
                    break;
                }
                accept_res = listener.accept() => {
                    match accept_res {
                        Ok((stream, peer_addr)) => {
                            let io = TokioIo::new(stream);
                            let req_ctx = Arc::clone(&ctx);
                            tokio::spawn(async move {
                                let svc = service_fn(move |req: Request<Incoming>| {
                                    let inner_ctx = Arc::clone(&req_ctx);
                                    async move {
                                        Ok::<_, std::convert::Infallible>(handle_request(inner_ctx, req, peer_addr).await)
                                    }
                                });
                                let builder = ConnBuilder::new(hyper_util::rt::TokioExecutor::new());
                                let _ = builder.serve_connection(io, svc).await;
                            });
                        }
                        Err(err) => {
                            (ctx.on_log)("proxy", LogLevel::Warn, format!("Lỗi accept kết nối HTTP: {err}"));
                        }
                    }
                }
            }
        }
        loop_alive.store(false, Ordering::Relaxed);
    });

    Ok(ProxyHandle {
        port,
        alive,
        shutdown_tx: Some(shutdown_tx),
    })
}

async fn handle_request(
    ctx: Arc<ProxyContext>,
    req: Request<Incoming>,
    peer_addr: SocketAddr,
) -> Response<Full<Bytes>> {
    let started = Instant::now();
    ctx.total_requests.fetch_add(1, Ordering::Relaxed);
    ctx.active_requests.fetch_add(1, Ordering::Relaxed);

    let method = req.method().as_str().to_string();
    let raw_uri = req.uri().to_string();
    let raw_path = req.uri().path().to_string();
    let query_string = req.uri().query().unwrap_or("").to_string();
    let host_header = req
        .headers()
        .get(http::header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("127.0.0.1")
        .to_string();
    let clean_host = host_header
        .split(':')
        .next()
        .unwrap_or("127.0.0.1")
        .to_ascii_lowercase();

    let (site_opt, effective_path, base_prefix) = resolve_site(&ctx.sites.read(), &clean_host, &raw_path);

    let result = match site_opt {
        None => {
            if raw_path == "/phpmyadmin" {
                Ok((
                    StatusCode::FOUND,
                    vec![("Location".to_string(), "/phpmyadmin/".to_string())],
                    Vec::new(),
                    None,
                    true,
                    "phpmyadmin".to_string(),
                ))
            } else if raw_path == "/" || raw_path == "/_bird/health" {
                let html = render_bird_landing(&ctx.sites.read(), ctx.port);
                Ok((
                    StatusCode::OK,
                    vec![("Content-Type".to_string(), "text/html; charset=utf-8".to_string())],
                    html.into_bytes(),
                    None,
                    true,
                    "bird-router".to_string(),
                ))
            } else {
                let msg = format!(
                    "Bird Proxy: Không tìm thấy site khớp với Host '{clean_host}' và path '{raw_path}'."
                );
                Ok((
                    StatusCode::NOT_FOUND,
                    vec![("Content-Type".to_string(), "text/plain; charset=utf-8".to_string())],
                    msg.into_bytes(),
                    None,
                    true,
                    "unmatched".to_string(),
                ))
            }
        }
        Some(site) => {
            if !site.enabled {
                let msg = format!("Site '{}' hiện đang bị tắt trong Bird.", site.domain);
                Ok((
                    StatusCode::SERVICE_UNAVAILABLE,
                    vec![("Content-Type".to_string(), "text/plain; charset=utf-8".to_string())],
                    msg.into_bytes(),
                    Some(site.php_version),
                    true,
                    site.name.clone(),
                ))
            } else {
                serve_site_request(
                    &ctx,
                    &site,
                    req,
                    peer_addr,
                    &host_header,
                    &effective_path,
                    &query_string,
                    &base_prefix,
                )
                .await
            }
        }
    };

    ctx.active_requests.fetch_sub(1, Ordering::Relaxed);
    let duration_ms = started.elapsed().as_millis() as u64;

    match result {
        Ok((status, headers, body, php_ver, is_static, site_name)) => {
            let bytes_len = body.len();
            (ctx.on_trace)(HttpTrace {
                id: Uuid::new_v4().to_string(),
                timestamp: Utc::now(),
                method,
                host: host_header,
                site_name,
                path: raw_uri,
                status: status.as_u16(),
                duration_ms,
                bytes: bytes_len,
                php_version: php_ver,
                is_static,
                error: None,
            });
            build_http_response(status, headers, body)
        }
        Err(err) => {
            let err_text = format!("Bird 502 Bad Gateway:\n{err:#}");
            (ctx.on_log)("proxy", LogLevel::Error, format!("{clean_host}{raw_path} -> {err:#}"));
            (ctx.on_trace)(HttpTrace {
                id: Uuid::new_v4().to_string(),
                timestamp: Utc::now(),
                method,
                host: host_header,
                site_name: clean_host,
                path: raw_uri,
                status: 502,
                duration_ms,
                bytes: err_text.len(),
                php_version: None,
                is_static: false,
                error: Some(format!("{err:#}")),
            });
            build_http_response(
                StatusCode::BAD_GATEWAY,
                vec![("Content-Type".to_string(), "text/plain; charset=utf-8".to_string())],
                err_text.into_bytes(),
            )
        }
    }
}

fn resolve_site(
    sites: &[SiteEntry],
    host: &str,
    raw_path: &str,
) -> (Option<SiteEntry>, String, String) {
    if let Some(site) = sites.iter().find(|s| s.domain.eq_ignore_ascii_case(host)) {
        return (Some(site.clone()), raw_path.to_string(), String::new());
    }

    if let Some(rest) = raw_path.strip_prefix("/_site/") {
        let mut parts = rest.splitn(2, '/');
        let target_domain = parts.next().unwrap_or("");
        let sub_path = match parts.next() {
            Some(tail) => format!("/{tail}"),
            None => "/".to_string(),
        };
        if let Some(site) = sites.iter().find(|s| {
            s.domain.eq_ignore_ascii_case(target_domain)
                || s.name.eq_ignore_ascii_case(target_domain)
        }) {
            return (
                Some(site.clone()),
                sub_path,
                format!("/_site/{target_domain}"),
            );
        }
    }

    if raw_path == "/phpmyadmin" {
        return (None, raw_path.to_string(), String::new());
    }

    if raw_path.starts_with("/phpmyadmin/") {
        if let Some(pma) = sites
            .iter()
            .find(|s| s.framework == FrameworkKind::PhpMyAdmin)
        {
            let sub = raw_path
                .strip_prefix("/phpmyadmin")
                .map(|s| if s.is_empty() { "/" } else { s })
                .unwrap_or("/");
            return (Some(pma.clone()), sub.to_string(), "/phpmyadmin".to_string());
        }
    }

    (None, raw_path.to_string(), String::new())
}

#[allow(clippy::too_many_arguments)]
async fn serve_site_request(
    ctx: &ProxyContext,
    site: &SiteEntry,
    req: Request<Incoming>,
    peer_addr: SocketAddr,
    host_header: &str,
    effective_path: &str,
    query_string: &str,
    base_prefix: &str,
) -> Result<(
    StatusCode,
    Vec<(String, String)>,
    Vec<u8>,
    Option<PhpVersion>,
    bool,
    String,
)> {
    let doc_root = &site.document_root;
    let rel_path = sanitize_relative_path(effective_path);
    let candidate = doc_root.join(&rel_path);

    if site.framework == FrameworkKind::PhpMyAdmin
        && effective_path.ends_with("/cross_framing_protection.js")
    {
        let js = br#"(function(){
var s=document.getElementById('cfs-style');
if(s&&s.parentNode){s.parentNode.removeChild(s);}
if(window.parent&&window.parent!==window){
var lastSig='';
function emitNav(){
try{
var u=new URL(window.location.href);
var p=u.searchParams;
var db=p.get('db')||'';
var table=p.get('table')||'';
var route=p.get('route')||'';
if(!db&&window.CommonParams&&typeof window.CommonParams.get==='function'){
var cpRoute=route||'';
if(cpRoute&&cpRoute!=='/'&&cpRoute.indexOf('/server')!==0&&cpRoute!=='/export'&&cpRoute!=='/import'){
db=window.CommonParams.get('db')||'';
table=window.CommonParams.get('table')||'';
}
}
var sig=u.href+'|'+db+'|'+table+'|'+route;
if(sig!==lastSig){
lastSig=sig;
window.parent.postMessage({type:'bird-pma-nav',url:u.href,db:db||null,table:table||null,route:route||null},'*');
}
}catch(_e){}
}
var origPush=history.pushState;
if(origPush){history.pushState=function(){var r=origPush.apply(this,arguments);emitNav();return r;};}
var origReplace=history.replaceState;
if(origReplace){history.replaceState=function(){var r=origReplace.apply(this,arguments);emitNav();return r;};}
window.addEventListener('popstate',emitNav);
window.addEventListener('hashchange',emitNav);
document.addEventListener('DOMContentLoaded',emitNav);
emitNav();
setInterval(emitNav,500);
}
})();"#;
        return Ok((
            StatusCode::OK,
            vec![
                (
                    "Content-Type".to_string(),
                    "application/javascript; charset=utf-8".to_string(),
                ),
                ("Cache-Control".to_string(), "no-store".to_string()),
                ("X-Served-By".to_string(), "Bird-PMA-Frame".to_string()),
            ],
            js.to_vec(),
            None,
            true,
            site.name.clone(),
        ));
    }

    if candidate.is_file() && !is_php_file(&candidate) {
        let content = tokio::fs::read(&candidate)
            .await
            .with_context(|| format!("Không đọc được file tĩnh {}", candidate.display()))?;
        let mime = mime_guess::from_path(&candidate)
            .first_or_octet_stream()
            .to_string();
        return Ok((
            StatusCode::OK,
            vec![
                ("Content-Type".to_string(), mime),
                ("X-Served-By".to_string(), "Bird-Static".to_string()),
            ],
            content,
            None,
            true,
            site.name.clone(),
        ));
    }

    let (script_file, script_name) = resolve_php_script(doc_root, &rel_path, effective_path)?;

    let (parts, incoming_body) = req.into_parts();
    let body_bytes = incoming_body
        .collect()
        .await
        .map_err(|e| anyhow::anyhow!("Lỗi đọc HTTP request body: {e}"))?
        .to_bytes();

    let mut params = BTreeMap::new();
    params.insert("GATEWAY_INTERFACE".to_string(), "CGI/1.1".to_string());
    params.insert("SERVER_SOFTWARE".to_string(), "Bird-Rust/0.1".to_string());
    params.insert("SERVER_PROTOCOL".to_string(), "HTTP/1.1".to_string());
    params.insert("REQUEST_METHOD".to_string(), parts.method.as_str().to_string());
    params.insert("QUERY_STRING".to_string(), query_string.to_string());

    let request_uri = if query_string.is_empty() {
        format!("{base_prefix}{effective_path}")
    } else {
        format!("{base_prefix}{effective_path}?{query_string}")
    };
    params.insert("REQUEST_URI".to_string(), request_uri);
    params.insert(
        "DOCUMENT_ROOT".to_string(),
        normalize_php_path(doc_root),
    );
    params.insert(
        "SCRIPT_FILENAME".to_string(),
        normalize_php_path(&script_file),
    );
    params.insert("SCRIPT_NAME".to_string(), format!("{base_prefix}{script_name}"));
    params.insert("PHP_SELF".to_string(), format!("{base_prefix}{script_name}"));
    params.insert("REDIRECT_STATUS".to_string(), "200".to_string());

    let server_name = host_header.split(':').next().unwrap_or(&site.domain);
    params.insert("SERVER_NAME".to_string(), server_name.to_string());
    params.insert("SERVER_PORT".to_string(), ctx.port.to_string());
    params.insert("SERVER_ADDR".to_string(), "127.0.0.1".to_string());
    params.insert("REMOTE_ADDR".to_string(), peer_addr.ip().to_string());
    params.insert("REMOTE_PORT".to_string(), peer_addr.port().to_string());

    if !body_bytes.is_empty() {
        params.insert("CONTENT_LENGTH".to_string(), body_bytes.len().to_string());
    }
    if let Some(ct) = parts.headers.get(http::header::CONTENT_TYPE) {
        if let Ok(s) = ct.to_str() {
            params.insert("CONTENT_TYPE".to_string(), s.to_string());
        }
    }

    for (name, value) in &parts.headers {
        let Ok(val_str) = value.to_str() else { continue };
        let key = format!(
            "HTTP_{}",
            name.as_str().to_ascii_uppercase().replace('-', "_")
        );
        let sep = if key == "HTTP_COOKIE" { "; " } else { ", " };
        params
            .entry(key)
            .and_modify(|existing| {
                existing.push_str(sep);
                existing.push_str(val_str);
            })
            .or_insert_with(|| val_str.to_string());
    }

    let is_cross_site_embed = site.framework == FrameworkKind::PhpMyAdmin
        && (parts
            .headers
            .get("sec-fetch-site")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.eq_ignore_ascii_case("cross-site"))
            || parts
                .headers
                .get("sec-fetch-dest")
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| v.eq_ignore_ascii_case("iframe")));

    let worker_addr = ctx.php_pools.acquire_worker(site.php_version)?;
    let fcgi_res = execute_fastcgi(
        worker_addr,
        &params,
        &body_bytes,
        Duration::from_secs(60),
    )
    .await?;

    if !fcgi_res.stderr.is_empty() {
        (ctx.on_log)(
            &format!("php-{}", site.php_version),
            LogLevel::Warn,
            format!("[{}] {}", site.domain, fcgi_res.stderr),
        );
    }

    let mut headers = fcgi_res.headers;
    if site.framework == FrameworkKind::PhpMyAdmin {
        headers.retain(|(k, _)| !k.eq_ignore_ascii_case("x-frame-options"));
        if is_cross_site_embed {
            for (k, v) in &mut headers {
                if k.eq_ignore_ascii_case("set-cookie") {
                    *v = relax_cookie_for_local_iframe(v);
                }
            }
        }
    }
    headers.push((
        "X-Powered-By-Bird".to_string(),
        format!("Bird-Rust/0.1 PHP/{}", site.php_version),
    ));

    let status = StatusCode::from_u16(fcgi_res.status).unwrap_or(StatusCode::OK);
    Ok((
        status,
        headers,
        fcgi_res.body,
        Some(site.php_version),
        false,
        site.name.clone(),
    ))
}

fn resolve_php_script(
    doc_root: &Path,
    rel_path: &Path,
    effective_path: &str,
) -> Result<(PathBuf, String)> {
    let direct = doc_root.join(rel_path);
    if direct.is_file() && is_php_file(&direct) {
        let name = if effective_path.starts_with('/') {
            effective_path.to_string()
        } else {
            format!("/{effective_path}")
        };
        return Ok((direct, name));
    }

    if direct.is_dir() {
        let dir_index = direct.join("index.php");
        if dir_index.is_file() {
            let trimmed = effective_path.trim_end_matches('/');
            let name = if trimmed.is_empty() {
                "/index.php".to_string()
            } else {
                format!("{trimmed}/index.php")
            };
            return Ok((dir_index, name));
        }
    }

    let root_index = doc_root.join("index.php");
    if root_index.is_file() {
        return Ok((root_index, "/index.php".to_string()));
    }

    anyhow::bail!(
        "Không tìm thấy index.php trong document root {}",
        doc_root.display()
    )
}

fn sanitize_relative_path(url_path: &str) -> PathBuf {
    let trimmed = url_path.trim_start_matches('/');
    let mut out = PathBuf::new();
    for comp in Path::new(trimmed).components() {
        if let Component::Normal(seg) = comp {
            out.push(seg);
        }
    }
    out
}

fn is_php_file(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("php"))
}

fn relax_cookie_for_local_iframe(cookie: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut has_secure = false;
    let mut has_samesite = false;
    for raw in cookie.split(';') {
        let trimmed = raw.trim();
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("samesite=") {
            parts.push("SameSite=None".to_string());
            has_samesite = true;
        } else {
            if lower == "secure" {
                has_secure = true;
            }
            parts.push(trimmed.to_string());
        }
    }
    if !has_samesite {
        parts.push("SameSite=None".to_string());
    }
    if !has_secure {
        parts.push("Secure".to_string());
    }
    parts.join("; ")
}

fn normalize_php_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn build_http_response(
    status: StatusCode,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
) -> Response<Full<Bytes>> {
    let mut builder = Response::builder().status(status);
    for (k, v) in headers {
        if k.eq_ignore_ascii_case("transfer-encoding") || k.eq_ignore_ascii_case("content-length") {
            continue;
        }
        if let (Ok(hn), Ok(hv)) = (
            HeaderName::from_bytes(k.as_bytes()),
            HeaderValue::from_str(&v),
        ) {
            builder = builder.header(hn, hv);
        }
    }
    builder
        .body(Full::new(Bytes::from(body)))
        .unwrap_or_else(|_| Response::new(Full::new(Bytes::from_static(b"Internal Server Error"))))
}

fn render_bird_landing(sites: &[SiteEntry], port: u16) -> String {
    let mut items = String::new();
    for s in sites {
        let host_url = if port == 80 {
            format!("http://{}", s.domain)
        } else {
            format!("http://{}:{port}", s.domain)
        };
        let fallback_url = format!("http://127.0.0.1:{port}/_site/{}/", s.domain);
        items.push_str(&format!(
            "<tr><td><strong>{}</strong></td><td><a href=\"{host_url}\">{host_url}</a></td><td><a href=\"{fallback_url}\">Direct</a></td><td>PHP {}</td></tr>",
            s.name, s.php_version
        ));
    }
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>Bird Local Router</title>\
        <style>body{{font-family:Segoe UI,system-ui,sans-serif;background:#0b1018;color:#e5edf7;padding:32px;max-width:960px;margin:auto}}\
        table{{width:100%;border-collapse:collapse;margin-top:16px}}th,td{{padding:10px 12px;border-bottom:1px solid #1f2b3d;text-align:left}}\
        a{{color:#38bdf8;text-decoration:none}}a:hover{{text-decoration:underline}}</style></head>\
        <body><h1>Bird Rust Router (Port {port})</h1><p>Đang phục vụ {} sites trực tiếp qua Rust FastCGI.</p>\
        <table><thead><tr><th>Site</th><th>Domain</th><th>No-Hosts URL</th><th>PHP</th></tr></thead><tbody>{items}</tbody></table></body></html>",
        sites.len()
    )
}

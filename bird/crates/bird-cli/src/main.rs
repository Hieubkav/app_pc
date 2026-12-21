use anyhow::Result;
use bird_core::{BirdEngine, PhpVersion};
use std::env;

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("status");

    let engine = BirdEngine::init();

    match cmd {
        "status" => {
            let snap = engine.snapshot();
            println!("=== BIRD STATUS ===");
            println!(
                "Proxy: {} (port {}, coexistence={})",
                if snap.proxy.running { "RUNNING" } else { "STOPPED" },
                snap.proxy.port,
                snap.proxy.coexistence_mode
            );
            println!(
                "MariaDB: {:?} (port {}, version={:?}, dbs={})",
                snap.mysql.mode, snap.mysql.port, snap.mysql.version, snap.mysql.database_count
            );
            println!("PHP Versions:");
            for p in &snap.php_pools {
                println!(
                    "  PHP {} -> installed={}, full='{}', workers={}/{}",
                    p.version, p.installed, p.full_version, p.running_workers, p.target_workers
                );
            }
            println!("Sites ({}):", snap.sites.len());
            for s in &snap.sites {
                println!(
                    "  [PHP {}] {} ({:?}) -> {}",
                    s.php_version,
                    s.domain,
                    s.framework,
                    s.root_path.display()
                );
            }
        }
        "self-test" => {
            println!("1. Starting HTTP proxy on safe test port 18080...");
            let snap = engine.start_proxy(Some(18080)).await?;
            println!("   Proxy running on port {}", snap.proxy.port);

            println!("2. Warming all installed PHP versions (8.1..8.5)...");
            for ver in PhpVersion::ALL {
                match engine.warm_php(ver) {
                    Ok(_) => println!("   PHP {ver}: READY"),
                    Err(e) => println!("   PHP {ver}: SKIP ({e})"),
                }
            }

            println!("3. Starting MariaDB via InnoDB Guard (XAMPP data dir)...");
            let snap_db = engine.start_mysql()?;
            println!(
                "   MariaDB mode={:?}, pid={:?}, msg={}",
                snap_db.mysql.mode, snap_db.mysql.pid, snap_db.mysql.message
            );

            let dbs = engine.db_list_databases().await?;
            println!("   Connected via sqlx! Found {} databases:", dbs.len());
            for db in dbs.iter().filter(|d| !d.is_system) {
                println!(
                    "     - {} ({} tables, {} KB)",
                    db.name,
                    db.table_count,
                    db.size_bytes / 1024
                );
            }

            println!("4. Graceful shutdown (InnoDB flush + PHP workers stop)...");
            let end_snap = engine.stop_all();
            println!(
                "   Final state: proxy_running={}, mysql_mode={:?}",
                end_snap.proxy.running, end_snap.mysql.mode
            );
        }
        "serve" => {
            let port = args.get(1).and_then(|s| s.parse::<u16>().ok());
            engine.spawn_telemetry_loop();
            let snap = engine.start_proxy(port).await?;
            let _ = engine.start_mysql();
            println!(
                "Bird serving on http://127.0.0.1:{} (Ctrl+C to stop cleanly)",
                snap.proxy.port
            );
            tokio::signal::ctrl_c().await?;
            engine.stop_all();
        }
        "use" => {
            let ver_str = args
                .get(1)
                .ok_or_else(|| anyhow::anyhow!("Thiếu phiên bản PHP. Ví dụ: bird-cli use 8.4"))?;
            let ver = PhpVersion::from_str_loose(ver_str)
                .ok_or_else(|| anyhow::anyhow!("Phiên bản PHP không hợp lệ: {ver_str}"))?;
            let snap = engine.set_global_php(ver)?;
            println!(
                "Current Global PHP (php -v) => PHP {} (shim: {}, on_path={})",
                snap.global_php, snap.global_php_bin_dir, snap.global_php_on_path
            );
        }
        _ => {
            println!("Usage: bird-cli [status | use <8.1..8.5> | self-test | serve [port]]");
        }
    }

    Ok(())
}

use crate::types::{PhpInstallation, PhpPoolStatus, PhpVersion};
use anyhow::{Context, Result, anyhow};
use parking_lot::Mutex;
use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

struct WorkerSlot {
    port: u16,
    child: Option<Child>,
}

impl WorkerSlot {
    fn is_alive(&mut self) -> bool {
        let Some(child) = self.child.as_mut() else {
            return false;
        };
        matches!(child.try_wait(), Ok(None))
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

struct VersionPool {
    install: PhpInstallation,
    target_workers: usize,
    workers: Mutex<Vec<WorkerSlot>>,
    round_robin: AtomicUsize,
    total_requests: AtomicU64,
}

impl VersionPool {
    fn new(install: PhpInstallation, target_workers: usize) -> Self {
        let base = install.version.base_fastcgi_port();
        let workers = (0..target_workers)
            .map(|i| WorkerSlot {
                port: base + i as u16,
                child: None,
            })
            .collect();
        Self {
            install,
            target_workers,
            workers: Mutex::new(workers),
            round_robin: AtomicUsize::new(0),
            total_requests: AtomicU64::new(0),
        }
    }

    fn spawn_worker(&self, port: u16) -> Result<Child> {
        let mut cmd = Command::new(&self.install.php_cgi_exe);
        cmd.arg("-b")
            .arg(format!("127.0.0.1:{port}"))
            .arg("-d")
            .arg("cgi.fix_pathinfo=1")
            .env("PHP_FCGI_MAX_REQUESTS", "500")
            .env("PHP_FCGI_CHILDREN", "0")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        if let Some(parent) = self.install.php_cgi_exe.parent() {
            cmd.current_dir(parent);
        }

        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let child = cmd.spawn().with_context(|| {
            format!(
                "Không khởi chạy được PHP {} worker ({})",
                self.install.version,
                self.install.php_cgi_exe.display()
            )
        })?;
        Ok(child)
    }

    fn ensure_started(&self) -> Result<usize> {
        let mut spawned_ports = Vec::new();
        {
            let mut guard = self.workers.lock();
            for slot in guard.iter_mut() {
                if !slot.is_alive() {
                    slot.stop();
                    let child = self.spawn_worker(slot.port)?;
                    slot.child = Some(child);
                    spawned_ports.push(slot.port);
                }
            }
        }

        if !spawned_ports.is_empty() {
            wait_for_ports_ready(&spawned_ports, Duration::from_secs(4))?;
        }

        let mut guard = self.workers.lock();
        Ok(guard
            .iter_mut()
            .filter_map(|s| s.is_alive().then_some(()))
            .count())
    }

    fn acquire_worker_addr(&self) -> Result<SocketAddr> {
        let idx = self.round_robin.fetch_add(1, Ordering::Relaxed) % self.target_workers.max(1);
        let mut need_wait_port = None;
        let port = {
            let mut guard = self.workers.lock();
            let slot = guard
                .get_mut(idx)
                .ok_or_else(|| anyhow!("Worker pool trống cho PHP {}", self.install.version))?;
            if !slot.is_alive() {
                slot.stop();
                let child = self.spawn_worker(slot.port)?;
                slot.child = Some(child);
                need_wait_port = Some(slot.port);
            }
            slot.port
        };

        if let Some(p) = need_wait_port {
            wait_for_port_ready(p, Duration::from_secs(4))?;
        }

        self.total_requests.fetch_add(1, Ordering::Relaxed);
        Ok(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port))
    }

    fn stop(&self) {
        let mut guard = self.workers.lock();
        for slot in guard.iter_mut() {
            slot.stop();
        }
    }

    fn status(&self) -> PhpPoolStatus {
        let mut guard = self.workers.lock();
        let running_workers = guard
            .iter_mut()
            .filter_map(|s| s.is_alive().then_some(()))
            .count();
        PhpPoolStatus {
            version: self.install.version,
            installed: true,
            full_version: self.install.full_version.clone(),
            running_workers,
            target_workers: self.target_workers,
            base_port: self.install.version.base_fastcgi_port(),
            total_requests: self.total_requests.load(Ordering::Relaxed),
        }
    }
}

pub struct PhpPoolManager {
    pools: BTreeMap<PhpVersion, Arc<VersionPool>>,
    target_workers: usize,
}

impl PhpPoolManager {
    pub fn new(
        installs: BTreeMap<PhpVersion, PhpInstallation>,
        target_workers: usize,
    ) -> Self {
        let target = target_workers.clamp(1, 8);
        let pools = installs
            .into_iter()
            .map(|(ver, inst)| (ver, Arc::new(VersionPool::new(inst, target))))
            .collect();
        Self {
            pools,
            target_workers: target,
        }
    }

    pub fn installed_versions(&self) -> Vec<PhpVersion> {
        self.pools.keys().copied().collect()
    }

    pub fn warm_version(&self, version: PhpVersion) -> Result<usize> {
        let pool = self
            .pools
            .get(&version)
            .ok_or_else(|| anyhow!("Chưa tìm thấy bản PHP {version} trên máy"))?;
        pool.ensure_started()
    }

    pub fn stop_version(&self, version: PhpVersion) {
        if let Some(pool) = self.pools.get(&version) {
            pool.stop();
        }
    }

    pub fn stop_all(&self) {
        for pool in self.pools.values() {
            pool.stop();
        }
    }

    pub fn acquire_worker(&self, version: PhpVersion) -> Result<SocketAddr> {
        let pool = self
            .pools
            .get(&version)
            .ok_or_else(|| anyhow!("Phiên bản PHP {version} chưa có trên máy"))?;
        pool.acquire_worker_addr()
    }

    pub fn statuses(&self) -> Vec<PhpPoolStatus> {
        PhpVersion::ALL
            .iter()
            .map(|ver| {
                if let Some(pool) = self.pools.get(ver) {
                    pool.status()
                } else {
                    PhpPoolStatus {
                        version: *ver,
                        installed: false,
                        full_version: "Not Installed".to_string(),
                        running_workers: 0,
                        target_workers: self.target_workers,
                        base_port: ver.base_fastcgi_port(),
                        total_requests: 0,
                    }
                }
            })
            .collect()
    }

    pub fn total_running_workers(&self) -> usize {
        self.pools
            .values()
            .map(|p| p.status().running_workers)
            .sum()
    }
}

impl Drop for PhpPoolManager {
    fn drop(&mut self) {
        self.stop_all();
    }
}

fn wait_for_port_ready(port: u16, timeout: Duration) -> Result<()> {
    wait_for_ports_ready(&[port], timeout)
}

fn wait_for_ports_ready(ports: &[u16], timeout: Duration) -> Result<()> {
    let start = Instant::now();
    let mut pending: Vec<u16> = ports.to_vec();
    while !pending.is_empty() && start.elapsed() < timeout {
        pending.retain(|&port| {
            let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port);
            TcpStream::connect_timeout(&addr, Duration::from_millis(40)).is_err()
        });
        if !pending.is_empty() {
            std::thread::sleep(Duration::from_millis(25));
        }
    }
    if let Some(&p) = pending.first() {
        return Err(anyhow!("PHP-CGI worker trên cổng {p} không phản hồi kịp"));
    }
    Ok(())
}

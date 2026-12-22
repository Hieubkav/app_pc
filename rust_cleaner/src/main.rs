#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cleaner;
mod config;
mod dyn_win;
mod engine;
mod freezer;
mod gdi;
mod gpu;
mod tray;
mod ui;
mod win_sys;

use std::time::Instant;

fn main() {
    let t_start = Instant::now();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let start_minimized = args.iter().any(|a| a == "--minimized" || a == "-m");
    let clean_now = args.iter().any(|a| a == "--clean-now" || a == "--once");
    let run_bench = args.iter().any(|a| a == "--bench");

    if run_bench {
        attach_parent_console();
        run_internal_benchmarks();
        return;
    }

    if clean_now {
        attach_parent_console();
        let (cfg, _) = config::load_config();
        let report = engine::execute_tick_clean(&cfg, "CLI");
        println!("{}", report.summary_line());
        return;
    }

    // Single-Instance mutex; if already running, wakes existing window in < 0.5ms
    let _mutex_guard = match win_sys::check_single_instance() {
        Some(h) => h,
        None => return,
    };

    ui::run_app(start_minimized, t_start);
}

fn attach_parent_console() {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

/// Real microbenchmarks for hot paths (binary codec, 64-bit hash, bitmask, memory stats, process scan).
fn run_internal_benchmarks() {
    use std::hint::black_box;

    let (cfg, _) = config::load_config();
    let mut buf = Vec::with_capacity(256);

    // 1. Binary config encode
    let iters = 50_000u32;
    let t0 = Instant::now();
    for _ in 0..iters {
        config::encode_config_bin(black_box(&cfg), &mut buf);
        black_box(&buf);
    }
    let enc_ns = t0.elapsed().as_nanos() as f64 / iters as f64;

    // 2. Binary config decode
    let t0 = Instant::now();
    for _ in 0..iters {
        let d = config::decode_config_bin(black_box(&buf));
        black_box(d);
    }
    let dec_ns = t0.elapsed().as_nanos() as f64 / iters as f64;

    // 3. 64-bit FNV-1a dirty-check hash
    let t0 = Instant::now();
    for _ in 0..iters {
        let h = config::fnv1a_64(black_box(&buf));
        black_box(h);
    }
    let hash_ns = t0.elapsed().as_nanos() as f64 / iters as f64;

    // 4. Bit-packed flag lookup/toggle
    let mut mask = cfg.flags;
    let t0 = Instant::now();
    for i in 0..1_000_000u32 {
        mask = config::toggle_bit(black_box(mask), (i & 15) as u8);
    }
    black_box(mask);
    let bit_ns = t0.elapsed().as_nanos() as f64 / 1_000_000.0;

    // 5. Memory stats query
    let t0 = Instant::now();
    for _ in 0..1_000 {
        let m = win_sys::get_memory_stats();
        black_box(m);
    }
    let mem_us = t0.elapsed().as_micros() as f64 / 1_000.0;

    // 6. DoD Process snapshot (reuse buffers)
    let mut tracker = win_sys::ProcessCpuTracker::new();
    let _ = tracker.snapshot_groups(); // warm
    let t0 = Instant::now();
    let groups = tracker.snapshot_groups();
    let snap_ms = t0.elapsed().as_secs_f64() * 1000.0;

    // 7. Filter + sort hot path
    let t0 = Instant::now();
    for _ in 0..10_000 {
        let count = groups
            .iter()
            .filter(|g| g.name_lower.contains("svchost"))
            .count();
        black_box(count);
    }
    let filter_us = t0.elapsed().as_nanos() as f64 / 10_000.0 / 1000.0;

    println!("=== RUST CLEANER v3 BARE-METAL HOT-PATH BENCHMARK ===");
    println!("Config binary size     : {} bytes", buf.len());
    println!("Binary encode          : {:.2} us ({:.0} ns)", enc_ns / 1000.0, enc_ns);
    println!("Binary decode          : {:.2} us ({:.0} ns)", dec_ns / 1000.0, dec_ns);
    println!("FNV-1a 64-bit dirty    : {:.3} us ({:.0} ns)", hash_ns / 1000.0, hash_ns);
    println!("Bitmask toggle         : {:.2} ns", bit_ns);
    println!("GlobalMemoryStatusEx   : {:.2} us", mem_us);
    println!("Process filter ({} grp): {:.2} us", groups.len(), filter_us);
    println!("Full Process Snapshot  : {:.2} ms ({} groups)", snap_ms, groups.len());
}

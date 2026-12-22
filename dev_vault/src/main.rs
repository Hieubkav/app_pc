#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod gdi;
mod store;
mod ui;
mod win_clip;

use std::hint::black_box;
use std::time::Instant;

fn main() {
    let t_start = Instant::now();
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.iter().any(|a| a == "--verify-db") {
        attach_console();
        let (entries, _) = store::load_or_migrate_vault();
        let cmds = entries.iter().filter(|e| !e.is_prompt()).count();
        let prms = entries.iter().filter(|e| e.is_prompt()).count();
        println!(
            "SHARDED BIN OK: {} | commands={} | prompts={}",
            store::index_path().display(),
            cmds,
            prms
        );
        return;
    }

    if args.iter().any(|a| a == "--bench") {
        attach_console();
        run_benchmarks();
        return;
    }

    let _mutex = match win_clip::check_single_instance() {
        Some(h) => h,
        None => return,
    };

    let start_min = args.iter().any(|a| a == "--minimized" || a == "-m");
    ui::run_app(start_min, t_start);
}

fn attach_console() {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    unsafe { let _ = AttachConsole(ATTACH_PARENT_PROCESS); }
}

fn run_benchmarks() {
    let (entries, _) = store::load_or_migrate_vault();
    let mut buf = Vec::with_capacity(entries.len() * 160);

    let iters = 20_000u32;
    let t0 = Instant::now();
    for _ in 0..iters {
        store::encode_index(black_box(&entries), &mut buf);
        black_box(&buf);
    }
    let enc_us = t0.elapsed().as_nanos() as f64 / iters as f64 / 1000.0;

    let t0 = Instant::now();
    for _ in 0..iters {
        let d = store::decode_index(black_box(&buf));
        black_box(d);
    }
    let dec_us = t0.elapsed().as_nanos() as f64 / iters as f64 / 1000.0;

    let t0 = Instant::now();
    for _ in 0..50_000 {
        let h = store::fnv1a_64(black_box(&buf));
        black_box(h);
    }
    let hash_us = t0.elapsed().as_nanos() as f64 / 50_000.0 / 1000.0;

    let t0 = Instant::now();
    for _ in 0..20_000 {
        let c = entries.iter().filter(|e| e.search_lower.contains("git")).count();
        black_box(c);
    }
    let filter_us = t0.elapsed().as_nanos() as f64 / 20_000.0 / 1000.0;

    println!("=== DEVVAULT v2 BARE-METAL BENCHMARK ===");
    println!("Entries loaded         : {}", entries.len());
    println!("Binary index size      : {} bytes", buf.len());
    println!("Index encode           : {:.2} us", enc_us);
    println!("Index decode           : {:.2} us", dec_us);
    println!("FNV-1a 64-bit dirty    : {:.3} us", hash_us);
    println!("Search filter (\"git\")  : {:.2} us", filter_us);
}

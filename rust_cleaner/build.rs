use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    let out_dir = std::env::var("OUT_DIR").unwrap();
    let ico_path = Path::new(&out_dir).join("rust_cleaner.ico");
    generate_multi_res_ico(&ico_path).expect("failed to generate .ico");

    // Also mirror to assets/app.ico so Desktop shortcut can reference it cleanly
    let _ = fs::create_dir_all("assets");
    let _ = fs::copy(&ico_path, "assets/app.ico");

    let mut res = winresource::WindowsResource::new();
    res.set_icon(ico_path.to_str().unwrap());
    res.set("ProductName", "Rust Cleaner");
    res.set("FileDescription", "Rust Cleaner — Tối ưu RAM & CPU");
    res.set("CompanyName", "VTOS");
    if let Err(e) = res.compile() {
        println!("cargo:warning=winresource compile skipped: {e}");
    }
}

fn generate_multi_res_ico(path: &Path) -> std::io::Result<()> {
    // Multi-resolution PNG-compressed ICO (supported since Windows Vista/7/10/11)
    let sizes: &[u32] = &[16, 24, 32, 48, 64, 128, 256];
    let mut png_blobs: Vec<(u32, Vec<u8>)> = Vec::with_capacity(sizes.len());

    for &sz in sizes {
        let rgba = render_app_icon_rgba(sz);
        let mut buf = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut buf, sz, sz);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().unwrap();
            writer.write_image_data(&rgba).unwrap();
        }
        png_blobs.push((sz, buf));
    }

    let mut f = File::create(path)?;
    // ICONDIR header (6 bytes)
    f.write_all(&0u16.to_le_bytes())?; // reserved
    f.write_all(&1u16.to_le_bytes())?; // type = 1 (ICO)
    f.write_all(&(png_blobs.len() as u16).to_le_bytes())?;

    let mut offset = 6u32 + (png_blobs.len() as u32) * 16u32;
    for (sz, blob) in &png_blobs {
        let dim = if *sz >= 256 { 0u8 } else { *sz as u8 };
        f.write_all(&[dim, dim, 0, 0])?; // width, height, color count, reserved
        f.write_all(&1u16.to_le_bytes())?; // planes
        f.write_all(&32u16.to_le_bytes())?; // bpp
        f.write_all(&(blob.len() as u32).to_le_bytes())?;
        f.write_all(&offset.to_le_bytes())?;
        offset += blob.len() as u32;
    }

    for (_, blob) in &png_blobs {
        f.write_all(blob)?;
    }
    Ok(())
}

/// 4x4 supersampled modern squircle emblem:
/// Deep midnight-slate squircle + luminous emerald-cyan inner rim + crisp geometric RAM-bolt core.
fn render_app_icon_rgba(size: u32) -> Vec<u8> {
    let mut out = vec![0u8; (size * size * 4) as usize];
    let s = size as f32;
    let sub = 4u32;
    let inv_sub = 1.0 / (sub as f32);
    let samples = (sub * sub) as f32;

    for py in 0..size {
        for px in 0..size {
            let mut acc_r = 0.0f32;
            let mut acc_g = 0.0f32;
            let mut acc_b = 0.0f32;
            let mut acc_a = 0.0f32;

            for sy in 0..sub {
                for sx in 0..sub {
                    let u = ((px as f32 + (sx as f32 + 0.5) * inv_sub) / s) * 2.0 - 1.0;
                    let v = ((py as f32 + (sy as f32 + 0.5) * inv_sub) / s) * 2.0 - 1.0;
                    let (r, g, b, a) = sample_icon_pixel(u, v);
                    acc_r += r * a;
                    acc_g += g * a;
                    acc_b += b * a;
                    acc_a += a;
                }
            }

            let idx = ((py * size + px) * 4) as usize;
            let a = (acc_a / samples).clamp(0.0, 1.0);
            if a > 0.001 {
                let r = (acc_r / acc_a).clamp(0.0, 1.0);
                let g = (acc_g / acc_a).clamp(0.0, 1.0);
                let b = (acc_b / acc_a).clamp(0.0, 1.0);
                out[idx] = (r * 255.0).round() as u8;
                out[idx + 1] = (g * 255.0).round() as u8;
                out[idx + 2] = (b * 255.0).round() as u8;
                out[idx + 3] = (a * 255.0).round() as u8;
            }
        }
    }
    out
}

fn sdf_rounded_box(x: f32, y: f32, bx: f32, by: f32, r: f32) -> f32 {
    let qx = x.abs() - bx + r;
    let qy = y.abs() - by + r;
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

fn point_in_poly(x: f32, y: f32, pts: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let n = pts.len();
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = pts[i];
        let (xj, yj) = pts[j];
        let intersect = ((yi > y) != (yj > y))
            && (x < (xj - xi) * (y - yi) / ((yj - yi) + 1e-6) + xi);
        if intersect {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn sample_icon_pixel(x: f32, y: f32) -> (f32, f32, f32, f32) {
    // Win11-style squircle container
    let d = sdf_rounded_box(x, y, 0.88, 0.88, 0.34);
    if d > 0.0 {
        return (0.0, 0.0, 0.0, 0.0);
    }

    // Rich dark obsidian-teal base with top-left emerald glow
    let t = ((x * 0.45 + y * 0.55) + 1.0) * 0.5;
    let mut r = 0.05 + 0.02 * (1.0 - t);
    let mut g = 0.09 + 0.06 * (1.0 - t);
    let mut b = 0.14 + 0.07 * (1.0 - t);

    // Soft radial emerald spotlight behind the bolt
    let dist_center = ((x + 0.05).powi(2) + (y + 0.08).powi(2)).sqrt();
    let glow = (1.0 - dist_center / 0.85).clamp(0.0, 1.0).powf(2.0);
    r += glow * 0.04;
    g += glow * 0.32;
    b += glow * 0.24;

    // Subtle crisp inner border ring (light source from top -> brighter top highlight)
    if d > -0.065 {
        let top_light = ((1.0 - y) * 0.5).clamp(0.0, 1.0);
        let rim = 0.35 + 0.55 * top_light;
        r = r * 0.35 + 0.08 * rim;
        g = g * 0.35 + 0.78 * rim;
        b = b * 0.35 + 0.62 * rim;
    }

    // Subtle circular speed gauge arc around the bolt
    let r_ring = (x * x + y * y).sqrt();
    if (r_ring - 0.62).abs() < 0.042 && y < 0.35 {
        let arc_t = ((x + 0.62) / 1.24).clamp(0.0, 1.0);
        r = 0.07 * (1.0 - arc_t) + 0.16 * arc_t;
        g = 0.72 * (1.0 - arc_t) + 0.88 * arc_t;
        b = 0.60 * (1.0 - arc_t) + 0.72 * arc_t;
    }

    // Precision geometric lightning bolt polygon (centered, balanced optical weight)
    let bolt: &[(f32, f32)] = &[
        (0.10, -0.54),
        (-0.34, 0.05),
        (-0.02, 0.05),
        (-0.14, 0.54),
        (0.36, -0.07),
        (0.04, -0.07),
    ];

    if point_in_poly(x, y, bolt) {
        // Crisp white-to-mint top-down gradient
        let bt = ((y + 0.54) / 1.08).clamp(0.0, 1.0);
        r = 0.96 - 0.30 * bt;
        g = 1.00 - 0.04 * bt;
        b = 0.98 - 0.14 * bt;
    }

    (r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0), 1.0)
}

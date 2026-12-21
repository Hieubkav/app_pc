use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    let out_dir = std::env::var("OUT_DIR").unwrap();
    let ico_path = Path::new(&out_dir).join("dev_vault.ico");
    generate_multi_res_ico(&ico_path).expect("failed to generate .ico");

    let _ = fs::create_dir_all("assets");
    let _ = fs::copy(&ico_path, "assets/app.ico");

    let mut res = winresource::WindowsResource::new();
    res.set_icon(ico_path.to_str().unwrap());
    res.set("ProductName", "DevVault");
    res.set("FileDescription", "DevVault — Prompt & Command Manager (Rust)");
    res.set("CompanyName", "VTOS");
    if let Err(e) = res.compile() {
        println!("cargo:warning=winresource compile skipped: {e}");
    }
}

fn generate_multi_res_ico(path: &Path) -> std::io::Result<()> {
    let sizes: &[u32] = &[16, 24, 32, 48, 64, 128, 256];
    let mut png_blobs: Vec<(u32, Vec<u8>)> = Vec::with_capacity(sizes.len());

    for &sz in sizes {
        let rgba = render_icon_rgba(sz);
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
    f.write_all(&0u16.to_le_bytes())?;
    f.write_all(&1u16.to_le_bytes())?;
    f.write_all(&(png_blobs.len() as u16).to_le_bytes())?;

    let mut offset = 6u32 + (png_blobs.len() as u32) * 16u32;
    for (sz, blob) in &png_blobs {
        let dim = if *sz >= 256 { 0u8 } else { *sz as u8 };
        f.write_all(&[dim, dim, 0, 0])?;
        f.write_all(&1u16.to_le_bytes())?;
        f.write_all(&32u16.to_le_bytes())?;
        f.write_all(&(blob.len() as u32).to_le_bytes())?;
        f.write_all(&offset.to_le_bytes())?;
        offset += blob.len() as u32;
    }
    for (_, blob) in &png_blobs {
        f.write_all(blob)?;
    }
    Ok(())
}

/// Crisp 4x4 supersampled Indigo-to-Sky Win11 squircle with white `>_` terminal + spark emblem.
fn render_icon_rgba(size: u32) -> Vec<u8> {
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
                    let (r, g, b, a) = sample_pixel(u, v);
                    acc_r += r * a;
                    acc_g += g * a;
                    acc_b += b * a;
                    acc_a += a;
                }
            }

            let idx = ((py * size + px) * 4) as usize;
            let a = (acc_a / samples).clamp(0.0, 1.0);
            if a > 0.001 {
                out[idx] = ((acc_r / acc_a).clamp(0.0, 1.0) * 255.0).round() as u8;
                out[idx + 1] = ((acc_g / acc_a).clamp(0.0, 1.0) * 255.0).round() as u8;
                out[idx + 2] = ((acc_b / acc_a).clamp(0.0, 1.0) * 255.0).round() as u8;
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

fn dist_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let h = ((pax * bax + pay * bay) / (bax * bax + bay * bay + 1e-6)).clamp(0.0, 1.0);
    let dx = pax - bax * h;
    let dy = pay - bay * h;
    (dx * dx + dy * dy).sqrt()
}

fn sample_pixel(x: f32, y: f32) -> (f32, f32, f32, f32) {
    let d = sdf_rounded_box(x, y, 0.88, 0.88, 0.34);
    if d > 0.0 {
        return (0.0, 0.0, 0.0, 0.0);
    }

    // Vibrant modern Indigo (#4F46E5) -> Royal Blue (#2563EB) diagonal gradient
    let t = ((x * 0.45 + y * 0.55) + 1.0) * 0.5;
    let mut r = 0.36 * (1.0 - t) + 0.16 * t;
    let mut g = 0.31 * (1.0 - t) + 0.39 * t;
    let mut b = 0.94 * (1.0 - t) + 0.91 * t;

    // Soft top highlight rim (light source from top)
    if d > -0.055 {
        let top = ((1.0 - y) * 0.5).clamp(0.0, 1.0);
        r += 0.18 * top;
        g += 0.18 * top;
        b += 0.12 * top;
    }

    // Crisp white chevron `>`
    let d_chev1 = dist_segment(x, y, -0.44, -0.26, -0.08, 0.0);
    let d_chev2 = dist_segment(x, y, -0.08, 0.0, -0.44, 0.26);
    // Underscore `_`
    let d_under = dist_segment(x, y, 0.04, 0.26, 0.46, 0.26);

    if d_chev1.min(d_chev2).min(d_under) < 0.09 {
        r = 0.99;
        g = 0.99;
        b = 1.00;
    }

    // Bright cyan-mint AI prompt spark star in upper-right corner
    let sx = x - 0.34;
    let sy = y + 0.30;
    let star = (sx.abs().powf(0.62) + sy.abs().powf(0.62)).powf(1.0 / 0.62);
    if star < 0.24 {
        r = 0.65;
        g = 0.96;
        b = 0.99;
    }

    (r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0), 1.0)
}

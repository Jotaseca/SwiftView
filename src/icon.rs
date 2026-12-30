use std::sync::Arc;

use egui::IconData;

/// Procedurally render SwiftView's high-resolution app icon (3-node branching tree mark on a
/// macOS-style dark squircle) into premultiplied-free RGBA8 bytes at `size x size`.
pub fn render_app_icon_rgba(size: u32) -> Vec<u8> {
    let s = size as usize;
    let mut out = vec![0u8; s * s * 4];
    let inv = 1.0_f32 / (size as f32);

    // Geometry in normalized [0, 1] icon coordinates (matches the toolbar 3-node mark)
    let root = (0.285_f32, 0.500_f32);
    let top = (0.715_f32, 0.285_f32);
    let bot = (0.715_f32, 0.715_f32);

    let root_r = 0.132_f32;
    let leaf_r = 0.118_f32;
    let branch_half_w = 0.046_f32;

    // 4x4 supersampling for silky anti-aliased edges
    let samples = [0.125_f32, 0.375, 0.625, 0.875];

    for py in 0..s {
        for px in 0..s {
            let mut acc_r = 0.0_f32;
            let mut acc_g = 0.0_f32;
            let mut acc_b = 0.0_f32;
            let mut acc_a = 0.0_f32;

            for &sy in &samples {
                let y = (py as f32 + sy) * inv;
                for &sx in &samples {
                    let x = (px as f32 + sx) * inv;
                    let (r, g, b, a) =
                        sample_icon(x, y, root, top, bot, root_r, leaf_r, branch_half_w);
                    acc_r += r * a;
                    acc_g += g * a;
                    acc_b += b * a;
                    acc_a += a;
                }
            }

            let n = 16.0_f32;
            let a = (acc_a / n).clamp(0.0, 1.0);
            let (r, g, b) = if a > 1e-4 {
                (
                    (acc_r / acc_a).clamp(0.0, 1.0),
                    (acc_g / acc_a).clamp(0.0, 1.0),
                    (acc_b / acc_a).clamp(0.0, 1.0),
                )
            } else {
                (0.0, 0.0, 0.0)
            };

            let idx = (py * s + px) * 4;
            out[idx] = (r * 255.0).round() as u8;
            out[idx + 1] = (g * 255.0).round() as u8;
            out[idx + 2] = (b * 255.0).round() as u8;
            out[idx + 3] = (a * 255.0).round() as u8;
        }
    }

    out
}

#[allow(clippy::too_many_arguments)]
fn sample_icon(
    x: f32,
    y: f32,
    root: (f32, f32),
    top: (f32, f32),
    bot: (f32, f32),
    root_r: f32,
    leaf_r: f32,
    branch_half_w: f32,
) -> (f32, f32, f32, f32) {
    // macOS Big Sur+ squircle bounds (with clean ~5% safe outer margin)
    let cx = (x - 0.5).abs();
    let cy = (y - 0.5).abs();
    let half = 0.455_f32;
    let corner = 0.105_f32;
    let qx = (cx - (half - corner)).max(0.0);
    let qy = (cy - (half - corner)).max(0.0);
    let sdf_box = (qx * qx + qy * qy).sqrt()
        + (cx - (half - corner)).max(cy - (half - corner)).min(0.0)
        - corner;

    if sdf_box > 0.0 {
        return (0.0, 0.0, 0.0, 0.0);
    }

    // Deep charcoal vertical gradient background matching SwiftView's dark canvas
    let grad = y.clamp(0.0, 1.0);
    let mut r = 0.118 - grad * 0.028;
    let mut g = 0.128 - grad * 0.028;
    let mut b = 0.156 - grad * 0.030;

    // Subtle crisp inner rim highlight on squircle border
    if sdf_box > -0.014 {
        let rim = 1.0 - (-sdf_box / 0.014);
        let boost = (0.14 - grad * 0.06) * rim;
        r += boost;
        g += boost * 1.08;
        b += boost * 1.25;
    }

    // Soft ambient cyan glow behind the root node & branches
    let d_root = dist(x, y, root.0, root.1);
    let d_top = dist(x, y, top.0, top.1);
    let d_bot = dist(x, y, bot.0, bot.1);
    let d_seg1 = dist_to_segment(x, y, root.0, root.1, top.0, top.1);
    let d_seg2 = dist_to_segment(x, y, root.0, root.1, bot.0, bot.1);

    let cyan_glow = (-((d_root / 0.24).powi(2))).exp() * 0.22
        + (-((d_seg1.min(d_seg2) / 0.14).powi(2))).exp() * 0.10;
    r += 0.06 * cyan_glow;
    g += 0.62 * cyan_glow;
    b += 1.00 * cyan_glow;

    // Soft white halo behind the two leaf nodes
    let leaf_glow = ((-((d_top / 0.20).powi(2))).exp() + (-((d_bot / 0.20).powi(2))).exp()) * 0.14;
    r += 0.85 * leaf_glow;
    g += 0.92 * leaf_glow;
    b += 1.00 * leaf_glow;

    // Cyan-blue connecting branches
    if d_seg1 <= branch_half_w || d_seg2 <= branch_half_w {
        let t = ((x - root.0) / (top.0 - root.0)).clamp(0.0, 1.0);
        r = 0.09 + t * 0.18;
        g = 0.64 + t * 0.14;
        b = 0.98;
    }

    // Bright cyan-blue root node on left (with subtle glossy top-left highlight)
    if d_root <= root_r {
        let h = dist(x, y, root.0 - root_r * 0.28, root.1 - root_r * 0.30) / root_r;
        let gloss = (1.0 - h.clamp(0.0, 1.0)).powi(2) * 0.34;
        r = 0.06 + gloss * 0.75;
        g = 0.66 + gloss * 0.34;
        b = 1.00;
    }

    // Luminous crisp white leaf nodes on top-right and bottom-right
    if d_top <= leaf_r || d_bot <= leaf_r {
        let center = if d_top <= leaf_r { top } else { bot };
        let h = dist(x, y, center.0 - leaf_r * 0.22, center.1 - leaf_r * 0.24) / leaf_r;
        let shade = h.clamp(0.0, 1.0) * 0.08;
        r = 0.98 - shade;
        g = 0.99 - shade * 0.7;
        b = 1.00 - shade * 0.2;
    }

    (r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0), 1.0)
}

#[inline]
fn dist(x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    (x1 - x2).hypot(y1 - y2)
}

#[inline]
fn dist_to_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let abx = bx - ax;
    let aby = by - ay;
    let len_sq = abx * abx + aby * aby;
    if len_sq < 1e-8 {
        return dist(px, py, ax, ay);
    }
    let t = (((px - ax) * abx + (py - ay) * aby) / len_sq).clamp(0.0, 1.0);
    dist(px, py, ax + t * abx, ay + t * aby)
}

/// Build an `Arc<IconData>` at 256x256 for the native window / dock / taskbar icon.
pub fn window_icon() -> Arc<IconData> {
    let size = 256;
    Arc::new(IconData {
        rgba: render_app_icon_rgba(size),
        width: size,
        height: size,
    })
}

//! 基础滤镜与调整（受选区约束）

use crate::mask::Mask;
use crate::raster::Raster;
use crate::types::Rgba;

/// 亮度/对比度（PS 语义，-100..100）
pub fn brightness_contrast(r: &mut Raster, mask: Option<&Mask>, brightness: f32, contrast: f32) {
    let b = brightness.clamp(-100.0, 100.0);
    let c = contrast.clamp(-100.0, 100.0);
    let c255 = c * 2.55;
    let k = if c255.abs() < 259.0 {
        (259.0 * (c255 + 255.0)) / (255.0 * (259.0 - c255))
    } else if c255 > 0.0 {
        f32::MAX
    } else {
        0.0
    };
    let off = b * 2.55;
    for y in 0..r.h {
        for x in 0..r.w {
            if let Some(m) = mask {
                if !m.get(x, y) {
                    continue;
                }
            }
            let p = r.get(x, y);
            let f = |v: f32| ((v - 128.0) * k + 128.0 + off).round().clamp(0.0, 255.0) as u8;
            r.set(x, y, Rgba::new(f(p.r as f32), f(p.g as f32), f(p.b as f32), p.a));
        }
    }
}

fn rgb_to_hsl(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if (max - min).abs() < 1e-6 {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } / 6.0;
    (h, s, l)
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (f32, f32, f32) {
    if s <= 0.0 {
        return (l, l, l);
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let hue2rgb = |t: f32| -> f32 {
        let t = if t < 0.0 {
            t + 1.0
        } else if t > 1.0 {
            t - 1.0
        } else {
            t
        };
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 1.0 / 2.0 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    (hue2rgb(h + 1.0 / 3.0), hue2rgb(h), hue2rgb(h - 1.0 / 3.0))
}

/// 色相/饱和度/明度（PS 语义：hue 度，sat/light -100..100）
pub fn hue_saturation(r: &mut Raster, mask: Option<&Mask>, hue_deg: f32, sat: f32, light: f32) {
    let dh = hue_deg / 360.0;
    let ds = sat.clamp(-100.0, 100.0) / 100.0;
    let dl = light.clamp(-100.0, 100.0) / 100.0;
    for y in 0..r.h {
        for x in 0..r.w {
            if let Some(m) = mask {
                if !m.get(x, y) {
                    continue;
                }
            }
            let p = r.get(x, y);
            let (h, s, l) = rgb_to_hsl(
                p.r as f32 / 255.0,
                p.g as f32 / 255.0,
                p.b as f32 / 255.0,
            );
            let h2 = (h + dh).rem_euclid(1.0);
            let s2 = if ds >= 0.0 {
                s + (1.0 - s) * ds
            } else {
                s * (1.0 + ds)
            };
            let l2 = if dl >= 0.0 {
                l + (1.0 - l) * dl
            } else {
                l * (1.0 + dl)
            };
            let (r2, g2, b2) = hsl_to_rgb(h2, s2, l2);
            let u = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
            r.set(x, y, Rgba::new(u(r2), u(g2), u(b2), p.a));
        }
    }
}

/// 盒式滤波一行/一列（预乘平均，防止透明边缘黑边）
fn box_sample(src: &Raster, x: u32, y: u32, win: i64, horizontal: bool) -> Rgba {
    let (mut ar, mut ag, mut ab, mut aa) = (0u64, 0u64, 0u64, 0u64);
    let mut n = 0u64;
    for d in -win..=win {
        let (sx, sy) = if horizontal {
            (
                (x as i64 + d).clamp(0, src.w as i64 - 1) as u32,
                y,
            )
        } else {
            (
                x,
                (y as i64 + d).clamp(0, src.h as i64 - 1) as u32,
            )
        };
        let p = src.get(sx, sy);
        let a = p.a as u64;
        ar += p.r as u64 * a;
        ag += p.g as u64 * a;
        ab += p.b as u64 * a;
        aa += a;
        n += 255;
    }
    if aa == 0 {
        Rgba::TRANSPARENT
    } else {
        Rgba::new(
            (ar / aa).min(255) as u8,
            (ag / aa).min(255) as u8,
            (ab / aa).min(255) as u8,
            (aa / n).min(255) as u8,
        )
    }
}

/// 高斯模糊近似（三次盒式滤波），radius 像素
pub fn gaussian_blur(r: &mut Raster, mask: Option<&Mask>, radius: f32) {
    let radius = radius.max(0.0);
    if radius < 0.6 {
        return;
    }
    let win = (radius.round() as i64).clamp(1, 64);
    let (w, h) = (r.w, r.h);
    let mut a = r.clone();
    let mut b = Raster::new(w, h);
    for _ in 0..3 {
        // 水平
        for y in 0..h {
            for x in 0..w {
                if let Some(m) = mask {
                    if !m.get(x, y) {
                        b.set(x, y, a.get(x, y));
                        continue;
                    }
                }
                b.set(x, y, box_sample(&a, x, y, win, true));
            }
        }
        std::mem::swap(&mut a, &mut b);
        // 垂直
        for y in 0..h {
            for x in 0..w {
                if let Some(m) = mask {
                    if !m.get(x, y) {
                        b.set(x, y, a.get(x, y));
                        continue;
                    }
                }
                b.set(x, y, box_sample(&a, x, y, win, false));
            }
        }
        std::mem::swap(&mut a, &mut b);
    }
    *r = a;
}

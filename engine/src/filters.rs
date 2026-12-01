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

// ================= 更多调整 =================

/// 反相（保留 alpha）
pub fn invert(r: &mut Raster, mask: Option<&Mask>) {
    for y in 0..r.h {
        for x in 0..r.w {
            if let Some(m) = mask {
                if !m.get(x, y) {
                    continue;
                }
            }
            let p = r.get(x, y);
            r.set(x, y, Rgba::new(255 - p.r, 255 - p.g, 255 - p.b, p.a));
        }
    }
}

/// 去色
pub fn desaturate(r: &mut Raster, mask: Option<&Mask>) {
    for y in 0..r.h {
        for x in 0..r.w {
            if let Some(m) = mask {
                if !m.get(x, y) {
                    continue;
                }
            }
            let p = r.get(x, y);
            let l = (0.299 * p.r as f32 + 0.587 * p.g as f32 + 0.114 * p.b as f32).round() as u8;
            r.set(x, y, Rgba::new(l, l, l, p.a));
        }
    }
}

/// 阈值：level 0..255
pub fn threshold(r: &mut Raster, mask: Option<&Mask>, level: f32) {
    let level = level.clamp(0.0, 255.0);
    for y in 0..r.h {
        for x in 0..r.w {
            if let Some(m) = mask {
                if !m.get(x, y) {
                    continue;
                }
            }
            let p = r.get(x, y);
            let l = (0.299 * p.r as f32 + 0.587 * p.g as f32 + 0.114 * p.b as f32) as f32;
            let v = if l < level { 0 } else { 255 };
            r.set(x, y, Rgba::new(v, v, v, p.a));
        }
    }
}

/// 海报化：levels 2..=32
pub fn posterize(r: &mut Raster, mask: Option<&Mask>, levels: u32) {
    let levels = levels.clamp(2, 32) as f32;
    let step = 255.0 / (levels - 1.0);
    for y in 0..r.h {
        for x in 0..r.w {
            if let Some(m) = mask {
                if !m.get(x, y) {
                    continue;
                }
            }
            let p = r.get(x, y);
            let q = |v: u8| ((v as f32 / step).round() * step).round().clamp(0.0, 255.0) as u8;
            r.set(x, y, Rgba::new(q(p.r), q(p.g), q(p.b), p.a));
        }
    }
}

/// 色阶：black/white 0..255，gamma 0.1..10
pub fn levels(r: &mut Raster, mask: Option<&Mask>, black: f32, white: f32, gamma: f32) {
    let black = black.clamp(0.0, 254.0);
    let white = white.clamp(black + 1.0, 255.0);
    let gamma = gamma.clamp(0.1, 10.0);
    let scale = 255.0 / (white - black);
    for y in 0..r.h {
        for x in 0..r.w {
            if let Some(m) = mask {
                if !m.get(x, y) {
                    continue;
                }
            }
            let p = r.get(x, y);
            let f = |v: u8| {
                let t = ((v as f32 - black) * scale).clamp(0.0, 255.0) / 255.0;
                (t.powf(1.0 / gamma) * 255.0).round().clamp(0.0, 255.0) as u8
            };
            r.set(x, y, Rgba::new(f(p.r), f(p.g), f(p.b), p.a));
        }
    }
}

/// Catmull-Rom 曲线值（p0..p3 为 y 值，t 0..1 对应 p1..p2 段）
fn catmull(p0: f32, p1: f32, p2: f32, p3: f32, t: f32) -> f32 {
    0.5 * ((2.0 * p1)
        + (-p0 + p2) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t * t
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t * t * t)
}

/// 曲线调整：两个控制点 (x1,y1)、(x2,y2)（0..1），Catmull-Rom 生成 LUT
pub fn curves(r: &mut Raster, mask: Option<&Mask>, x1: f32, y1: f32, x2: f32, y2: f32) {
    let x1 = x1.clamp(0.0, 1.0);
    let y1 = y1.clamp(0.0, 1.0);
    let x2 = x2.clamp(0.0, 1.0);
    let y2 = y2.clamp(0.0, 1.0);
    let (x1, x2) = if x1 <= x2 { (x1, x2) } else { (x2, x1) };
    // 三个采样段：t ∈ [0, x1] 对应 (0,0)→(x1,y1)，[x1,x2] 对应 (x1,y1)→(x2,y2)，[x2,1] 对应 (x2,y2)→(1,1)
    let mut lut = [0f32; 256];
    for i in 0..256 {
        let t = i as f32 / 255.0;
        let v = if t <= x1 {
            let tt = if x1 > 0.0 { t / x1 } else { 1.0 };
            catmull(0.0, 0.0, y1, y2, tt)
        } else if t <= x2 {
            let tt = if x2 > x1 { (t - x1) / (x2 - x1) } else { 1.0 };
            catmull(0.0, y1, y2, 1.0, tt)
        } else {
            let tt = if 1.0 > x2 { (t - x2) / (1.0 - x2) } else { 1.0 };
            catmull(y1, y2, 1.0, 1.0, tt)
        };
        lut[i] = v.clamp(0.0, 1.0);
    }
    for y in 0..r.h {
        for x in 0..r.w {
            if let Some(m) = mask {
                if !m.get(x, y) {
                    continue;
                }
            }
            let p = r.get(x, y);
            let f = |v: u8| (lut[v as usize] * 255.0).round() as u8;
            r.set(x, y, Rgba::new(f(p.r), f(p.g), f(p.b), p.a));
        }
    }
}

/// 锐化（反锐化掩膜）：out = orig + amount * (orig - blurred)，amount 0..1
pub fn sharpen(r: &mut Raster, mask: Option<&Mask>, amount: f32) {
    let amount = amount.clamp(0.0, 1.0);
    let mut blurred = r.clone();
    let m = mask.cloned();
    gaussian_blur(&mut blurred, m.as_ref(), 1.2);
    for y in 0..r.h {
        for x in 0..r.w {
            if let Some(m) = mask {
                if !m.get(x, y) {
                    continue;
                }
            }
            let p = r.get(x, y);
            let b = blurred.get(x, y);
            let f = |v: u8, bv: u8| {
                (v as f32 + amount * (v as f32 - bv as f32)).round().clamp(0.0, 255.0) as u8
            };
            r.set(x, y, Rgba::new(f(p.r, b.r), f(p.g, b.g), f(p.b, b.b), p.a));
        }
    }
}
/// 色调曲线：阴影/中间调/高光三段平滑调节（各 -100..100）
pub fn tone_curve(r: &mut Raster, mask: Option<&Mask>, shadows: f32, midtones: f32, highlights: f32) {
    let s = shadows.clamp(-100.0, 100.0) / 100.0;
    let m = midtones.clamp(-100.0, 100.0) / 100.0;
    let h = highlights.clamp(-100.0, 100.0) / 100.0;
    // 构建 0..255 查找表：三段高斯权重叠加
    let mut lut = [0u8; 256];
    for (i, slot) in lut.iter_mut().enumerate() {
        let x = i as f32 / 255.0;
        // 阴影权重（暗部）、中间调权重、高光权重
        let ws = (1.0 - x).powi(2);
        let wm = 1.0 - (2.0 * x - 1.0).abs();
        let wh = x.powi(2);
        let delta = ws * s * 0.5 + wm * m * 0.5 + wh * h * 0.5;
        let v = (x + delta).clamp(0.0, 1.0);
        *slot = (v * 255.0).round() as u8;
    }
    for y in 0..r.h {
        for x in 0..r.w {
            if let Some(mk) = mask {
                if !mk.get(x, y) {
                    continue;
                }
            }
            let p = r.get(x, y);
            r.set(
                x,
                y,
                Rgba::new(lut[p.r as usize], lut[p.g as usize], lut[p.b as usize], p.a),
            );
        }
    }
}
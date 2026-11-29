//! 选区工具：几何形状、套索多边形填充、魔棒（泛洪）

use crate::mask::Mask;
use crate::raster::Raster;
use crate::types::Rgba;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum SelMode {
    Replace = 0,
    Add = 1,
    Subtract = 2,
    Intersect = 3,
}

impl SelMode {
    pub const fn from_u8(v: u8) -> SelMode {
        match v {
            1 => SelMode::Add,
            2 => SelMode::Subtract,
            3 => SelMode::Intersect,
            _ => SelMode::Replace,
        }
    }
}

/// 把临时掩码按 mode 合并进目标掩码
fn apply_mode(target: &mut Mask, tmp: &Mask, mode: SelMode) {
    for i in 0..target.data.len() {
        let a = target.data[i] != 0;
        let b = tmp.data[i] != 0;
        let v = match mode {
            SelMode::Replace => b,
            SelMode::Add => a | b,
            SelMode::Subtract => a & !b,
            SelMode::Intersect => a & b,
        };
        target.data[i] = if v { 255 } else { 0 };
    }
}

/// 矩形 / 椭圆选区（kind: 0=矩形, 1=椭圆），坐标像素空间
pub fn shape(mask: &mut Mask, mode: SelMode, kind: u32, x0: f32, y0: f32, x1: f32, y1: f32) {
    let ax = x0.min(x1).max(0.0);
    let ay = y0.min(y1).max(0.0);
    let bx = x0.max(x1).min(mask.w as f32 - 1.0);
    let by = y0.max(y1).min(mask.h as f32 - 1.0);
    let mut tmp = Mask::new(mask.w, mask.h);
    let (ix0, iy0) = (ax.floor() as i64, ay.floor() as i64);
    let (ix1, iy1) = (bx.floor() as i64, by.floor() as i64);
    let (cx, cy) = ((ax + bx) / 2.0, (ay + by) / 2.0);
    let (rx, ry) = ((bx - ax) / 2.0 + 0.5, (by - ay) / 2.0 + 0.5);
    for y in iy0..=iy1 {
        for x in ix0..=ix1 {
            let inside = if kind == 0 {
                true
            } else {
                let dx = (x as f32 + 0.5 - cx) / rx;
                let dy = (y as f32 + 0.5 - cy) / ry;
                dx * dx + dy * dy <= 1.0
            };
            if inside {
                tmp.set(x as u32, y as u32, true);
            }
        }
    }
    apply_mode(mask, &tmp, mode);
}

/// 套索：多边形扫描线填充（偶数-奇数规则）
pub fn lasso(mask: &mut Mask, mode: SelMode, pts: &[(f32, f32)]) {
    if pts.len() < 3 {
        return;
    }
    let mut tmp = Mask::new(mask.w, mask.h);
    let mut xs: Vec<f32> = Vec::with_capacity(pts.len());
    for y in 0..mask.h {
        let cy = y as f32 + 0.5;
        xs.clear();
        for i in 0..pts.len() {
            let (x0, y0) = pts[i];
            let (x1, y1) = pts[(i + 1) % pts.len()];
            if (y0 <= cy && y1 > cy) || (y1 <= cy && y0 > cy) {
                let t = (cy - y0) / (y1 - y0);
                xs.push(x0 + t * (x1 - x0));
            }
        }
        xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        for pair in xs.chunks_exact(2) {
            let xa = pair[0].floor() as i64;
            let xb = pair[1].ceil() as i64;
            for x in xa..xb {
                if x >= 0 && (x as u32) < mask.w {
                    tmp.set(x as u32, y, true);
                }
            }
        }
    }
    apply_mode(mask, &tmp, mode);
}

fn color_close(a: Rgba, b: Rgba, tol: f32) -> bool {
    let d = (a.r as f32 - b.r as f32)
        .abs()
        .max((a.g as f32 - b.g as f32).abs())
        .max((a.b as f32 - b.b as f32).abs())
        .max((a.a as f32 - b.a as f32).abs());
    d <= tol
}

/// 魔棒：tolerance 0..100（映射到 0..255 色距）
pub fn wand(mask: &mut Mask, src: &Raster, x: u32, y: u32, tolerance: f32, contiguous: bool) {
    if x >= src.w || y >= src.h {
        return;
    }
    let tol = tolerance.clamp(0.0, 100.0) * 2.55;
    let target = src.get(x, y);
    let mut tmp = Mask::new(mask.w, mask.h);
    if !contiguous {
        for py in 0..src.h {
            for px in 0..src.w {
                if color_close(src.get(px, py), target, tol) {
                    tmp.set(px, py, true);
                }
            }
        }
    } else {
        let mut visited = Mask::new(src.w, src.h);
        let mut stack = vec![(x, y)];
        while let Some((cx, cy)) = stack.pop() {
            if cx >= src.w || cy >= src.h || visited.get(cx, cy) {
                continue;
            }
            visited.set(cx, cy, true);
            if !color_close(src.get(cx, cy), target, tol) {
                continue;
            }
            tmp.set(cx, cy, true);
            if cx + 1 < src.w {
                stack.push((cx + 1, cy));
            }
            if cx > 0 {
                stack.push((cx - 1, cy));
            }
            if cy + 1 < src.h {
                stack.push((cx, cy + 1));
            }
            if cy > 0 {
                stack.push((cx, cy - 1));
            }
        }
    }
    apply_mode(mask, &tmp, SelMode::Replace);
}

/// 清除选区内像素（Delete 键）
pub fn clear_pixels(raster: &mut Raster, mask: &Mask) {
    for y in 0..raster.h {
        for x in 0..raster.w {
            if mask.get(x, y) {
                raster.set(x, y, Rgba::TRANSPARENT);
            }
        }
    }
}

/// 用颜色填充选区内像素
pub fn fill_pixels(raster: &mut Raster, mask: &Mask, color: Rgba) {    let sa = color.a as f32 / 255.0;
    for y in 0..raster.h {
        for x in 0..raster.w {
            if mask.get(x, y) {
                let old = raster.get(x, y);
                let ba = old.a as f32 / 255.0;
                let oa = sa + ba * (1.0 - sa);
                if oa <= 0.0 {
                    raster.set(x, y, Rgba::TRANSPARENT);
                    continue;
                }
                let c = |s: f32, d: f32| (s * sa + d * ba * (1.0 - sa)) / oa;
                let u = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
                raster.set(
                    x,
                    y,
                    Rgba::new(
                        u(c(color.r as f32 / 255.0, old.r as f32 / 255.0)),
                        u(c(color.g as f32 / 255.0, old.g as f32 / 255.0)),
                        u(c(color.b as f32 / 255.0, old.b as f32 / 255.0)),
                        u(oa),
                    ),
                );
            }
        }
    }
}

/// 选区羽化：对掩码做三次盒式模糊（产生 0..255 中间值，合成时自然过渡）
pub fn feather(mask: &mut Mask, radius: f32) {
    let win = (radius.max(0.0).round() as i64).clamp(0, 64);
    if win == 0 {
        return;
    }
    let (w, h) = (mask.w as i64, mask.h as i64);
    let mut a = mask.data.clone();
    let mut b = vec![0u8; a.len()];
    for _pass in 0..3 {
        // 水平
        for y in 0..h {
            for x in 0..w {
                let mut acc = 0u32;
                for dx in -win..=win {
                    let sx = (x + dx).clamp(0, w - 1);
                    acc += a[(y * w + sx) as usize] as u32;
                }
                b[(y * w + x) as usize] = (acc / (win * 2 + 1) as u32) as u8;
            }
        }
        std::mem::swap(&mut a, &mut b);
        // 垂直
        for y in 0..h {
            for x in 0..w {
                let mut acc = 0u32;
                for dy in -win..=win {
                    let sy = (y + dy).clamp(0, h - 1);
                    acc += a[(sy * w + x) as usize] as u32;
                }
                b[(y * w + x) as usize] = (acc / (win * 2 + 1) as u32) as u8;
            }
        }
        std::mem::swap(&mut a, &mut b);
    }
    mask.data = a;
}

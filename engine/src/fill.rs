//! 油漆桶（泛洪填充）与渐变工具

use crate::mask::Mask;
use crate::raster::Raster;
use crate::types::Rgba;

/// src-over 方式写入像素
pub fn paint_pixel(raster: &mut Raster, x: u32, y: u32, color: Rgba) {
    let old = raster.get(x, y);
    let sa = color.a as f32 / 255.0;
    let ba = old.a as f32 / 255.0;
    let oa = sa + ba * (1.0 - sa);
    if oa <= 0.0 {
        raster.set(x, y, Rgba::TRANSPARENT);
        return;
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

fn color_close(a: Rgba, b: Rgba, tol: f32) -> bool {
    let d = (a.r as f32 - b.r as f32)
        .abs()
        .max((a.g as f32 - b.g as f32).abs())
        .max((a.b as f32 - b.b as f32).abs())
        .max((a.a as f32 - b.a as f32).abs());
    d <= tol
}

/// 油漆桶：从 (x,y) 泛洪填充（tolerance 0..100），受选区约束
pub fn bucket(
    raster: &mut Raster,
    mask: Option<&Mask>,
    x: u32,
    y: u32,
    tolerance: f32,
    contiguous: bool,
    color: Rgba,
) {
    if x >= raster.w || y >= raster.h {
        return;
    }
    let in_mask = |px: u32, py: u32| mask.map(|m| m.get(px, py)).unwrap_or(true);
    let tol = tolerance.clamp(0.0, 100.0) * 2.55;
    let target = raster.get(x, y);
    if !contiguous {
        let mut todo = Vec::new();
        for py in 0..raster.h {
            for px in 0..raster.w {
                if in_mask(px, py) && color_close(raster.get(px, py), target, tol) {
                    todo.push((px, py));
                }
            }
        }
        for (px, py) in todo {
            paint_pixel(raster, px, py, color);
        }
        return;
    }
    let mut visited = Mask::new(raster.w, raster.h);
    let mut stack = vec![(x, y)];
    while let Some((cx, cy)) = stack.pop() {
        if cx >= raster.w || cy >= raster.h || visited.get(cx, cy) {
            continue;
        }
        visited.set(cx, cy, true);
        if !in_mask(cx, cy) || !color_close(raster.get(cx, cy), target, tol) {
            continue;
        }
        paint_pixel(raster, cx, cy, color);
        if cx + 1 < raster.w {
            stack.push((cx + 1, cy));
        }
        if cx > 0 {
            stack.push((cx - 1, cy));
        }
        if cy + 1 < raster.h {
            stack.push((cx, cy + 1));
        }
        if cy > 0 {
            stack.push((cx, cy - 1));
        }
    }
}

/// 渐变：kind 0=线性（沿 (x0,y0)→(x1,y1)），1=径向（圆心 x0,y0，半径到 x1,y1）
/// 受选区约束；t 越界裁剪到端点颜色
pub fn gradient(
    raster: &mut Raster,
    mask: Option<&Mask>,
    kind: u32,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    c0: Rgba,
    c1: Rgba,
) {
    let dx = x1 - x0;
    let dy = y1 - y0;
    let len2 = dx * dx + dy * dy;
    let len = len2.sqrt();
    for y in 0..raster.h {
        for x in 0..raster.w {
            if let Some(m) = mask {
                if !m.get(x, y) {
                    continue;
                }
            }
            let t = if kind == 0 {
                if len2 <= 1e-6 {
                    0.0
                } else {
                    ((x as f32 + 0.5 - x0) * dx + (y as f32 + 0.5 - y0) * dy) / len2
                }
            } else {
                let px = x as f32 + 0.5 - x0;
                let py = y as f32 + 0.5 - y0;
                (px * px + py * py).sqrt() / len.max(1e-6)
            };
            let c = Rgba::lerp(c0, c1, t);
            paint_pixel(raster, x, y, c);
        }
    }
}

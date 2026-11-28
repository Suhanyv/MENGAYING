//! 画笔工具：圆形笔触、软边衰减、点间插值

use crate::mask::Mask;
use crate::raster::Raster;
use crate::types::Rgba;

#[derive(Clone, Copy, Debug)]
pub struct BrushPoint {
    pub x: f32,
    pub y: f32,
    pub pressure: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct BrushParams {
    pub size: f32,
    pub hardness: f32, // 0..1
    pub opacity: f32,  // 0..1
    pub color: Rgba,
    pub erase: bool,
}

fn smoothstep(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// 在 (x, y) 打一个圆形笔触（受选区蒙版约束）
pub fn stamp(
    raster: &mut Raster,
    mask: Option<&Mask>,
    x: f32,
    y: f32,
    radius: f32,
    hardness: f32,
    opacity: f32,
    color: Rgba,
    erase: bool,
) {
    let r = radius.max(0.5);
    let hardness = hardness.clamp(0.0, 1.0);
    let opacity = opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 {
        return;
    }
    let x0 = ((x - r).floor() as i64).max(0) as u32;
    let y0 = ((y - r).floor() as i64).max(0) as u32;
    let x1 = ((x + r).ceil() as i64).clamp(0, raster.w as i64) as u32;
    let y1 = ((y + r).ceil() as i64).clamp(0, raster.h as i64) as u32;
    let falloff_zone = (1.0 - hardness).max(0.001);
    let sr = 1.0 / (r * r);

    for py in y0..y1 {
        for px in x0..x1 {
            if let Some(m) = mask {
                if !m.get(px, py) {
                    continue;
                }
            }
            let dx = px as f32 + 0.5 - x;
            let dy = py as f32 + 0.5 - y;
            let d2 = (dx * dx + dy * dy) * sr;
            if d2 >= 1.0 {
                continue;
            }
            let d = d2.sqrt();
            let coverage = if d <= hardness {
                1.0
            } else {
                1.0 - smoothstep((d - hardness) / falloff_zone)
            };
            let a = opacity * coverage;
            if a <= 0.0 {
                continue;
            }
            let old = raster.get(px, py);
            let n = if erase {
                let na = (old.a as f32 / 255.0) * (1.0 - a);
                Rgba::new(old.r, old.g, old.b, (na * 255.0).round() as u8)
            } else {
                let sa = a;
                let ba = old.a as f32 / 255.0;
                let oa = sa + ba * (1.0 - sa);
                if oa <= 0.0 {
                    Rgba::TRANSPARENT
                } else {
                    let c = |src: f32, dst: f32| (src * sa + dst * ba * (1.0 - sa)) / oa;
                    let u = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
                    Rgba::new(
                        u(c(color.r as f32 / 255.0, old.r as f32 / 255.0)),
                        u(c(color.g as f32 / 255.0, old.g as f32 / 255.0)),
                        u(c(color.b as f32 / 255.0, old.b as f32 / 255.0)),
                        u(oa),
                    )
                }
            };
            raster.set(px, py, n);
        }
    }
}

/// 沿点序列插值打笔触
pub fn stroke(raster: &mut Raster, mask: Option<&Mask>, pts: &[BrushPoint], p: &BrushParams) {
    if pts.is_empty() {
        return;
    }
    let radius = (p.size * 0.5).max(0.5);
    let max_step = (radius * 0.25).max(0.5);
    let pressure = |v: f32| v.clamp(0.02, 1.0);

    let mut prev = pts[0];
    stamp(
        raster,
        mask,
        prev.x,
        prev.y,
        radius,
        p.hardness,
        p.opacity * pressure(prev.pressure),
        p.color,
        p.erase,
    );
    for &pt in &pts[1..] {
        let dx = pt.x - prev.x;
        let dy = pt.y - prev.y;
        let dist = (dx * dx + dy * dy).sqrt();
        if dist <= 0.0001 {
            continue;
        }
        let steps = (dist / max_step).ceil() as u32;
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let x = prev.x + dx * t;
            let y = prev.y + dy * t;
            let pr = prev.pressure + (pt.pressure - prev.pressure) * t;
            stamp(
                raster,
                mask,
                x,
                y,
                radius,
                p.hardness,
                p.opacity * pressure(pr),
                p.color,
                p.erase,
            );
        }
        prev = pt;
    }
}

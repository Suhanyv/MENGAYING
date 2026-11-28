//! 画笔工具：圆形笔触、软边衰减、沿路径等距插值（笔迹会话支持实时预览）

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

/// 笔迹会话：跨多次 append 保持等距盖章状态（实时预览用）
pub struct StrokeSession {
    pub params: BrushParams,
    pub radius: f32,
    pub max_step: f32,
    pub last: BrushPoint,
    pub carry: f32,
    pub started: bool,
}

impl StrokeSession {
    pub fn begin(params: BrushParams, pt: BrushPoint) -> Self {
        let radius = (params.size * 0.5).max(0.5);
        let max_step = (radius * 0.15).max(0.4);
        Self {
            params,
            radius,
            max_step,
            last: pt,
            carry: 0.0,
            started: false,
        }
    }

    fn stamp_at(&self, raster: &mut Raster, mask: Option<&Mask>, x: f32, y: f32, pressure: f32) {
        let pr = pressure.clamp(0.02, 1.0);
        stamp(
            raster,
            mask,
            x,
            y,
            self.radius,
            self.params.hardness,
            self.params.opacity * pr,
            self.params.color,
            self.params.erase,
        );
    }

    /// 追加路径点：沿折线按等距（max_step）盖章，绝不重复盖章
    pub fn append(&mut self, raster: &mut Raster, mask: Option<&Mask>, pts: &[BrushPoint]) {
        for &pt in pts {
            let dx = pt.x - self.last.x;
            let dy = pt.y - self.last.y;
            let seg = (dx * dx + dy * dy).sqrt();
            if seg < 1e-4 {
                continue;
            }
            if !self.started {
                self.stamp_at(raster, mask, self.last.x, self.last.y, self.last.pressure);
                self.started = true;
            }
            let mut t = (self.max_step - self.carry) / seg;
            while t < 1.0 {
                let x = self.last.x + dx * t;
                let y = self.last.y + dy * t;
                let pr = self.last.pressure + (pt.pressure - self.last.pressure) * t;
                self.stamp_at(raster, mask, x, y, pr);
                t += self.max_step / seg;
            }
            let last_t = t - self.max_step / seg;
            self.carry = (1.0 - last_t) * seg;
            self.last = pt;
        }
    }

    /// 结束笔迹：若只点了单点则补一个盖章
    pub fn finish(&mut self, raster: &mut Raster, mask: Option<&Mask>) {
        if !self.started {
            self.stamp_at(raster, mask, self.last.x, self.last.y, self.last.pressure);
            self.started = true;
        }
    }
}

/// 一次性完整笔迹（内部使用会话实现）
pub fn stroke(raster: &mut Raster, mask: Option<&Mask>, pts: &[BrushPoint], p: &BrushParams) {
    if pts.is_empty() {
        return;
    }
    let mut s = StrokeSession::begin(*p, pts[0]);
    s.append(raster, mask, &pts[1..]);
    s.finish(raster, mask);
}

//! 画笔工具：圆形笔触、软边衰减、中点贝塞尔平滑 + 沿路径等距插值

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

/// 笔迹会话：输入原始点 → 中点贝塞尔平滑 → 沿路径等距盖章
pub struct StrokeSession {
    pub params: BrushParams,
    pub radius: f32,
    pub max_step: f32,
    /// 上一个已输出的路径点（等距盖章基准）
    last_emitted: Option<BrushPoint>,
    carry: f32,
    /// 平滑状态
    first: Option<BrushPoint>,
    prev: Option<BrushPoint>,
    last_mid: Option<BrushPoint>,
}

impl StrokeSession {
    pub fn begin(params: BrushParams, pt: BrushPoint) -> Self {
        let radius = (params.size * 0.5).max(0.5);
        let max_step = (radius * 0.15).max(0.4);
        Self {
            params,
            radius,
            max_step,
            last_emitted: None,
            carry: 0.0,
            first: Some(pt),
            prev: None,
            last_mid: None,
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

    /// 沿已生成的平滑路径点等距盖章（保持跨批次间距连续）
    fn feed(&mut self, raster: &mut Raster, mask: Option<&Mask>, pts: &[BrushPoint]) {
        for &pt in pts {
            if let Some(last) = self.last_emitted {
                let dx = pt.x - last.x;
                let dy = pt.y - last.y;
                let seg = (dx * dx + dy * dy).sqrt();
                if seg < 1e-4 {
                    continue;
                }
                let mut t = (self.max_step - self.carry) / seg;
                while t < 1.0 {
                    let x = last.x + dx * t;
                    let y = last.y + dy * t;
                    let pr = last.pressure + (pt.pressure - last.pressure) * t;
                    self.stamp_at(raster, mask, x, y, pr);
                    t += self.max_step / seg;
                }
                let last_t = t - self.max_step / seg;
                self.carry = (1.0 - last_t) * seg;
            } else {
                self.stamp_at(raster, mask, pt.x, pt.y, pt.pressure);
            }
            self.last_emitted = Some(pt);
        }
    }

    /// 中点二次贝塞尔段：A(mid0) — 控制点 C(原始点) — D(mid1)
    fn emit_quad(
        &mut self,
        raster: &mut Raster,
        mask: Option<&Mask>,
        a: BrushPoint,
        c: BrushPoint,
        d: BrushPoint,
    ) {
        let dx = d.x - a.x;
        let dy = d.y - a.y;
        let chord = (dx * dx + dy * dy).sqrt();
        let step = self.max_step * 0.5;
        let n = ((chord / step).ceil() as u32).clamp(2, 2048);
        let mut out: Vec<BrushPoint> = Vec::with_capacity(n as usize + 1);
        for i in 0..=n {
            let t = i as f32 / n as f32;
            let mt = 1.0 - t;
            let x = mt * mt * a.x + 2.0 * t * mt * c.x + t * t * d.x;
            let y = mt * mt * a.y + 2.0 * t * mt * c.y + t * t * d.y;
            let pr = mt * a.pressure + t * d.pressure;
            out.push(BrushPoint { x, y, pressure: pr });
        }
        self.feed(raster, mask, &out);
    }

    /// 追加原始路径点（内部平滑后等距盖章）
    pub fn append(&mut self, raster: &mut Raster, mask: Option<&Mask>, pts: &[BrushPoint]) {
        for &pt in pts {
            if let Some(prev) = self.prev {
                let mid = BrushPoint {
                    x: (prev.x + pt.x) * 0.5,
                    y: (prev.y + pt.y) * 0.5,
                    pressure: (prev.pressure + pt.pressure) * 0.5,
                };
                if let (Some(_f), Some(lm)) = (self.first, self.last_mid) {
                    self.emit_quad(raster, mask, lm, prev, mid);
                } else if let Some(f) = self.first {
                    // 起始段：第一个点 → 第一个中点（直线）
                    self.feed(raster, mask, &[f, mid]);
                }
                self.last_mid = Some(mid);
            }
            self.prev = Some(pt);
        }
    }

    /// 结束笔迹：收尾（最后中点 → 最后原始点），单点则补盖章
    pub fn finish(&mut self, raster: &mut Raster, mask: Option<&Mask>) {
        if let (Some(lm), Some(t)) = (self.last_mid, self.prev) {
            self.feed(raster, mask, &[lm, t]);
        } else if let Some(f) = self.first {
            self.feed(raster, mask, &[f]);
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

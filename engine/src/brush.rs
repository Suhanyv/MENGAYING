//! 画笔工具：圆形/椭圆（笔倾斜）笔触、软边衰减、压感动力学、中点贝塞尔平滑 + 沿路径等距插值

use crate::mask::Mask;
use crate::raster::Raster;
use crate::types::Rgba;

#[derive(Clone, Copy, Debug)]
pub struct BrushPoint {
    pub x: f32,
    pub y: f32,
    pub pressure: f32,
    /// 笔杆倾斜（度，-90..90，W3C PointerEvent tiltX/tiltY）
    pub tilt_x: f32,
    pub tilt_y: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct BrushParams {
    pub size: f32,
    pub hardness: f32, // 0..1
    pub opacity: f32,  // 0..1
    pub color: Rgba,
    pub erase: bool,
    /// 压力 → 笔触大小
    pub pressure_size: bool,
    /// 压力 → 不透明度
    pub pressure_opacity: bool,
    /// 压感曲线：0 线性 1 柔和（低压力更灵敏） 2 强烈（高压力更灵敏）
    pub pressure_curve: u8,
    /// 笔尖最小尺寸比例（轻压时的半径下限，0.02~1.0）
    pub pressure_min: f32,
    /// 笔尖：0 圆形 1 方形 2 铅笔（硬像素） 3 喷枪（低流量叠加）
    pub tip: u8,
}

fn smoothstep(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// 圆形笔触（无倾斜）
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
    stamp_tipped(raster, mask, x, y, radius, hardness, opacity, color, erase, 0.0, 0.0, 0);
}

/// src-over 单像素绘制
#[inline]
fn paint_px(raster: &mut Raster, x: u32, y: u32, a: f32, color: Rgba, erase: bool) {
    let old = raster.get(x, y);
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
    raster.set(x, y, n);
}

/// 铅笔笔尖：硬边像素，无抗锯齿、无倾斜
fn stamp_pencil(
    raster: &mut Raster,
    mask: Option<&Mask>,
    x: f32,
    y: f32,
    radius: f32,
    opacity: f32,
    color: Rgba,
    erase: bool,
) {
    let r = radius.max(0.5);
    let x0 = ((x - r).floor() as i64).max(0) as u32;
    let y0 = ((y - r).floor() as i64).max(0) as u32;
    let x1 = ((x + r).ceil() as i64).clamp(0, raster.w as i64) as u32;
    let y1 = ((y + r).ceil() as i64).clamp(0, raster.h as i64) as u32;
    let r2 = r * r;
    for py in y0..y1 {
        for px in x0..x1 {
            if let Some(m) = mask {
                if !m.get(px, py) {
                    continue;
                }
            }
            let dx = px as f32 + 0.5 - x;
            let dy = py as f32 + 0.5 - y;
            if dx * dx + dy * dy > r2 {
                continue;
            }
            paint_px(raster, px, py, opacity, color, erase);
        }
    }
}

/// 笔触（带倾斜与笔尖类型）：
/// - 圆形：倾斜拉长成椭圆（软边）
/// - 方形：倾斜旋转（软边）
/// - 铅笔：硬像素圆
pub fn stamp_tipped(
    raster: &mut Raster,
    mask: Option<&Mask>,
    x: f32,
    y: f32,
    radius: f32,
    hardness: f32,
    opacity: f32,
    color: Rgba,
    erase: bool,
    tilt_x: f32,
    tilt_y: f32,
    tip: u8,
) {
    let r = radius.max(0.5);
    let hardness = hardness.clamp(0.0, 1.0);
    let opacity = opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 {
        return;
    }
    if tip == 2 {
        stamp_pencil(raster, mask, x, y, r, opacity, color, erase);
        return;
    }
    let square = tip == 1;
    // 倾斜 → 椭圆/旋转方形足迹
    let tilt_m = (tilt_x * tilt_x + tilt_y * tilt_y).sqrt() / 90.0;
    let tilt_m = tilt_m.clamp(0.0, 1.0);
    let (cos, sin, rx, ry) = if tilt_m < 0.05 {
        (1.0f32, 0.0f32, r, r)
    } else {
        let ang = tilt_y.atan2(tilt_x);
        let (c, s) = (ang.cos(), ang.sin());
        let rx = r * (1.0 + 1.4 * tilt_m);
        let ry = (r * (1.0 - 0.6 * tilt_m)).max(0.25);
        (c, s, rx, ry)
    };
    let ext = rx.max(ry).max(r) * 1.05;
    let x0 = ((x - ext).floor() as i64).max(0) as u32;
    let y0 = ((y - ext).floor() as i64).max(0) as u32;
    let x1 = ((x + ext).ceil() as i64).clamp(0, raster.w as i64) as u32;
    let y1 = ((y + ext).ceil() as i64).clamp(0, raster.h as i64) as u32;
    let falloff_zone = (1.0 - hardness).max(0.001);

    for py in y0..y1 {
        for px in x0..x1 {
            if let Some(m) = mask {
                if !m.get(px, py) {
                    continue;
                }
            }
            let dx = px as f32 + 0.5 - x;
            let dy = py as f32 + 0.5 - y;
            let ex = dx * cos + dy * sin;
            let ey = -dx * sin + dy * cos;
            let d = if square {
                let dxn = ex.abs() / rx;
                let dynv = ey.abs() / ry;
                if dxn > 1.0 || dynv > 1.0 {
                    continue;
                }
                dxn.max(dynv)
            } else {
                let d2 = (ex * ex) / (rx * rx) + (ey * ey) / (ry * ry);
                if d2 >= 1.0 {
                    continue;
                }
                d2.sqrt()
            };
            let coverage = if d <= hardness {
                1.0
            } else {
                let t = (d - hardness) / falloff_zone;
                if t >= 1.0 {
                    continue;
                }
                // 边缘 2×2 超采样（抗锯齿）
                let mut cov = 0.0f32;
                for sy in [-0.25f32, 0.25f32] {
                    for sx in [-0.25f32, 0.25f32] {
                        let ex2 = (dx + sx) * cos + (dy + sy) * sin;
                        let ey2 = -(dx + sx) * sin + (dy + sy) * cos;
                        let d2 = if square {
                            let dxn = ex2.abs() / rx;
                            let dynv = ey2.abs() / ry;
                            if dxn > 1.0 || dynv > 1.0 {
                                continue;
                            }
                            dxn.max(dynv)
                        } else {
                            let dd = (ex2 * ex2) / (rx * rx) + (ey2 * ey2) / (ry * ry);
                            if dd >= 1.0 {
                                continue;
                            }
                            dd.sqrt()
                        };
                        if d2 <= hardness {
                            cov += 1.0;
                        } else {
                            let t2 = (d2 - hardness) / falloff_zone;
                            if t2 < 1.0 {
                                cov += 1.0 - smoothstep(t2);
                            }
                        }
                    }
                }
                cov / 4.0
            };
            let a = opacity * coverage;
            if a <= 0.0 {
                continue;
            }
            paint_px(raster, px, py, a, color, erase);
        }
    }
}

/// 自定义图像笔触：沿方向旋转的图像印章（用前景色着色）
fn stamp_image(
    raster: &mut Raster,
    mask: Option<&Mask>,
    x: f32,
    y: f32,
    img_w: u32,
    img_h: u32,
    img: &[u8],
    angle: f32,
    opacity: f32,
    color: Rgba,
    erase: bool,
) {
    let (w, h) = (img_w as f32, img_h as f32);
    let cos = angle.cos();
    let sin = angle.sin();
    let hw = w / 2.0;
    let hh = h / 2.0;
    let ext = (hw * cos.abs() + hh * sin.abs()).max(hw * sin.abs() + hh * cos.abs()) + 1.0;
    let x0 = ((x - ext).floor() as i64).max(0) as u32;
    let y0 = ((y - ext).floor() as i64).max(0) as u32;
    let x1 = ((x + ext).ceil() as i64).clamp(0, raster.w as i64) as u32;
    let y1 = ((y + ext).ceil() as i64).clamp(0, raster.h as i64) as u32;
    for py in y0..y1 {
        for px in x0..x1 {
            if let Some(m) = mask {
                if !m.get(px, py) {
                    continue;
                }
            }
            let dx = px as f32 + 0.5 - x;
            let dy = py as f32 + 0.5 - y;
            // 逆旋转到图像空间
            let ix = dx * cos + dy * sin + hw;
            let iy = -dx * sin + dy * cos + hh;
            let ixi = ix as i64;
            let iyi = iy as i64;
            if ixi < 0 || iyi < 0 || ixi >= img_w as i64 || iyi >= img_h as i64 {
                continue;
            }
            let si = ((iyi * img_w as i64 + ixi) * 4) as usize;
            let a = (img[si + 3] as f32 / 255.0) * opacity;
            if a <= 0.0 {
                continue;
            }
            paint_px(raster, px, py, a, color, erase);
        }
    }
}

/// 笔迹会话：输入原始点 → 中点贝塞尔平滑 → 沿路径等距盖章
pub struct StrokeSession {
    pub params: BrushParams,
    pub radius: f32,
    pub max_step: f32,
    last_emitted: Option<BrushPoint>,
    carry: f32,
    first: Option<BrushPoint>,
    prev: Option<BrushPoint>,
    last_mid: Option<BrushPoint>,
    /// 自定义笔触图像
    image: Option<(u32, u32, Vec<u8>)>,
}

impl StrokeSession {
    pub fn begin(params: BrushParams, pt: BrushPoint, image: Option<(u32, u32, Vec<u8>)>) -> Self {        let radius = (params.size * 0.5).max(0.5);
        let max_step = if params.tip == 4 {
            if let Some((w, h, _)) = &image {
                (*w.max(h)) as f32 * 0.3
            } else {
                radius * 0.15
            }
        } else {
            (radius * 0.15).max(0.4)
        };
        Self {
            params,
            radius,
            max_step,
            last_emitted: None,
            carry: 0.0,
            first: Some(pt),
            prev: None,
            last_mid: None,
            image,
        }
    }

    /// 压感动力学 + 笔尖类型
    fn stamp_at(
        &self,
        raster: &mut Raster,
        mask: Option<&Mask>,
        x: f32,
        y: f32,
        pressure: f32,
        tilt_x: f32,
        tilt_y: f32,
        angle: f32,
    ) {
        let pr = pressure.clamp(0.02, 1.0);
        // 压感曲线
        let pr = match self.params.pressure_curve {
            1 => pr.sqrt(),
            2 => pr * pr,
            _ => pr,
        };
        let tip = self.params.tip;
        if tip == 4 {
            // 自定义笔触：图像印章（前景色着色，压力 → 不透明度）
            if let Some((w, h, img)) = &self.image {
                let opacity = if self.params.pressure_opacity {
                    self.params.opacity * (0.3 + 0.7 * pr)
                } else {
                    self.params.opacity
                };
                stamp_image(
                    raster,
                    mask,
                    x,
                    y,
                    *w,
                    *h,
                    img,
                    angle,
                    opacity,
                    self.params.color,
                    self.params.erase,
                );
            }
            return;
        }
        let (radius, hardness, opacity) = match tip {
            2 => (
                // 铅笔：固定大小、硬边（笔尖内忽略硬度），压力 → 不透明度
                self.radius,
                1.0,
                if self.params.pressure_opacity {
                    self.params.opacity * (0.3 + 0.7 * pr)
                } else {
                    self.params.opacity
                },
            ),
            3 => (
                // 喷枪：固定大小、软边、低流量（原地持续喷涂叠加）
                self.radius,
                0.15,
                (self.params.opacity * 0.1 * (0.3 + 0.7 * pr)).min(0.3),
            ),
            _ => (
                if self.params.pressure_size {
                    let floor = self.params.pressure_min.clamp(0.02, 1.0);
                    self.radius * (floor + (1.0 - floor) * pr)
                } else {
                    self.radius
                },
                self.params.hardness,
                if self.params.pressure_opacity {
                    self.params.opacity * (0.3 + 0.7 * pr)
                } else {
                    self.params.opacity
                },
            ),
        };
        stamp_tipped(
            raster,
            mask,
            x,
            y,
            radius,
            hardness,
            opacity,
            self.params.color,
            self.params.erase,
            tilt_x,
            tilt_y,
            tip,
        );
    }

    /// 沿已生成的平滑路径点等距盖章（保持跨批次间距连续）
    fn feed(&mut self, raster: &mut Raster, mask: Option<&Mask>, pts: &[BrushPoint]) {        for &pt in pts {
            if let Some(last) = self.last_emitted {
                let dx = pt.x - last.x;
                let dy = pt.y - last.y;
                let seg = (dx * dx + dy * dy).sqrt();
                if seg < 1e-4 {
                    continue;
                }
                let angle = dy.atan2(dx);
                let mut t = (self.max_step - self.carry) / seg;
                while t < 1.0 {
                    let x = last.x + dx * t;
                    let y = last.y + dy * t;
                    let pr = last.pressure + (pt.pressure - last.pressure) * t;
                    let tx = last.tilt_x + (pt.tilt_x - last.tilt_x) * t;
                    let ty = last.tilt_y + (pt.tilt_y - last.tilt_y) * t;
                    self.stamp_at(raster, mask, x, y, pr, tx, ty, angle);
                    t += self.max_step / seg;
                }
                let last_t = t - self.max_step / seg;
                self.carry = (1.0 - last_t) * seg;
            } else {
                self.stamp_at(raster, mask, pt.x, pt.y, pt.pressure, pt.tilt_x, pt.tilt_y, 0.0);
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
            let tx = mt * a.tilt_x + t * d.tilt_x;
            let ty = mt * a.tilt_y + t * d.tilt_y;
            out.push(BrushPoint {
                x,
                y,
                pressure: pr,
                tilt_x: tx,
                tilt_y: ty,
            });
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
                    tilt_x: (prev.tilt_x + pt.tilt_x) * 0.5,
                    tilt_y: (prev.tilt_y + pt.tilt_y) * 0.5,
                };
                if let (Some(_f), Some(lm)) = (self.first, self.last_mid) {
                    self.emit_quad(raster, mask, lm, prev, mid);
                } else if let Some(f) = self.first {
                    self.feed(raster, mask, &[f, mid]);
                }
                self.last_mid = Some(mid);
            }
            self.prev = Some(pt);
        }
    }

    /// 结束笔迹：收尾（最后中点 → 最后原始点），单点则补盖章
    /// 引擎已发出的最后一点（前端跟手墨线锚点用）
    pub fn last_point(&self) -> Option<BrushPoint> {
        self.last_emitted
    }

    pub fn finish(&mut self, raster: &mut Raster, mask: Option<&Mask>) {        if let (Some(lm), Some(t)) = (self.last_mid, self.prev) {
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
    let mut s = StrokeSession::begin(*p, pts[0], None);
    s.append(raster, mask, &pts[1..]);
    s.finish(raster, mask);
}

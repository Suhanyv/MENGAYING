//! CPU 合成器：W3C 分离式混合模式 + 图层堆叠

use crate::layer::Layer;
use crate::raster::Raster;
use crate::types::{BlendMode, Rgba};

/// 分离式混合函数（分量 0..1，非预乘）
#[inline]
fn blend(mode: BlendMode, cb: f32, cs: f32) -> f32 {
    match mode {
        BlendMode::Normal => cs,
        BlendMode::Multiply => cb * cs,
        BlendMode::Screen => cb + cs - cb * cs,
        BlendMode::Overlay => {
            if cb < 0.5 {
                2.0 * cb * cs
            } else {
                1.0 - 2.0 * (1.0 - cb) * (1.0 - cs)
            }
        }
        BlendMode::Darken => cb.min(cs),
        BlendMode::Lighten => cb.max(cs),
        BlendMode::ColorDodge => {
            if cs >= 1.0 {
                1.0
            } else {
                (cb / (1.0 - cs)).min(1.0)
            }
        }
        BlendMode::ColorBurn => {
            if cs <= 0.0 {
                0.0
            } else {
                1.0 - ((1.0 - cb) / cs).min(1.0)
            }
        }
        BlendMode::HardLight => {
            if cs < 0.5 {
                2.0 * cb * cs
            } else {
                1.0 - 2.0 * (1.0 - cb) * (1.0 - cs)
            }
        }
        BlendMode::SoftLight => {
            if cs < 0.5 {
                cb - (1.0 - 2.0 * cs) * cb * (1.0 - cb)
            } else {
                let d = if cb <= 0.25 {
                    ((16.0 * cb - 12.0) * cb + 4.0) * cb
                } else {
                    cb.sqrt()
                };
                cb + (2.0 * cs - 1.0) * (d - cb)
            }
        }
        BlendMode::Difference => (cb - cs).abs(),
        BlendMode::Exclusion => cb + cs - 2.0 * cb * cs,
        BlendMode::Erase => 0.0,
    }
}

/// 将一个位图以指定混合模式/不透明度合成到目标位图上（尺寸一致）
pub fn over_raster(dst: &mut Raster, src: &Raster, mode: BlendMode, opacity: f32, mask: Option<&crate::mask::Mask>) {
    let alpha_scale = opacity.clamp(0.0, 1.0);
    let w = dst.w.min(src.w);
    let h = dst.h.min(src.h);

    // Erase 模式快捷路径
    if mode == BlendMode::Erase {
        for y in 0..h {
            for x in 0..w {
                let mut sa = src.get(x, y).a as f32 / 255.0 * alpha_scale;
                if let Some(m) = mask {
                    sa *= m.value(x, y) as f32 / 255.0;
                }
                if sa <= 0.0 {
                    continue;
                }
                let b = dst.get(x, y);
                let ba = b.a as f32 / 255.0;
                let ao = ba * (1.0 - sa);
                dst.set(
                    x,
                    y,
                    Rgba::new(b.r, b.g, b.b, (ao * 255.0).round().clamp(0.0, 255.0) as u8),
                );
            }
        }
        return;
    }

    for y in 0..h {
        for x in 0..w {
            let s = src.get(x, y);
            let mut sa = s.a as f32 / 255.0 * alpha_scale;
            if let Some(m) = mask {
                sa *= m.value(x, y) as f32 / 255.0;
            }
            if sa <= 0.0 {
                continue;
            }
            let b = dst.get(x, y);
            let ba = b.a as f32 / 255.0;
            let ao = sa + ba * (1.0 - sa);
            if ao <= 0.0 {
                dst.set(x, y, Rgba::TRANSPARENT);
                continue;
            }
            let (cbr, cbg, cbb) = (b.r as f32 / 255.0, b.g as f32 / 255.0, b.b as f32 / 255.0);
            let (csr, csg, csb) = (s.r as f32 / 255.0, s.g as f32 / 255.0, s.b as f32 / 255.0);
            let br = blend(mode, cbr, csr);
            let bg = blend(mode, cbg, csg);
            let bb = blend(mode, cbb, csb);
            let or = (sa * (1.0 - ba) * csr + ba * (1.0 - sa) * cbr + sa * ba * br) / ao;
            let og = (sa * (1.0 - ba) * csg + ba * (1.0 - sa) * cbg + sa * ba * bg) / ao;
            let ob = (sa * (1.0 - ba) * csb + ba * (1.0 - sa) * cbb + sa * ba * bb) / ao;
            let c = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
            dst.set(x, y, Rgba::new(c(or), c(og), c(ob), c(ao)));
        }
    }
}

/// 将一个图层合成到目标位图上（应用图层属性与蒙版）
pub fn over_layer(dst: &mut Raster, src: &Layer) {
    over_raster(dst, &src.raster, src.blend, src.opacity, src.mask.as_ref());
}

/// 区域合成：src 叠加到 dst 的 [x0,x1)×[y0,y1)（实时预览用，只算脏区域）
#[allow(clippy::too_many_arguments)]
pub fn over_raster_region(
    dst: &mut Raster,
    src: &Raster,
    mode: BlendMode,
    opacity: f32,
    mask: Option<&crate::mask::Mask>,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
) {
    let alpha_scale = opacity.clamp(0.0, 1.0);
    let x0 = x0.min(dst.w.min(src.w));
    let y0 = y0.min(dst.h.min(src.h));
    let x1 = x1.min(dst.w.min(src.w));
    let y1 = y1.min(dst.h.min(src.h));
    if mode == BlendMode::Erase {
        for y in y0..y1 {
            for x in x0..x1 {
                let mut sa = src.get(x, y).a as f32 / 255.0 * alpha_scale;
                if let Some(m) = mask {
                    sa *= m.value(x, y) as f32 / 255.0;
                }
                if sa <= 0.0 {
                    continue;
                }
                let b = dst.get(x, y);
                let ba = b.a as f32 / 255.0;
                let ao = ba * (1.0 - sa);
                dst.set(
                    x,
                    y,
                    Rgba::new(b.r, b.g, b.b, (ao * 255.0).round().clamp(0.0, 255.0) as u8),
                );
            }
        }
        return;
    }
    for y in y0..y1 {
        for x in x0..x1 {
            let s = src.get(x, y);
            let mut sa = s.a as f32 / 255.0 * alpha_scale;
            if let Some(m) = mask {
                sa *= m.value(x, y) as f32 / 255.0;
            }
            if sa <= 0.0 {
                continue;
            }
            let b = dst.get(x, y);
            // 快路径：源与目标都完全不透明 → 无需除法
            if s.a == 255 && b.a == 255 {
                if matches!(mode, BlendMode::Normal) {
                    dst.set(x, y, s);
                } else {
                    let c = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
                    let (cbr, cbg, cbb) = (b.r as f32 / 255.0, b.g as f32 / 255.0, b.b as f32 / 255.0);
                    let (csr, csg, csb) = (s.r as f32 / 255.0, s.g as f32 / 255.0, s.b as f32 / 255.0);
                    dst.set(
                        x,
                        y,
                        Rgba::new(
                            c(blend(mode, cbr, csr)),
                            c(blend(mode, cbg, csg)),
                            c(blend(mode, cbb, csb)),
                            255,
                        ),
                    );
                }
                continue;
            }
            let ba = b.a as f32 / 255.0;
            let ao = sa + ba * (1.0 - sa);
            if ao <= 0.0 {
                dst.set(x, y, Rgba::TRANSPARENT);
                continue;
            }
            let inv = 1.0 / ao;
            let (cbr, cbg, cbb) = (b.r as f32 / 255.0, b.g as f32 / 255.0, b.b as f32 / 255.0);
            let (csr, csg, csb) = (s.r as f32 / 255.0, s.g as f32 / 255.0, s.b as f32 / 255.0);
            let br = blend(mode, cbr, csr);
            let bg = blend(mode, cbg, csg);
            let bb = blend(mode, cbb, csb);
            let or = (sa * (1.0 - ba) * csr + ba * (1.0 - sa) * cbr + sa * ba * br) * inv;
            let og = (sa * (1.0 - ba) * csg + ba * (1.0 - sa) * cbg + sa * ba * bg) * inv;
            let ob = (sa * (1.0 - ba) * csb + ba * (1.0 - sa) * cbb + sa * ba * bb) * inv;
            let c = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
            dst.set(x, y, Rgba::new(c(or), c(og), c(ob), c(ao)));
        }
    }
}

/// 区域合成：图层属性 + 蒙版
#[allow(clippy::too_many_arguments)]
pub fn over_layer_region(
    dst: &mut Raster,
    src: &Layer,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
) {
    over_raster_region(
        dst,
        &src.raster,
        src.blend,
        src.opacity,
        src.mask.as_ref(),
        x0,
        y0,
        x1,
        y1,
    );
}

/// 降采样合成：dst 为缩小网格，按整数倍采样 src（最近邻），用于笔画期间低分辨率预览
pub fn over_raster_sampled(
    dst: &mut Raster,
    src: &Raster,
    mode: BlendMode,
    opacity: f32,
    mask: Option<&crate::mask::Mask>,
    rx: u32,
    ry: u32,
) {
    let alpha_scale = opacity.clamp(0.0, 1.0);
    let rx = rx.max(1);
    let ry = ry.max(1);
    let w = dst.w;
    let h = dst.h;
    for y in 0..h {
        let sy = (y * ry).min(src.h.saturating_sub(1));
        for x in 0..w {
            let sx = (x * rx).min(src.w.saturating_sub(1));
            let s = src.get(sx, sy);
            let mut sa = s.a as f32 / 255.0 * alpha_scale;
            if let Some(m) = mask {
                sa *= m.value(sx, sy) as f32 / 255.0;
            }
            if sa <= 0.0 {
                continue;
            }
            let b = dst.get(x, y);
            // 快路径：源与目标都完全不透明 → 无需除法
            if s.a == 255 && b.a == 255 {
                if matches!(mode, BlendMode::Normal) {
                    dst.set(x, y, s);
                } else {
                    let c = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
                    let (cbr, cbg, cbb) = (b.r as f32 / 255.0, b.g as f32 / 255.0, b.b as f32 / 255.0);
                    let (csr, csg, csb) = (s.r as f32 / 255.0, s.g as f32 / 255.0, s.b as f32 / 255.0);
                    dst.set(
                        x,
                        y,
                        Rgba::new(
                            c(blend(mode, cbr, csr)),
                            c(blend(mode, cbg, csg)),
                            c(blend(mode, cbb, csb)),
                            255,
                        ),
                    );
                }
                continue;
            }
            let ba = b.a as f32 / 255.0;
            let ao = sa + ba * (1.0 - sa);
            if ao <= 0.0 {
                dst.set(x, y, Rgba::TRANSPARENT);
                continue;
            }
            let inv = 1.0 / ao;
            let (cbr, cbg, cbb) = (b.r as f32 / 255.0, b.g as f32 / 255.0, b.b as f32 / 255.0);
            let (csr, csg, csb) = (s.r as f32 / 255.0, s.g as f32 / 255.0, s.b as f32 / 255.0);
            let br = blend(mode, cbr, csr);
            let bg = blend(mode, cbg, csg);
            let bb = blend(mode, cbb, csb);
            let or = (sa * (1.0 - ba) * csr + ba * (1.0 - sa) * cbr + sa * ba * br) * inv;
            let og = (sa * (1.0 - ba) * csg + ba * (1.0 - sa) * cbg + sa * ba * bg) * inv;
            let ob = (sa * (1.0 - ba) * csb + ba * (1.0 - sa) * cbb + sa * ba * bb) * inv;
            let c = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
            dst.set(x, y, Rgba::new(c(or), c(og), c(ob), c(ao)));
        }
    }
}

/// 降采样合成（区域版）：dst 缩小网格，按整数倍采样 src，仅处理 [x0,x1)×[y0,y1)
#[allow(clippy::too_many_arguments)]
pub fn over_raster_sampled_region(
    dst: &mut Raster,
    src: &Raster,
    mode: BlendMode,
    opacity: f32,
    mask: Option<&crate::mask::Mask>,
    rx: u32,
    ry: u32,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
) {
    let alpha_scale = opacity.clamp(0.0, 1.0);
    let rx = rx.max(1);
    let ry = ry.max(1);
    let x0 = x0.min(dst.w);
    let y0 = y0.min(dst.h);
    let x1 = x1.min(dst.w);
    let y1 = y1.min(dst.h);
    for y in y0..y1 {
        let sy = (y * ry).min(src.h.saturating_sub(1));
        for x in x0..x1 {
            let sx = (x * rx).min(src.w.saturating_sub(1));
            let s = src.get(sx, sy);
            let mut sa = s.a as f32 / 255.0 * alpha_scale;
            if let Some(m) = mask {
                sa *= m.value(sx, sy) as f32 / 255.0;
            }
            if sa <= 0.0 {
                continue;
            }
            let b = dst.get(x, y);
            if s.a == 255 && b.a == 255 {
                if matches!(mode, BlendMode::Normal) {
                    dst.set(x, y, s);
                } else {
                    let c = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
                    let (cbr, cbg, cbb) = (b.r as f32 / 255.0, b.g as f32 / 255.0, b.b as f32 / 255.0);
                    let (csr, csg, csb) = (s.r as f32 / 255.0, s.g as f32 / 255.0, s.b as f32 / 255.0);
                    dst.set(
                        x,
                        y,
                        Rgba::new(
                            c(blend(mode, cbr, csr)),
                            c(blend(mode, cbg, csg)),
                            c(blend(mode, cbb, csb)),
                            255,
                        ),
                    );
                }
                continue;
            }
            let ba = b.a as f32 / 255.0;
            let ao = sa + ba * (1.0 - sa);
            if ao <= 0.0 {
                dst.set(x, y, Rgba::TRANSPARENT);
                continue;
            }
            let inv = 1.0 / ao;
            let (cbr, cbg, cbb) = (b.r as f32 / 255.0, b.g as f32 / 255.0, b.b as f32 / 255.0);
            let (csr, csg, csb) = (s.r as f32 / 255.0, s.g as f32 / 255.0, s.b as f32 / 255.0);
            let br = blend(mode, cbr, csr);
            let bg = blend(mode, cbg, csg);
            let bb = blend(mode, cbb, csb);
            let or = (sa * (1.0 - ba) * csr + ba * (1.0 - sa) * cbr + sa * ba * br) * inv;
            let og = (sa * (1.0 - ba) * csg + ba * (1.0 - sa) * cbg + sa * ba * bg) * inv;
            let ob = (sa * (1.0 - ba) * csb + ba * (1.0 - sa) * cbb + sa * ba * bb) * inv;
            let c = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
            dst.set(x, y, Rgba::new(c(or), c(og), c(ob), c(ao)));
        }
    }
}

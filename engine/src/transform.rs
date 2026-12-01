//! 变换：以中心点旋转/缩放/平移，双线性采样（预乘 alpha 防黑边）

use crate::mask::Mask;
use crate::raster::Raster;
use crate::types::Rgba;

fn sample_bilinear(src: &Raster, x: f32, y: f32) -> Rgba {
    let x0 = x.floor();
    let y0 = y.floor();
    let fx = x - x0;
    let fy = y - y0;
    let p00 = src.get_clamped(x0 as i64, y0 as i64).premul_f32();
    let p10 = src.get_clamped(x0 as i64 + 1, y0 as i64).premul_f32();
    let p01 = src.get_clamped(x0 as i64, y0 as i64 + 1).premul_f32();
    let p11 = src.get_clamped(x0 as i64 + 1, y0 as i64 + 1).premul_f32();
    let mut v = [0f32; 4];
    for i in 0..4 {
        let top = p00[i] * (1.0 - fx) + p10[i] * fx;
        let bot = p01[i] * (1.0 - fx) + p11[i] * fx;
        v[i] = top * (1.0 - fy) + bot * fy;
    }
    if v[3] <= 0.0 {
        Rgba::TRANSPARENT
    } else {
        let u = |c: f32| (c / v[3] * 255.0).round().clamp(0.0, 255.0) as u8;
        Rgba::new(u(v[0]), u(v[1]), u(v[2]), (v[3] * 255.0).round().clamp(0.0, 255.0) as u8)
    }
}

/// 对位图应用变换：以 (cx, cy) 为中心先缩放后旋转再平移（逆映射采样）
/// 只作用于选区内像素（若给 mask）
pub fn transform(
    raster: &mut Raster,
    mask: Option<&Mask>,
    cx: f32,
    cy: f32,
    scale_x: f32,
    scale_y: f32,
    rotate: f32,
    tx: f32,
    ty: f32,
) {
    let src = raster.clone();
    transform_with_source(raster, &src, mask, cx, cy, scale_x, scale_y, rotate, tx, ty);
}

/// 从指定源位图采样（变换选区内容时源=清除前的快照）
pub fn transform_with_source(
    raster: &mut Raster,
    src: &Raster,
    mask: Option<&Mask>,
    cx: f32,
    cy: f32,
    scale_x: f32,
    scale_y: f32,
    rotate: f32,
    tx: f32,
    ty: f32,
) {
    if scale_x.abs() < 1e-6 || scale_y.abs() < 1e-6 {
        return;
    }
    let cos = rotate.cos();
    let sin = rotate.sin();
    for y in 0..raster.h {
        for x in 0..raster.w {
            if let Some(m) = mask {
                if !m.get(x, y) {
                    continue;
                }
            }
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            let px = dx - tx;
            let py = dy - ty;
            let rx = px * cos + py * sin;
            let ry = -px * sin + py * cos;
            let sx = rx / scale_x + cx - 0.5;
            let sy = ry / scale_y + cy - 0.5;
            raster.set(x, y, sample_bilinear(src, sx, sy));
        }
    }
}

/// 平移图层内容（移动工具用）：整数偏移搬移像素
pub fn translate(raster: &mut Raster, dx: i64, dy: i64) {
    let src = raster.clone();
    raster.clear();
    for y in 0..src.h {
        for x in 0..src.w {
            let nx = x as i64 + dx;
            let ny = y as i64 + dy;
            if nx >= 0 && ny >= 0 && (nx as u32) < raster.w && (ny as u32) < raster.h {
                raster.set(nx as u32, ny as u32, src.get(x, y));
            }
        }
    }
}

/// 水平翻转（左右镜像）
pub fn flip_h(raster: &mut Raster) {
    let w = raster.w as usize;
    let h = raster.h as usize;
    for y in 0..h {
        let row = y * w * 4;
        for x in 0..(w / 2) {
            let a = row + x * 4;
            let b = row + (w - 1 - x) * 4;
            for k in 0..4 {
                raster.px.swap(a + k, b + k);
            }
        }
    }
}

/// 垂直翻转（上下镜像）
pub fn flip_v(raster: &mut Raster) {
    let w = raster.w as usize;
    let h = raster.h as usize;
    let stride = w * 4;
    for y in 0..(h / 2) {
        let a = y * stride;
        let b = (h - 1 - y) * stride;
        for k in 0..stride {
            raster.px.swap(a + k, b + k);
        }
    }
}

/// 蒙版水平翻转
pub fn flip_mask_h(mask: &mut Mask) {
    let (w, h) = (mask.w as usize, mask.h as usize);
    for y in 0..h {
        for x in 0..(w / 2) {
            let a = mask.idx(x as u32, y as u32);
            let b = mask.idx((w - 1 - x) as u32, y as u32);
            mask.data.swap(a, b);
        }
    }
}

/// 蒙版垂直翻转
pub fn flip_mask_v(mask: &mut Mask) {
    let (w, h) = (mask.w as usize, mask.h as usize);
    for y in 0..(h / 2) {
        for x in 0..w {
            let a = mask.idx(x as u32, y as u32);
            let b = mask.idx(x as u32, (h - 1 - y) as u32);
            mask.data.swap(a, b);
        }
    }
}

/// 涂抹工具：把上一点圆盘内的颜色沿笔画方向拖到这个点
pub fn smudge_segment(
    raster: &mut Raster,
    mask: Option<&Mask>,
    from: (f32, f32),
    to: (f32, f32),
    radius: f32,
    strength: f32,
) {
    let r = radius.max(0.5);
    let dx = to.0 - from.0;
    let dy = to.1 - from.1;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 0.01 {
        return;
    }
    let step = len.min(r * 0.5);
    let ux = dx / len * step;
    let uy = dy / len * step;
    // 采样快照（含边缘余量，避免拖影反馈）
    let margin = r.ceil() as i64 + 2;
    let x0 = (to.0 - margin as f32).floor() as i64;
    let y0 = (to.1 - margin as f32).floor() as i64;
    let x1 = (to.0 + margin as f32).ceil() as i64;
    let y1 = (to.1 + margin as f32).ceil() as i64;
    let cw = (x1 - x0 + 1).max(1) as usize;
    let ch = (y1 - y0 + 1).max(1) as usize;
    let mut snap = vec![0u8; cw * ch * 4];
    let (w, h) = (raster.w as i64, raster.h as i64);
    for yy in 0..ch as i64 {
        for xx in 0..cw as i64 {
            let sx = x0 + xx;
            let sy = y0 + yy;
            if sx >= 0 && sy >= 0 && sx < w && sy < h {
                let src_i = ((sy * w + sx) * 4) as usize;
                let dst_i = ((yy * cw as i64 + xx) * 4) as usize;
                snap[dst_i..dst_i + 4].copy_from_slice(&raster.px[src_i..src_i + 4]);
            }
        }
    }
    let sample = |px: i64, py: i64| -> [u8; 4] {
        let sx = px - x0;
        let sy = py - y0;
        if sx < 0 || sy < 0 || sx >= cw as i64 || sy >= ch as i64 {
            return [0, 0, 0, 0];
        }
        let i = ((sy * cw as i64 + sx) * 4) as usize;
        [snap[i], snap[i + 1], snap[i + 2], snap[i + 3]]
    };
    let r_i = r.ceil() as i64;
    let cx = to.0 as i64;
    let cy = to.1 as i64;
    let r2 = r * r;
    for py in (cy - r_i).max(0)..=(cy + r_i).min(h - 1) {
        for px in (cx - r_i).max(0)..=(cx + r_i).min(w - 1) {
            if let Some(mk) = mask {
                if !mk.get(px as u32, py as u32) {
                    continue;
                }
            }
            let fx = px as f32 - to.0;
            let fy = py as f32 - to.1;
            let d2 = fx * fx + fy * fy;
            if d2 > r2 {
                continue;
            }
            let falloff = 1.0 - (d2.sqrt() / r).powi(2);
            let k = (strength * falloff).clamp(0.0, 1.0);
            if k <= 0.001 {
                continue;
            }
            let s = sample(
                (px as f32 - ux).round() as i64,
                (py as f32 - uy).round() as i64,
            );
            let di = ((py * w + px) * 4) as usize;
            for c in 0..4 {
                let old = raster.px[di + c] as f32;
                raster.px[di + c] = (old + (s[c] as f32 - old) * k).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}
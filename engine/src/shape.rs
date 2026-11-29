//! 形状工具：直线/矩形/椭圆（圆头描边 + 可选填充）

use crate::brush;
use crate::fill;
use crate::mask::Mask;
use crate::raster::Raster;
use crate::types::Rgba;

/// 沿轮廓点列盖章（与画笔一致的圆头描边）
fn stroke_outline(
    raster: &mut Raster,
    mask: Option<&Mask>,
    pts: &[(f32, f32)],
    size: f32,
    hardness: f32,
    opacity: f32,
    color: Rgba,
) {
    if pts.len() < 2 {
        return;
    }
    let radius = (size * 0.5).max(0.5);
    let step = (radius * 0.4).max(0.5);
    let mut prev = pts[0];
    for &(x, y) in &pts[1..] {
        let dx = x - prev.0;
        let dy = y - prev.1;
        let dist = (dx * dx + dy * dy).sqrt();
        let n = (dist / step).ceil().max(1.0) as u32;
        for i in 0..=n {
            let t = i as f32 / n as f32;
            brush::stamp(
                raster,
                mask,
                prev.0 + dx * t,
                prev.1 + dy * t,
                radius,
                hardness,
                opacity,
                color,
                false,
            );
        }
        prev = (x, y);
    }
}

fn outline_points(kind: u32, x0: f32, y0: f32, x1: f32, y1: f32) -> Vec<(f32, f32)> {
    match kind {
        0 => vec![(x0, y0), (x1, y1)],
        1 => vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)],
        _ => {
            let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
            let (rx, ry) = ((x1 - x0).abs() / 2.0, (y1 - y0).abs() / 2.0);
            (0..=96)
                .map(|i| {
                    let a = i as f32 / 96.0 * std::f32::consts::TAU;
                    (cx + rx * a.cos(), cy + ry * a.sin())
                })
                .collect()
        }
    }
}

fn inside(kind: u32, x: f32, y: f32, x0: f32, y0: f32, x1: f32, y1: f32) -> bool {
    let (ax, bx) = (x0.min(x1), x0.max(x1));
    let (ay, by) = (y0.min(y1), y0.max(y1));
    match kind {
        0 => false,
        1 => x >= ax && x <= bx && y >= ay && y <= by,
        _ => {
            let (cx, cy) = ((ax + bx) / 2.0, (ay + by) / 2.0);
            let rx = (bx - ax) / 2.0 + 0.5;
            let ry = (by - ay) / 2.0 + 0.5;
            let dx = (x + 0.5 - cx) / rx;
            let dy = (y + 0.5 - cy) / ry;
            dx * dx + dy * dy <= 1.0
        }
    }
}

/// kind: 0=直线 1=矩形 2=椭圆；受选区约束
#[allow(clippy::too_many_arguments)]
pub fn draw_shape(
    raster: &mut Raster,
    mask: Option<&Mask>,
    kind: u32,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    size: f32,
    hardness: f32,
    opacity: f32,
    stroke_color: Rgba,
    stroke_on: bool,
    fill_color: Rgba,
    fill_on: bool,
) {
    if fill_on {
        let (ax, bx) = (x0.min(x1), x0.max(x1));
        let (ay, by) = (y0.min(y1), y0.max(y1));
        let x_start = (ax.floor() as i64).max(0) as u32;
        let y_start = (ay.floor() as i64).max(0) as u32;
        let x_end = ((bx.ceil() as i64).clamp(0, raster.w as i64)) as u32;
        let y_end = ((by.ceil() as i64).clamp(0, raster.h as i64)) as u32;
        for py in y_start..y_end {
            for px in x_start..x_end {
                if let Some(m) = mask {
                    if !m.get(px, py) {
                        continue;
                    }
                }
                if inside(kind, px as f32, py as f32, x0, y0, x1, y1) {
                    fill::paint_pixel(raster, px, py, fill_color);
                }
            }
        }
    }
    if stroke_on {
        let pts = outline_points(kind, x0, y0, x1, y1);
        stroke_outline(raster, mask, &pts, size, hardness, opacity, stroke_color);
    }
}

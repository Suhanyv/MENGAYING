//! 文字光栅化：ab_glyph 加载系统中文字体，用内置 draw() 光栅器（自带抗锯齿）。

use ab_glyph::{Font, FontArc, FontVec, Glyph, PxScale, Rect, ScaleFont};
use mengaying_engine::raster::Raster;
use mengaying_engine::types::Rgba;

pub struct TextRenderer {
    font: FontArc,
}

fn load_font() -> Option<FontArc> {
    for path in [
        "C:\\Windows\\Fonts\\msyh.ttc",
        "C:\\Windows\\Fonts\\msyhbd.ttc",
        "C:\\Windows\\Fonts\\simhei.ttf",
        "C:\\Windows\\Fonts\\simsun.ttc",
    ] {
        if let Ok(data) = std::fs::read(path) {
            if let Ok(fv) = FontVec::try_from_vec_and_index(data, 0) {
                return Some(FontArc::new(fv));
            }
        }
    }
    None
}

impl TextRenderer {
    pub fn system() -> Option<Self> {
        Some(Self { font: load_font()? })
    }

    /// 光栅化文本为紧致 Raster（含 2px 边距），返回光栅与左上角原点（字体坐标系）
    pub fn rasterize(&self, text: &str, size: f32, color: Rgba) -> Option<(Raster, (f32, f32))> {
        let scale = PxScale::from(size);
        let scaled = self.font.as_scaled(scale);

        // 第一遍：布局，收集字形与边界
        let mut glyphs: Vec<(Glyph, Rect)> = Vec::new();
        let mut pen_y = 0.0f32;
        for line in text.lines() {
            let mut pen_x = 0.0f32;
            for ch in line.chars() {
                let mut g = scaled.scaled_glyph(ch);
                g.position = ab_glyph::point(pen_x, pen_y);
                let adv = scaled.h_advance(g.id);
                if let Some(og) = scaled.outline_glyph(g.clone()) {
                    glyphs.push((g, og.px_bounds()));
                }
                pen_x += adv;
            }
            pen_y += scaled.height() + scaled.line_gap();
        }
        if glyphs.is_empty() {
            return None;
        }

        let mut min_x = f32::MAX;
        let mut min_y = f32::MAX;
        let mut max_x = f32::MIN;
        let mut max_y = f32::MIN;
        for (_, b) in &glyphs {
            min_x = min_x.min(b.min.x);
            min_y = min_y.min(b.min.y);
            max_x = max_x.max(b.max.x);
            max_y = max_y.max(b.max.y);
        }
        let pad = 2.0f32;
        let ox = (min_x - pad).floor() as i32;
        let oy = (min_y - pad).floor() as i32;
        let w = ((max_x - min_x + pad * 2.0).ceil() as i32).max(1) as u32;
        let h = ((max_y - min_y + pad * 2.0).ceil() as i32).max(1) as u32;

        // 第二遍：内置光栅器累积覆盖率
        let mut cov = vec![0f32; (w as usize) * (h as usize)];
        for (g, _) in &glyphs {
            if let Some(og) = scaled.outline_glyph(g.clone()) {
                og.draw(|px, py, c| {
                    let x = px as i32 - ox;
                    let y = py as i32 - oy;
                    if x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h {
                        let i = (y as usize) * (w as usize) + x as usize;
                        cov[i] = (cov[i] + c).min(1.0);
                    }
                });
            }
        }

        let mut raster = Raster::new(w, h);
        let ca = color.a as f32 / 255.0;
        for y in 0..h {
            for x in 0..w {
                let c = cov[(y as usize) * (w as usize) + x as usize];
                if c <= 0.0 {
                    continue;
                }
                let a = (c * ca * 255.0).round().clamp(0.0, 255.0) as u8;
                if a > 0 {
                    raster.set(x, y, Rgba::new(color.r, color.g, color.b, a));
                }
            }
        }
        Some((raster, (ox as f32, oy as f32)))
    }
}

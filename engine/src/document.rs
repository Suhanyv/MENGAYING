//! 文档模型：图层堆栈、选区、合成、工程文件序列化

use serde::{Deserialize, Serialize};

use crate::composite;
use crate::layer::{Layer, TextMeta};
use crate::mask::Mask;
use crate::raster::Raster;
use crate::types::Rgba;

pub const MAGIC: [u8; 4] = *b"MYAD";
pub const PROJECT_VERSION: u8 = 1;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Document {
    pub w: u32,
    pub h: u32,
    /// 栈底（索引 0）→ 栈顶
    pub layers: Vec<Layer>,
    pub selection: Mask,
    pub sel_active: bool,
    pub next_id: u32,
}

impl Document {
    pub fn new(w: u32, h: u32, background: Rgba) -> Self {
        let raster = if background.a == 0 {
            Raster::new(w, h)
        } else {
            Raster::filled(w, h, background)
        };
        Self {
            w,
            h,
            layers: vec![Layer::new_raster(1, String::from("背景"), raster)],
            selection: Mask::new(w, h),
            sel_active: false,
            next_id: 2,
        }
    }

    // ---------- 图层操作 ----------

    pub fn add_raster_layer(&mut self, name: String) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        let l = Layer::new_raster(id, name, Raster::new(self.w, self.h));
        self.layers.push(l);
        self.layers.len() - 1
    }

    pub fn add_text_layer(&mut self, name: String, meta: TextMeta, raster: Raster) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        let l = Layer::new_text(id, name, raster, meta);
        self.layers.push(l);
        self.layers.len() - 1
    }

    pub fn delete_layer(&mut self, idx: usize) -> bool {
        if idx < self.layers.len() && self.layers.len() > 1 {
            self.layers.remove(idx);
            true
        } else {
            false
        }
    }

    /// 把 from 位置的图层移动到插入位置 to
    pub fn move_layer(&mut self, from: usize, to: usize) -> bool {
        if from >= self.layers.len() || to >= self.layers.len() {
            return false;
        }
        let l = self.layers.remove(from);
        self.layers.insert(to, l);
        true
    }

    pub fn duplicate_layer(&mut self, idx: usize) -> Option<usize> {
        if idx >= self.layers.len() {
            return None;
        }
        let mut l = self.layers[idx].clone();
        l.id = self.next_id;
        self.next_id += 1;
        l.name = format!("{} 副本", l.name);
        self.layers.insert(idx + 1, l);
        Some(idx + 1)
    }

    /// 把 idx 图层向下合并到 idx-1
    pub fn merge_down(&mut self, idx: usize) -> bool {
        if idx == 0 || idx >= self.layers.len() {
            return false;
        }
        let top = self.layers.remove(idx);
        let below = &mut self.layers[idx - 1];
        let mut dst = below.raster.clone();
        composite::over_layer(&mut dst, &top);
        below.raster = dst;
        true
    }

    pub fn flatten(&mut self) {
        let merged = self.composite();
        self.layers.clear();
        let id = self.next_id;
        self.next_id += 1;
        self.layers
            .push(Layer::new_raster(id, String::from("背景"), merged));
    }

    pub fn clear_layer(&mut self, idx: usize) -> bool {
        if let Some(l) = self.layers.get_mut(idx) {
            l.raster.clear();
            true
        } else {
            false
        }
    }

    // ---------- 合成 ----------

    pub fn composite(&self) -> Raster {
        self.composite_range(0, self.layers.len())
    }

    /// 合成 [from, to) 范围内的图层
    pub fn composite_range(&self, from: usize, to: usize) -> Raster {
        let mut out = Raster::new(self.w, self.h);
        let to = to.min(self.layers.len());
        for l in &self.layers[from.min(self.layers.len())..to] {
            if l.visible {
                composite::over_layer(&mut out, l);
            }
        }
        out
    }

    // ---------- 文本 ----------

    pub fn update_text_layer(
        &mut self,
        idx: usize,
        meta: TextMeta,
        raster: Raster,
    ) -> bool {
        if let Some(l) = self.layers.get_mut(idx) {
            l.raster = raster;
            l.text = Some(meta);
            true
        } else {
            false
        }
    }

    // ---------- 序列化 ----------

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(64);
        out.extend_from_slice(&MAGIC);
        out.push(PROJECT_VERSION);
        let payload = postcard::to_allocvec(self).unwrap_or_default();
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(&payload);
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 9 || bytes[0..4] != MAGIC || bytes[4] != PROJECT_VERSION {
            return None;
        }
        let plen = u32::from_le_bytes([bytes[5], bytes[6], bytes[7], bytes[8]]) as usize;
        if bytes.len() < 9 + plen {
            return None;
        }
        let doc: Self = postcard::from_bytes(&bytes[9..9 + plen]).ok()?;
        Some(doc)
    }

    /// 图层缩略图（等比例缩小到 max_side 内，盒式平均）
    pub fn layer_thumbnail(&self, idx: usize, max_side: u32) -> Option<(u32, u32, Vec<u8>)> {
        let l = self.layers.get(idx)?;
        downscale(&l.raster, max_side)
    }
}

/// 盒式平均降采样（thumbnails 用）
pub fn downscale(r: &Raster, max_side: u32) -> Option<(u32, u32, Vec<u8>)> {
    let max_side = max_side.max(1);
    if r.w == 0 || r.h == 0 {
        return None;
    }
    let scale = (max_side as f32 / r.w as f32).min(max_side as f32 / r.h as f32);
    let (tw, th) = if scale >= 1.0 {
        (r.w, r.h)
    } else {
        ((r.w as f32 * scale).max(1.0) as u32, (r.h as f32 * scale).max(1.0) as u32)
    };
    let mut out = vec![0u8; (tw as usize) * (th as usize) * 4];
    let x_ratio = r.w as f32 / tw as f32;
    let y_ratio = r.h as f32 / th as f32;
    for ty in 0..th {
        let sy0 = (ty as f32 * y_ratio) as u32;
        let sy1 = (((ty + 1) as f32 * y_ratio).ceil() as u32).min(r.h);
        for tx in 0..tw {
            let sx0 = (tx as f32 * x_ratio) as u32;
            let sx1 = (((tx + 1) as f32 * x_ratio).ceil() as u32).min(r.w);
            let mut acc = [0f64; 4];
            let mut n = 0u32;
            for sy in sy0..sy1 {
                for sx in sx0..sx1 {
                    let p = r.get(sx, sy);
                    // 预乘后平均（保证 alpha 正确）
                    let a = p.a as f64 / 255.0;
                    acc[0] += p.r as f64 / 255.0 * a;
                    acc[1] += p.g as f64 / 255.0 * a;
                    acc[2] += p.b as f64 / 255.0 * a;
                    acc[3] += a;
                    n += 1;
                }
            }
            let i = ((ty as usize) * (tw as usize) + (tx as usize)) * 4;
            if n > 0 && acc[3] > 0.0 {
                out[i] = (acc[0] / acc[3] * 255.0).round().clamp(0.0, 255.0) as u8;
                out[i + 1] = (acc[1] / acc[3] * 255.0).round().clamp(0.0, 255.0) as u8;
                out[i + 2] = (acc[2] / acc[3] * 255.0).round().clamp(0.0, 255.0) as u8;
                out[i + 3] = (acc[3] / n as f64 * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    Some((tw, th, out))
}

// ---------- 文本元数据 JSON ----------

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out
}

/// 文本图层元数据 → JSON（前端解析用）
pub fn text_meta_json(l: &Layer) -> String {
    match &l.text {
        Some(m) => format!(
            "{{\"kind\":\"text\",\"text\":\"{}\",\"fontFamily\":\"{}\",\"fontSize\":{},\"color\":\"#{:02x}{:02x}{:02x}\",\"x\":{},\"y\":{}}}",
            json_escape(&m.text),
            json_escape(&m.font_family),
            m.font_size,
            m.color.r,
            m.color.g,
            m.color.b,
            m.x,
            m.y
        ),
        None => String::from("{\"kind\":\"raster\"}"),
    }
}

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

    /// 合成进复用缓冲（out 需为正确尺寸，内部先清零）
    pub fn composite_range_into(&self, from: usize, to: usize, out: &mut Raster) {
        out.px.fill(0);
        let to = to.min(self.layers.len());
        for l in &self.layers[from.min(self.layers.len())..to] {
            if l.visible {
                composite::over_layer(out, l);
            }
        }
    }

    /// 按行区间合成（渐进全量刷新用）：只处理 y0..y1 行
    pub fn composite_region_into(
        &self,
        from: usize,
        to: usize,
        out: &mut Raster,
        y0: u32,
        y1: u32,
    ) {
        let y1 = y1.min(self.h);
        let y0 = y0.min(y1);
        if y1 <= y0 {
            return;
        }
        // 区间清零
        let stride = self.w as usize * 4;
        for y in y0..y1 {
            let start = y as usize * stride;
            out.px[start..start + stride].fill(0);
        }
        let to = to.min(self.layers.len());
        for l in &self.layers[from.min(self.layers.len())..to] {
            if l.visible {
                composite::over_layer_region(out, l, 0, y0, self.w, y1);
            }
        }
    }

    /// 降采样合成进缩小缓冲（out 为缩小网格，按整数倍最近邻采样；笔画低分辨率预览用）
    pub fn composite_range_scaled_into(
        &self,
        from: usize,
        to: usize,
        out: &mut Raster,
        rx: u32,
        ry: u32,
    ) {
        out.px.fill(0);
        let to = to.min(self.layers.len());
        for l in &self.layers[from.min(self.layers.len())..to] {
            if l.visible {
                composite::over_raster_sampled(
                    out,
                    &l.raster,
                    l.blend,
                    l.opacity,
                    l.mask.as_ref(),
                    rx,
                    ry,
                );
            }
        }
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

    /// 图层缩略图（等比例缩小到 max_side 内，盒式平均，反映蒙版）
    pub fn layer_thumbnail(&self, idx: usize, max_side: u32) -> Option<(u32, u32, Vec<u8>)> {
        let l = self.layers.get(idx)?;
        let mut r = l.raster.clone();
        if let Some(m) = &l.mask {
            for i in (0..r.px.len()).step_by(4) {
                r.px[i + 3] = (r.px[i + 3] as u32 * m.data[i / 4] as u32 / 255) as u8;
            }
        }
        downscale(&r, max_side)
    }

    // ---------- 裁剪 / 画布调整 ----------

    /// 裁剪文档到 (x, y, w, h)（图层、蒙版、选区同步裁剪）
    pub fn crop(&mut self, x: u32, y: u32, w: u32, h: u32) -> bool {
        if w == 0 || h == 0 {
            return false;
        }
        for l in self.layers.iter_mut() {
            l.raster = crop_raster(&l.raster, x, y, w, h);
            if let Some(m) = l.mask.as_mut() {
                *m = crop_mask(m, x, y, w, h);
            }
        }
        self.selection = crop_mask(&self.selection, x, y, w, h);
        self.w = w;
        self.h = h;
        true
    }

    /// 调整画布大小：anchor 0=左上 1=上中 2=右上 3=左中 4=中心 5=右中 6=左下 7=下中 8=右下
    pub fn resize_canvas(&mut self, w: u32, h: u32, anchor: u32) -> bool {
        if w == 0 || h == 0 || w > 16384 || h > 16384 {
            return false;
        }
        let ax = (anchor % 3) as i64; // 0 左 1 中 2 右
        let ay = (anchor / 3) as i64; // 0 上 1 中 2 下
        let dx = match ax {
            0 => 0,
            1 => (w as i64 - self.w as i64) / 2,
            _ => w as i64 - self.w as i64,
        };
        let dy = match ay {
            0 => 0,
            1 => (h as i64 - self.h as i64) / 2,
            _ => h as i64 - self.h as i64,
        };
        for l in self.layers.iter_mut() {
            let mut nr = Raster::new(w, h);
            blit(&mut nr, &l.raster, dx, dy);
            l.raster = nr;
            if let Some(m) = l.mask.as_mut() {
                let mut nm = Mask::new(w, h);
                blit_mask(&mut nm, m, dx, dy);
                *m = nm;
            }
        }
        let mut ns = Mask::new(w, h);
        blit_mask(&mut ns, &self.selection, dx, dy);
        self.selection = ns;
        self.w = w;
        self.h = h;
        true
    }
    /// 整幅翻转（水平/垂直）：图层、蒙版、选区同步
    pub fn flip_document(&mut self, horizontal: bool) {
        for l in self.layers.iter_mut() {
            if horizontal {
                crate::transform::flip_h(&mut l.raster);
                if let Some(m) = l.mask.as_mut() {
                    crate::transform::flip_mask_h(m);
                }
            } else {
                crate::transform::flip_v(&mut l.raster);
                if let Some(m) = l.mask.as_mut() {
                    crate::transform::flip_mask_v(m);
                }
            }
        }
        if horizontal {
            crate::transform::flip_mask_h(&mut self.selection);
        } else {
            crate::transform::flip_mask_v(&mut self.selection);
        }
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

/// 带偏移的位图贴放（负偏移自动裁剪源区域）
fn blit(dst: &mut Raster, src: &Raster, dx: i64, dy: i64) {
    for sy in 0..src.h as i64 {
        for sx in 0..src.w as i64 {
            let nx = sx + dx;
            let ny = sy + dy;
            if nx >= 0 && ny >= 0 && (nx as u32) < dst.w && (ny as u32) < dst.h {
                dst.set(nx as u32, ny as u32, src.get(sx as u32, sy as u32));
            }
        }
    }
}

/// 掩码裁剪
fn crop_raster(r: &Raster, x: u32, y: u32, w: u32, h: u32) -> Raster {
    let mut out = Raster::new(w, h);
    for j in 0..h {
        for i in 0..w {
            let sx = x + i;
            let sy = y + j;
            if sx < r.w && sy < r.h {
                out.set(i, j, r.get(sx, sy));
            }
        }
    }
    out
}

fn crop_mask(m: &Mask, x: u32, y: u32, w: u32, h: u32) -> Mask {
    let mut out = Mask::new(w, h);
    for j in 0..h {
        for i in 0..w {
            let sx = x + i;
            let sy = y + j;
            if sx < m.w && sy < m.h {
                out.set(i, j, m.get(sx, sy));
            }
        }
    }
    out
}

/// 掩码贴放
fn blit_mask(dst: &mut Mask, src: &Mask, dx: i64, dy: i64) {
    for sy in 0..src.h as i64 {
        for sx in 0..src.w as i64 {
            let nx = sx + dx;
            let ny = sy + dy;
            if nx >= 0 && ny >= 0 && (nx as u32) < dst.w && (ny as u32) < dst.h {
                dst.set(nx as u32, ny as u32, src.get(sx as u32, sy as u32));
            }
        }
    }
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

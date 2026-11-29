//! RGBA8 位图缓冲：像素存储、填充、RLE 压缩（历史快照用）

use serde::{Deserialize, Serialize};

use crate::types::Rgba;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Raster {
    pub w: u32,
    pub h: u32,
    /// RGBA8，长度 = w*h*4，非预乘 alpha
    pub px: Vec<u8>,
}

impl Raster {
    pub fn new(w: u32, h: u32) -> Self {
        Self {
            w,
            h,
            px: vec![0u8; (w as usize) * (h as usize) * 4],
        }
    }

    pub fn filled(w: u32, h: u32, c: Rgba) -> Self {
        let mut r = Self::new(w, h);
        r.fill(c);
        r
    }

    pub fn from_px(w: u32, h: u32, px: Vec<u8>) -> Option<Self> {
        if px.len() == (w as usize) * (h as usize) * 4 {
            Some(Self { w, h, px })
        } else {
            None
        }
    }

    #[inline]
    pub fn idx(&self, x: u32, y: u32) -> usize {
        ((y as usize) * (self.w as usize) + (x as usize)) * 4
    }

    #[inline]
    pub fn get(&self, x: u32, y: u32) -> Rgba {
        let i = self.idx(x, y);
        Rgba::new(self.px[i], self.px[i + 1], self.px[i + 2], self.px[i + 3])
    }

    #[inline]
    pub fn set(&mut self, x: u32, y: u32, c: Rgba) {
        let i = self.idx(x, y);
        self.px[i] = c.r;
        self.px[i + 1] = c.g;
        self.px[i + 2] = c.b;
        self.px[i + 3] = c.a;
    }

    /// 采样（带边界截断），供模糊等滤镜用
    #[inline]
    pub fn get_clamped(&self, x: i64, y: i64) -> Rgba {
        let x = x.clamp(0, self.w as i64 - 1) as u32;
        let y = y.clamp(0, self.h as i64 - 1) as u32;
        self.get(x, y)
    }

    pub fn fill(&mut self, c: Rgba) {
        for chunk in self.px.chunks_exact_mut(4) {
            chunk[0] = c.r;
            chunk[1] = c.g;
            chunk[2] = c.b;
            chunk[3] = c.a;
        }
    }

    pub fn clear(&mut self) {
        self.px.fill(0);
    }

    pub fn bytes(&self) -> &[u8] {
        &self.px
    }

    /// RLE 编码：8 字节头（w,h）+ 运行块。
    /// 令牌字节 < 128 → 后续 (t+1) 个像素（每像素 4 字节，字面量）；
    /// 令牌字节 >= 128 → 后续 1 个像素，重复 (t-127) 次。
    pub fn encode_rle(&self) -> Vec<u8> {
        // 稀疏内容（笔迹差分）实际输出很小：初始容量保守，按需增长
        let cap = (self.px.len() / 8 + 64).min(1 << 20);
        let mut out = Vec::with_capacity(cap);
        out.extend_from_slice(&self.w.to_le_bytes());
        out.extend_from_slice(&self.h.to_le_bytes());
        let mut i = 0usize;
        let n = self.px.len() / 4;
        while i < n {
            // 找重复运行
            let p = &self.px[i * 4..i * 4 + 4];
            let mut run = 1usize;
            while run < 127 && i + run < n {
                let q = &self.px[(i + run) * 4..(i + run) * 4 + 4];
                if q == p {
                    run += 1;
                } else {
                    break;
                }
            }
            if run >= 3 {
                out.push(0x80 | (run as u8 - 1));
                out.extend_from_slice(p);
                i += run;
            } else {
                // 字面量运行
                let mut lit = 1usize;
                let mut j = i + 1;
                while lit < 128 && j < n {
                    let q = &self.px[j * 4..j * 4 + 4];
                    let repeated = if j + 1 < n {
                        &self.px[(j + 1) * 4..(j + 1) * 4 + 4] == q
                    } else {
                        false
                    };
                    if repeated {
                        break;
                    }
                    lit += 1;
                    j += 1;
                }
                out.push(lit as u8 - 1);
                out.extend_from_slice(&self.px[i * 4..(i + lit) * 4]);
                i += lit;
            }
        }
        out
    }

    /// RLE 解码进已有缓冲（对应 encode_rle），失败返回 false
    pub fn decode_rle_into(data: &[u8], out: &mut Self) -> bool {
        if data.len() < 8 {
            return false;
        }
        let w = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
        let h = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
        let total = match (w as usize).checked_mul(h as usize).and_then(|t| t.checked_mul(4)) {
            Some(t) => t,
            None => return false,
        };
        if out.px.len() != total {
            return false;
        }
        out.w = w;
        out.h = h;
        let mut pos = 0usize;
        let mut i = 8usize;
        while pos < total && i < data.len() {
            let t = data[i];
            i += 1;
            if t >= 0x80 {
                let run = (t - 0x80) as usize + 1;
                if i + 4 > data.len() || pos + run * 4 > total {
                    return false;
                }
                let p = &data[i..i + 4];
                for _ in 0..run {
                    out.px[pos..pos + 4].copy_from_slice(p);
                    pos += 4;
                }
                i += 4;
            } else {
                let lit = t as usize + 1;
                if i + lit * 4 > data.len() || pos + lit * 4 > total {
                    return false;
                }
                out.px[pos..pos + lit * 4].copy_from_slice(&data[i..i + lit * 4]);
                pos += lit * 4;
                i += lit * 4;
            }
        }
        pos == total
    }

    /// RLE 解码（对应 encode_rle），失败返回 None
    pub fn decode_rle(data: &[u8]) -> Option<Self> {
        if data.len() < 8 {
            return None;
        }
        let w = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
        let h = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
        let total = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
        let mut r = Self {
            w,
            h,
            px: Vec::with_capacity(total),
        };
        r.px.resize(total, 0);
        if Self::decode_rle_into(data, &mut r) {
            Some(r)
        } else {
            None
        }
    }
}

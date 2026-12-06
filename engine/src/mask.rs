//! 选区掩码：w*h 个字节，非 0 表示选中

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Mask {
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

impl Mask {
    pub fn new(w: u32, h: u32) -> Self {
        Self {
            w,
            h,
            data: vec![0u8; (w as usize) * (h as usize)],
        }
    }

    pub fn filled(w: u32, h: u32, v: u8) -> Self {
        Self {
            w,
            h,
            data: vec![v; (w as usize) * (h as usize)],
        }
    }

    #[inline]
    pub fn idx(&self, x: u32, y: u32) -> usize {
        (y as usize) * (self.w as usize) + (x as usize)
    }

    #[inline]
    pub fn get(&self, x: u32, y: u32) -> bool {
        self.data[self.idx(x, y)] != 0
    }

    /// 灰度值（0..255，羽化后中间值参与合成 alpha 计算）
    #[inline]
    pub fn value(&self, x: u32, y: u32) -> u8 {
        self.data[self.idx(x, y)]
    }

    #[inline]
    pub fn set(&mut self, x: u32, y: u32, v: bool) {
        let i = self.idx(x, y);
        self.data[i] = if v { 255 } else { 0 };
    }

    pub fn clear(&mut self) {
        self.data.fill(0);
    }

    pub fn set_all(&mut self) {
        self.data.fill(255);
    }

    pub fn invert(&mut self) {
        for v in self.data.iter_mut() {
            *v = if *v == 0 { 255 } else { 0 };
        }
    }

    /// 选区包围盒，无选区时返回 None
    pub fn bounds(&self) -> Option<(u32, u32, u32, u32)> {
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (self.w, self.h, 0u32, 0u32);
        let mut any = false;
        for y in 0..self.h {
            for x in 0..self.w {
                if self.get(x, y) {
                    any = true;
                    if x < min_x {
                        min_x = x;
                    }
                    if y < min_y {
                        min_y = y;
                    }
                    if x > max_x {
                        max_x = x;
                    }
                    if y > max_y {
                        max_y = y;
                    }
                }
            }
        }
        if any {
            Some((min_x, min_y, max_x, max_y))
        } else {
            None
        }
    }

    pub fn any(&self) -> bool {
        self.data.iter().any(|&v| v != 0)
    }
}

/// Grayscale RLE encode: [count(1)=1..127 repeat | 0x80|count literal]
pub fn encode_rle_bytes(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() / 4 + 16);
    let mut i = 0usize;
    let n = data.len();
    while i < n {
        let v = data[i];
        let mut run = 1usize;
        while run < 127 && i + run < n && data[i + run] == v {
            run += 1;
        }
        if run > 1 {
            out.push(run as u8);
            out.push(v);
            i += run;
        } else {
            let start = i;
            i += 1;
            while i < n && (i - start) < 127 && (i + 1 >= n || data[i] != data[i + 1]) {
                i += 1;
            }
            let len = i - start;
            out.push(0x80 | len as u8);
            out.extend_from_slice(&data[start..i]);
        }
    }
    out
}

/// Grayscale RLE decode
pub fn decode_rle_bytes(data: &[u8], out: &mut [u8]) -> bool {
    let mut pos = 0usize;
    let mut i = 0usize;
    while i < data.len() && pos < out.len() {
        let c = data[i];
        i += 1;
        if c & 0x80 == 0 {
            let run = c as usize;
            if i >= data.len() {
                return false;
            }
            let v = data[i];
            i += 1;
            for _ in 0..run {
                if pos >= out.len() {
                    break;
                }
                out[pos] = v;
                pos += 1;
            }
        } else {
            let len = (c & 0x7f) as usize;
            if i + len > data.len() {
                return false;
            }
            let end = (pos + len).min(out.len());
            out[pos..end].copy_from_slice(&data[i..i + (end - pos)]);
            pos = end;
            i += len;
        }
    }
    pos == out.len()
}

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

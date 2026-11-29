//! WASM / 原生 ABI 导出层
//!
//! 约定：
//! - 引擎句柄为 u32（0 = 无效）
//! - 所有指针/长度均为 u32
//! - 可变长度返回：`out` 参数指向 16 字节槽位 [len: u32][ptr: u32][w: u32][h: u32]，
//!   槽位由前端用 mya_alloc 分配；返回的 ptr 指向引擎内部可复用缓冲，
//!   前端必须在下一次引擎调用前消费完毕（不调用 mya_free）。
//! - 输入缓冲（文件字节/笔迹点/字符串）由前端用 mya_alloc 分配，用毕 mya_free。
//! - 字符串一律 UTF-8。

use std::collections::HashMap;
use std::sync::Mutex;

use crate::brush::{self, BrushParams, BrushPoint};
use crate::codec;
use crate::composite;
use crate::document::{text_meta_json, Document};
use crate::fill;
use crate::filters;
use crate::layer::TextMeta;
use crate::mask::Mask;
use crate::raster::Raster;
use crate::selection::{self, SelMode};
use crate::shape;
use crate::transform;
use crate::types::{BlendMode, Rgba};
use crate::Engine;

/// 文档内容变化 → 版本号 +1，复合缓存失效（缓存光栅归还复用池）
fn bump(eng: &mut Engine) {
    eng.doc_version = eng.doc_version.wrapping_add(1);
    if let Some((_, _, b, a)) = eng.comp_cache.take() {
        put_raster(&mut eng.raster_pool, b);
        put_raster(&mut eng.raster_pool, a);
    }
}

/// 从复用池取光栅（尺寸匹配则复用并清零）
fn take_raster(pool: &mut Vec<Raster>, w: u32, h: u32) -> Raster {
    if let Some(i) = pool.iter().position(|r| r.w == w && r.h == h) {
        let mut r = pool.swap_remove(i);
        r.px.fill(0);
        r
    } else {
        Raster::new(w, h)
    }
}

/// 归还光栅到复用池（总预算 160MB，超出丢最旧；兼容 32 位渲染器 2GB 上限）
fn put_raster(pool: &mut Vec<Raster>, r: Raster) {
    if r.w == 0 || r.h == 0 {
        return;
    }
    let mut total: usize = pool.iter().map(|x| x.px.len()).sum();
    while !pool.is_empty() && total + r.px.len() > 160 * 1024 * 1024 {
        total -= pool[0].px.len();
        pool.remove(0);
    }
    pool.push(r);
}

/// 确保复合拆分缓存有效（笔迹开始前调用，一次性成本）
fn ensure_comp_cache(eng: &mut Engine, idx: u32) {
    let ok = match &eng.comp_cache {
        Some((v, i, _, _)) => *v == eng.doc_version && *i == idx,
        None => false,
    };
    if !ok {
        let idx = (idx as usize).min(eng.doc.layers.len().saturating_sub(1));
        if let Some((_, _, b, a)) = eng.comp_cache.take() {
            put_raster(&mut eng.raster_pool, b);
            put_raster(&mut eng.raster_pool, a);
        }
        let (w, h) = (eng.doc.w, eng.doc.h);
        let mut base = take_raster(&mut eng.raster_pool, w, h);
        eng.doc.composite_range_into(0, idx, &mut base);
        let mut above = take_raster(&mut eng.raster_pool, w, h);
        eng.doc
            .composite_range_into(idx + 1, eng.doc.layers.len(), &mut above);
        eng.comp_cache = Some((eng.doc_version, idx as u32, base, above));
    }
}

// ================= 引擎注册表 =================

static ENGINES: Mutex<Option<HashMap<u32, Engine>>> = Mutex::new(None);
static NEXT_ID: Mutex<u32> = Mutex::new(1);

fn with_engine<R>(e: u32, f: impl FnOnce(&mut Engine) -> R) -> Option<R> {
    let mut g = ENGINES.lock().unwrap();
    let map = g.get_or_insert_with(HashMap::new);
    map.get_mut(&e).map(f)
}

// ================= 前端分配内存（输入缓冲/输出槽位） =================

const CHUNK_SIZE: usize = 64 * 1024 * 1024;

struct Arena {
    /// 64MB 分块（分块不会移动，指针稳定）
    chunks: Vec<Box<[u8]>>,
    bump_chunk: usize,
    bump_off: usize,
    /// 空闲块 (ptr, size)，按 ptr 升序维护
    free: Vec<(usize, usize)>,
}

static ARENA: Mutex<Option<Arena>> = Mutex::new(None);

fn with_arena<R>(f: impl FnOnce(&mut Arena) -> R) -> R {
    let mut g = ARENA.lock().unwrap();
    let a = g.get_or_insert_with(|| Arena {
        chunks: Vec::new(),
        bump_chunk: 0,
        bump_off: 0,
        free: Vec::new(),
    });
    f(a)
}

impl Arena {
    fn alloc(&mut self, size: usize) -> u32 {
        let size = size.max(1);
        // 1) 空闲块 first-fit
        if let Some(i) = self.free.iter().position(|(_, s)| *s >= size) {
            let (ptr, blk) = self.free.remove(i);
            if blk > size + 8 {
                let rem = (ptr + size, blk - size);
                let pos = self.free.partition_point(|(p, _)| *p < rem.0);
                self.free.insert(pos, rem);
            }
            return ptr as u32;
        }
        // 2) bump 分配（分块推进，地址 = 块真实指针 + 偏移）
        loop {
            if self.bump_chunk >= self.chunks.len() {
                // 新分块：OOM 时优雅失败（返回 0）
                let mut v: Vec<u8> = Vec::new();
                if v.try_reserve_exact(CHUNK_SIZE).is_err() {
                    return 0;
                }
                v.resize(CHUNK_SIZE, 0);
                self.chunks.push(v.into_boxed_slice());
                self.bump_off = 0;
            }
            let room = CHUNK_SIZE - self.bump_off;
            if room >= size {
                let ptr = self.chunks[self.bump_chunk].as_ptr() as usize + self.bump_off;
                self.bump_off += size;
                return ptr as u32;
            }
            self.bump_chunk += 1;
            self.bump_off = 0;
        }
    }

    fn free(&mut self, ptr: usize, size: usize) {
        let size = size.max(1);
        let mut start = ptr;
        let mut end = ptr + size;
        let mut i = 0;
        while i < self.free.len() {
            let (p, s) = self.free[i];
            let pe = p + s;
            if pe == start {
                start = p;
                self.free.remove(i);
                continue;
            }
            if end == p {
                end = pe;
                self.free.remove(i);
                continue;
            }
            if p > end {
                break;
            }
            i += 1;
        }
        let pos = self.free.partition_point(|(p, _)| *p < start);
        self.free.insert(pos, (start, end - start));
    }
}

#[no_mangle]
pub extern "C" fn mya_alloc(size: u32) -> u32 {
    with_arena(|a| a.alloc(size as usize))
}

#[no_mangle]
pub extern "C" fn mya_free(ptr: u32, size: u32) {
    if ptr == 0 {
        return;
    }
    with_arena(|a| a.free(ptr as usize, size as usize));
}

// ================= 不安全读写辅助 =================

#[inline]
unsafe fn slice_at<'a>(ptr: u32, len: u32) -> &'a [u8] {
    std::slice::from_raw_parts(ptr as *const u8, len as usize)
}

#[inline]
unsafe fn f32_at<'a>(ptr: u32, len: u32) -> &'a [f32] {
    std::slice::from_raw_parts(ptr as *const f32, len as usize)
}

#[inline]
unsafe fn write_u32(ptr: u32, v: u32) {
    (ptr as *mut u32).write_unaligned(v);
}

/// 输出槽位写入 [len][ptr]
unsafe fn write_out(out: u32, len: usize, ptr: u32) {
    write_u32(out, len as u32);
    write_u32(out + 4, ptr);
}

/// 输出槽位写入 [w][h][len][ptr]
unsafe fn write_out_wh(out: u32, w: u32, h: u32, len: usize, ptr: u32) {
    write_u32(out, w);
    write_u32(out + 4, h);
    write_u32(out + 8, len as u32);
    write_u32(out + 12, ptr);
}

fn read_str(ptr: u32, len: u32) -> String {
    if ptr == 0 || len == 0 {
        return String::new();
    }
    let bytes = unsafe { slice_at(ptr, len) };
    String::from_utf8_lossy(bytes).into_owned()
}

/// 把外来像素贴到目标位图 (0,0) 处（超出部分裁剪）
fn blit_into(dst: &mut Raster, w: u32, h: u32, px: &[u8]) {
    let cw = w.min(dst.w);
    let ch = h.min(dst.h);
    for y in 0..ch {
        for x in 0..cw {
            let si = ((y * w + x) * 4) as usize;
            let di = dst.idx(x, y);
            dst.px[di..di + 4].copy_from_slice(&px[si..si + 4]);
        }
    }
}

// ================= 基础 =================

#[no_mangle]
pub extern "C" fn mya_version() -> u32 {
    0x0001_0000
}

#[no_mangle]
pub extern "C" fn mya_create(w: u32, h: u32, background: u32) -> u32 {
    if w == 0 || h == 0 || w > 16384 || h > 16384 {
        return 0;
    }
    let mut g = ENGINES.lock().unwrap();
    let map = g.get_or_insert_with(HashMap::new);
    let id = {
        let mut n = NEXT_ID.lock().unwrap();
        let id = *n;
        *n = n.wrapping_add(1).max(1);
        id
    };
    map.insert(id, Engine::new(w, h, Rgba::from_u32(background)));
    id
}

#[no_mangle]
pub extern "C" fn mya_create_from_image(ptr: u32, len: u32) -> u32 {
    if ptr == 0 || len == 0 {
        return 0;
    }
    let bytes = unsafe { slice_at(ptr, len) };
    let Some((w, h, px)) = codec::decode_image(bytes) else {
        return 0;
    };
    let id = mya_create(w, h, 0);
    if id == 0 {
        return 0;
    }
    let _ = with_engine(id, |eng| {
        if let Some(l) = eng.doc.layers.first_mut() {
            if let Some(r) = Raster::from_px(w, h, px) {
                l.raster = r;
            }
        }
    });
    id
}

#[no_mangle]
pub extern "C" fn mya_destroy(e: u32) {
    let mut g = ENGINES.lock().unwrap();
    if let Some(map) = g.as_mut() {
        map.remove(&e);
    }
}

#[no_mangle]
pub extern "C" fn mya_doc_size(e: u32, out: u32) -> u32 {
    match with_engine(e, |eng| (eng.doc.w, eng.doc.h)) {
        Some((w, h)) => {
            unsafe {
                write_u32(out, w);
                write_u32(out + 4, h);
            }
            1
        }
        None => 0,
    }
}

// ================= 图层 =================

#[no_mangle]
pub extern "C" fn mya_layer_count(e: u32) -> u32 {
    with_engine(e, |eng| eng.doc.layers.len() as u32).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_add_layer(e: u32, name_ptr: u32, name_len: u32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        let name = read_str(name_ptr, name_len);
        let name = if name.is_empty() {
            format!("图层 {}", eng.doc.layers.len() + 1)
        } else {
            name
        };
        eng.doc.add_raster_layer(name) as u32
    })
    .unwrap_or(u32::MAX)
}

#[allow(clippy::too_many_arguments)]
#[no_mangle]
pub extern "C" fn mya_add_text_layer(
    e: u32,
    name_ptr: u32,
    name_len: u32,
    text_ptr: u32,
    text_len: u32,
    family_ptr: u32,
    family_len: u32,
    font_size: f32,
    color: u32,
    x: f32,
    y: f32,
    px_ptr: u32,
    px_len: u32,
    w: u32,
    h: u32,
) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        let meta = TextMeta {
            text: read_str(text_ptr, text_len),
            font_family: read_str(family_ptr, family_len),
            font_size,
            color: Rgba::from_u32(color),
            x,
            y,
        };
        let name = read_str(name_ptr, name_len);
        let name = if name.is_empty() {
            let mut t = meta.text.clone();
            if t.is_empty() {
                t = String::from("文本");
            }
            t
        } else {
            name
        };
        let raster = if px_ptr != 0 && px_len > 0 {
            let bytes = unsafe { slice_at(px_ptr, px_len) };
            Raster::from_px(w, h, bytes.to_vec()).unwrap_or_else(|| Raster::new(w, h))
        } else {
            Raster::new(w, h)
        };
        eng.doc.add_text_layer(name, meta, raster) as u32
    })
    .unwrap_or(u32::MAX)
}

#[allow(clippy::too_many_arguments)]
#[no_mangle]
pub extern "C" fn mya_update_text_layer(
    e: u32,
    idx: u32,
    text_ptr: u32,
    text_len: u32,
    family_ptr: u32,
    family_len: u32,
    font_size: f32,
    color: u32,
    x: f32,
    y: f32,
    px_ptr: u32,
    px_len: u32,
    w: u32,
    h: u32,
) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        let meta = TextMeta {
            text: read_str(text_ptr, text_len),
            font_family: read_str(family_ptr, family_len),
            font_size,
            color: Rgba::from_u32(color),
            x,
            y,
        };
        let raster = if px_ptr != 0 && px_len > 0 {
            let bytes = unsafe { slice_at(px_ptr, px_len) };
            Raster::from_px(w, h, bytes.to_vec()).unwrap_or_else(|| Raster::new(w, h))
        } else {
            Raster::new(w, h)
        };
        if eng.doc.update_text_layer(idx as usize, meta, raster) {
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_delete_layer(e: u32, idx: u32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        if eng.doc.delete_layer(idx as usize) {
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_move_layer(e: u32, from: u32, to: u32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        if eng.doc.move_layer(from as usize, to as usize) {
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_duplicate_layer(e: u32, idx: u32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        eng.doc.duplicate_layer(idx as usize).map(|i| i as u32).unwrap_or(u32::MAX)
    })
    .unwrap_or(u32::MAX)
}

#[no_mangle]
pub extern "C" fn mya_merge_down(e: u32, idx: u32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        if eng.doc.merge_down(idx as usize) {
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_flatten(e: u32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        eng.doc.flatten();
        1
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_layer_visible(e: u32, idx: u32) -> u32 {
    with_engine(e, |eng| {
        eng.doc
            .layers
            .get(idx as usize)
            .map(|l| l.visible as u32)
            .unwrap_or(0)
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_set_layer_visible(e: u32, idx: u32, v: u32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        if let Some(l) = eng.doc.layers.get_mut(idx as usize) {
            l.visible = v != 0;
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_layer_opacity(e: u32, idx: u32) -> f32 {
    with_engine(e, |eng| {
        eng.doc
            .layers
            .get(idx as usize)
            .map(|l| l.opacity)
            .unwrap_or(1.0)
    })
    .unwrap_or(1.0)
}

#[no_mangle]
pub extern "C" fn mya_set_layer_opacity(e: u32, idx: u32, o: f32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        if let Some(l) = eng.doc.layers.get_mut(idx as usize) {
            l.opacity = o.clamp(0.0, 1.0);
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_layer_blend(e: u32, idx: u32) -> u32 {
    with_engine(e, |eng| {
        eng.doc
            .layers
            .get(idx as usize)
            .map(|l| l.blend.to_u8() as u32)
            .unwrap_or(0)
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_set_layer_blend(e: u32, idx: u32, b: u32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        if let Some(l) = eng.doc.layers.get_mut(idx as usize) {
            l.blend = BlendMode::from_u8(b as u8);
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_set_layer_name(e: u32, idx: u32, name_ptr: u32, name_len: u32) -> u32 {
    with_engine(e, |eng| {
        if let Some(l) = eng.doc.layers.get_mut(idx as usize) {
            l.name = read_str(name_ptr, name_len);
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_layer_name(e: u32, idx: u32, out: u32) -> u32 {
    match with_engine(e, |eng| {
        let name = eng
            .doc
            .layers
            .get(idx as usize)
            .map(|l| l.name.clone())
            .unwrap_or_default();
        eng.out_bytes = name.into_bytes();
        (eng.out_bytes.len(), eng.out_bytes.as_ptr() as u32)
    }) {
        Some((len, ptr)) => {
            unsafe { write_out(out, len, ptr) };
            1
        }
        None => 0,
    }
}

#[no_mangle]
pub extern "C" fn mya_layer_is_text(e: u32, idx: u32) -> u32 {
    with_engine(e, |eng| {
        eng.doc
            .layers
            .get(idx as usize)
            .map(|l| l.text.is_some() as u32)
            .unwrap_or(0)
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_layer_text_meta(e: u32, idx: u32, out: u32) -> u32 {
    match with_engine(e, |eng| {
        let s = eng
            .doc
            .layers
            .get(idx as usize)
            .map(text_meta_json)
            .unwrap_or_default();
        eng.out_bytes = s.into_bytes();
        (eng.out_bytes.len(), eng.out_bytes.as_ptr() as u32)
    }) {
        Some((len, ptr)) => {
            unsafe { write_out(out, len, ptr) };
            1
        }
        None => 0,
    }
}

#[no_mangle]
pub extern "C" fn mya_get_layer_rgba(e: u32, idx: u32, out: u32) -> u32 {
    match with_engine(e, |eng| {
        if let Some(l) = eng.doc.layers.get(idx as usize) {
            eng.out_layer = l.raster.clone();
            Some((eng.out_layer.px.len(), eng.out_layer.px.as_ptr() as u32))
        } else {
            None
        }
    }) {
        Some(Some((len, ptr))) => {
            unsafe { write_out(out, len, ptr) };
            1
        }
        _ => 0,
    }
}

#[no_mangle]
pub extern "C" fn mya_set_layer_rgba(e: u32, idx: u32, ptr: u32, len: u32) -> u32 {
    with_engine(e, |eng| {
        if let Some(l) = eng.doc.layers.get_mut(idx as usize) {
            let bytes = unsafe { slice_at(ptr, len) };
            if bytes.len() == l.raster.px.len() {
                l.raster.px.copy_from_slice(bytes);
                bump(eng);
                1
            } else {
                0
            }
        } else {
            0
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_clear_layer(e: u32, idx: u32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        if eng.doc.clear_layer(idx as usize) {
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_layer_thumbnail(e: u32, idx: u32, max_side: u32, out: u32) -> u32 {
    match with_engine(e, |eng| {
        let t = eng.doc.layer_thumbnail(idx as usize, max_side.max(16).min(512))?;
        eng.out_thumb = Some(t);
        let (w, h, px) = eng.out_thumb.as_ref()?;
        Some((*w, *h, px.len(), px.as_ptr() as u32))
    }) {
        Some(Some((w, h, len, ptr))) => {
            unsafe { write_out_wh(out, w, h, len, ptr) };
            1
        }
        _ => 0,
    }
}

#[no_mangle]
pub extern "C" fn mya_composite(e: u32, out: u32) -> u32 {
    match with_engine(e, |eng| {
        // 用拆分缓存：底层 ⊕ 活动层 ⊕ 上层，笔画期间避免全图重合成（缓冲走复用池）
        let result = match &eng.comp_cache {
            Some((v, idx, base, above)) if *v == eng.doc_version => {
                let mut o = take_raster(&mut eng.raster_pool, eng.doc.w, eng.doc.h);
                o.px.copy_from_slice(&base.px);
                if let Some(l) = eng.doc.layers.get(*idx as usize) {
                    if l.visible {
                        composite::over_layer(&mut o, l);
                    }
                }
                composite::over_raster(&mut o, above, BlendMode::Normal, 1.0, None);
                o
            }
            _ => {
                let mut r = take_raster(&mut eng.raster_pool, eng.doc.w, eng.doc.h);
                eng.doc.composite_range_into(0, eng.doc.layers.len(), &mut r);
                // 无笔迹会话时缓存整幅结果（版本不变即可复用）
                let mut above = take_raster(&mut eng.raster_pool, eng.doc.w, eng.doc.h);
                above.px.copy_from_slice(&r.px);
                let base = take_raster(&mut eng.raster_pool, eng.doc.w, eng.doc.h);
                if let Some((_, _, b, a)) = eng.comp_cache.take() {
                    put_raster(&mut eng.raster_pool, b);
                    put_raster(&mut eng.raster_pool, a);
                }
                eng.comp_cache = Some((eng.doc_version, u32::MAX, base, above));
                r
            }
        };
        let old = std::mem::replace(&mut eng.out_rgba, result);
        put_raster(&mut eng.raster_pool, old);
        (eng.out_rgba.px.len(), eng.out_rgba.px.as_ptr() as u32)
    }) {
        Some((len, ptr)) => {
            unsafe { write_out(out, len, ptr) };
            1
        }
        None => 0,
    }
}

// ================= 画笔 =================

#[no_mangle]
pub extern "C" fn mya_brush_stroke(
    e: u32,
    idx: u32,
    pts_ptr: u32,
    pts_count: u32,
    size: f32,
    hardness: f32,
    opacity: f32,
    color: u32,
    erase: u32,
    pressure_size: u32,
    pressure_opacity: u32,
    pressure_curve: u32,
    tip: u32,
) -> u32 {
    with_engine(e, |eng| {
        let pts = unsafe { f32_at(pts_ptr, pts_count * 5) };
        let mut v: Vec<BrushPoint> = Vec::with_capacity(pts_count as usize);
        for c in pts.chunks_exact(5) {
            v.push(BrushPoint {
                x: c[0],
                y: c[1],
                pressure: c[2],
                tilt_x: c[3],
                tilt_y: c[4],
            });
        }
        if v.is_empty() {
            return 0;
        }
        let p = BrushParams {
            size,
            hardness,
            opacity,
            color: Rgba::from_u32(color),
            erase: erase != 0,
            pressure_size: pressure_size != 0,
            pressure_opacity: pressure_opacity != 0,
            pressure_curve: pressure_curve as u8,
            tip: tip as u8,
        };
        let mask = if eng.doc.sel_active {
            Some(&eng.doc.selection)
        } else {
            None
        };
        if let Some(l) = eng.doc.layers.get_mut(idx as usize) {
            brush::stroke(&mut l.raster, mask, &v, &p);
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

/// 开始笔迹会话（实时预览）：用首批点初始化并盖章
#[no_mangle]
pub extern "C" fn mya_brush_begin(
    e: u32,
    idx: u32,
    pts_ptr: u32,
    pts_count: u32,
    size: f32,
    hardness: f32,
    opacity: f32,
    color: u32,
    erase: u32,
    pressure_size: u32,
    pressure_opacity: u32,
    pressure_curve: u32,
    tip: u32,
) -> u32 {
    with_engine(e, |eng| {
        let pts = unsafe { f32_at(pts_ptr, pts_count * 5) };
        if pts_count == 0 {
            return 0;
        }
        let p = BrushParams {
            size,
            hardness,
            opacity,
            color: Rgba::from_u32(color),
            erase: erase != 0,
            pressure_size: pressure_size != 0,
            pressure_opacity: pressure_opacity != 0,
            pressure_curve: pressure_curve as u8,
            tip: tip as u8,
        };
        let first = BrushPoint {
            x: pts[0],
            y: pts[1],
            pressure: pts[2],
            tilt_x: pts[3],
            tilt_y: pts[4],
        };
        let mut sess = brush::StrokeSession::begin(p, first, eng.brush_image.clone());
        let rest: Vec<BrushPoint> = pts
            .chunks_exact(5)
            .skip(1)
            .map(|c| BrushPoint {
                x: c[0],
                y: c[1],
                pressure: c[2],
                tilt_x: c[3],
                tilt_y: c[4],
            })
            .collect();
        ensure_comp_cache(eng, idx);
        let mask = if eng.doc.sel_active {
            Some(&eng.doc.selection)
        } else {
            None
        };
        let ok = if let Some(l) = eng.doc.layers.get_mut(idx as usize) {
            let m = mask.cloned();
            sess.append(&mut l.raster, m.as_ref(), &rest);
            1
        } else {
            0
        };
        if ok == 1 {
            eng.stroke_session = Some((idx, sess));
        }
        ok
    })
    .unwrap_or(0)
}

/// 笔迹会话：追加路径点（等距盖章）
#[no_mangle]
pub extern "C" fn mya_brush_append(e: u32, pts_ptr: u32, pts_count: u32) -> u32 {
    with_engine(e, |eng| {
        let pts = unsafe { f32_at(pts_ptr, pts_count * 5) };
        let v: Vec<BrushPoint> = pts
            .chunks_exact(5)
            .map(|c| BrushPoint {
                x: c[0],
                y: c[1],
                pressure: c[2],
                tilt_x: c[3],
                tilt_y: c[4],
            })
            .collect();
        let Some((idx, sess)) = eng.stroke_session.as_mut() else {
            return 0;
        };
        let idx = *idx;
        let mask = if eng.doc.sel_active {
            Some(&eng.doc.selection)
        } else {
            None
        };
        if let Some(l) = eng.doc.layers.get_mut(idx as usize) {
            let m = mask.cloned();
            sess.append(&mut l.raster, m.as_ref(), &v);
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

/// 结束笔迹会话（单点补盖章）
#[no_mangle]
pub extern "C" fn mya_brush_end(e: u32) -> u32 {
    with_engine(e, |eng| {
        let Some((idx, sess)) = eng.stroke_session.take() else {
            return 0;
        };
        let mask = if eng.doc.sel_active {
            Some(&eng.doc.selection)
        } else {
            None
        };
        if let Some(l) = eng.doc.layers.get_mut(idx as usize) {
            let m = mask.cloned();
            let mut s = sess;
            s.finish(&mut l.raster, m.as_ref());
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

/// 取消笔迹会话（回滚已应用的像素，不补盖章）
#[no_mangle]
pub extern "C" fn mya_brush_cancel(e: u32) -> u32 {
    with_engine(e, |eng| {
        eng.history.cancel_restore(&mut eng.doc);
        eng.stroke_session = None;
        1
    })
    .unwrap_or(0)
}

/// 设置自定义笔触图像（RGBA，长度 = w*h*4）
#[no_mangle]
pub extern "C" fn mya_brush_set_image(e: u32, ptr: u32, len: u32, w: u32, h: u32) -> u32 {
    with_engine(e, |eng| {
        if w == 0 || h == 0 || w > 1024 || h > 1024 {
            return 0;
        }
        let bytes = unsafe { slice_at(ptr, len) };
        if bytes.len() != (w as usize) * (h as usize) * 4 {
            return 0;
        }
        eng.brush_image = Some((w, h, bytes.to_vec()));
        1
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_brush_clear_image(e: u32) -> u32 {
    with_engine(e, |eng| {
        eng.brush_image = None;
        1
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_brush_has_image(e: u32) -> u32 {
    with_engine(e, |eng| eng.brush_image.is_some() as u32).unwrap_or(0)
}

// ================= 选区 =================

fn sel_refresh(eng: &mut Engine) {
    eng.doc.sel_active = eng.doc.selection.any();
}

#[no_mangle]
pub extern "C" fn mya_sel_active(e: u32) -> u32 {
    with_engine(e, |eng| eng.doc.sel_active as u32).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_sel_set_none(e: u32) -> u32 {
    with_engine(e, |eng| {
        eng.doc.selection.clear();
        eng.doc.sel_active = false;
        1
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_sel_set_all(e: u32) -> u32 {
    with_engine(e, |eng| {
        eng.doc.selection.set_all();
        eng.doc.sel_active = true;
        1
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_sel_invert(e: u32) -> u32 {
    with_engine(e, |eng| {
        eng.doc.selection.invert();
        sel_refresh(eng);
        1
    })
    .unwrap_or(0)
}

/// 选区羽化（radius 像素）
#[no_mangle]
pub extern "C" fn mya_sel_feather(e: u32, radius: f32) -> u32 {
    with_engine(e, |eng| {
        selection::feather(&mut eng.doc.selection, radius);
        sel_refresh(eng);
        1
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_sel_shape(
    e: u32,
    kind: u32,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    mode: u32,
) -> u32 {
    with_engine(e, |eng| {
        selection::shape(
            &mut eng.doc.selection,
            SelMode::from_u8(mode as u8),
            kind,
            x0,
            y0,
            x1,
            y1,
        );
        sel_refresh(eng);
        1
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_sel_lasso(e: u32, pts_ptr: u32, pts_count: u32, mode: u32) -> u32 {
    with_engine(e, |eng| {
        let pts = unsafe { f32_at(pts_ptr, pts_count * 2) };
        let v: Vec<(f32, f32)> = pts.chunks_exact(2).map(|c| (c[0], c[1])).collect();
        selection::lasso(&mut eng.doc.selection, SelMode::from_u8(mode as u8), &v);
        sel_refresh(eng);
        1
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_sel_wand(
    e: u32,
    layer_idx: u32,
    x: f32,
    y: f32,
    tolerance: f32,
    contiguous: u32,
    sample_merged: u32,
) -> u32 {
    with_engine(e, |eng| {
        let src = if sample_merged != 0 {
            eng.refresh_composite().clone()
        } else if let Some(l) = eng.doc.layers.get(layer_idx as usize) {
            l.raster.clone()
        } else {
            return 0;
        };
        let (x, y) = (x.floor() as u32, y.floor() as u32);
        selection::wand(
            &mut eng.doc.selection,
            &src,
            x,
            y,
            tolerance,
            contiguous != 0,
        );
        sel_refresh(eng);
        1
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_sel_mask(e: u32, out: u32) -> u32 {
    match with_engine(e, |eng| {
        eng.out_mask = eng.doc.selection.clone();
        (eng.out_mask.data.len(), eng.out_mask.data.as_ptr() as u32)
    }) {
        Some((len, ptr)) => {
            unsafe { write_out(out, len, ptr) };
            1
        }
        None => 0,
    }
}

#[no_mangle]
pub extern "C" fn mya_sel_clear(e: u32, layer_idx: u32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        if let Some(l) = eng.doc.layers.get_mut(layer_idx as usize) {
            selection::clear_pixels(&mut l.raster, &eng.doc.selection.clone());
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_sel_fill(e: u32, layer_idx: u32, color: u32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        if let Some(l) = eng.doc.layers.get_mut(layer_idx as usize) {
            selection::fill_pixels(&mut l.raster, &eng.doc.selection.clone(), Rgba::from_u32(color));
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

// ================= 滤镜 =================

fn filter_mask(eng: &Engine) -> Option<&crate::mask::Mask> {
    if eng.doc.sel_active {
        Some(&eng.doc.selection)
    } else {
        None
    }
}

#[no_mangle]
pub extern "C" fn mya_filter_bc(e: u32, idx: u32, brightness: f32, contrast: f32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        let m = filter_mask(eng).cloned();
        if let Some(l) = eng.doc.layers.get_mut(idx as usize) {
            filters::brightness_contrast(&mut l.raster, m.as_ref(), brightness, contrast);
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_filter_hsl(e: u32, idx: u32, hue_deg: f32, sat: f32, light: f32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        let m = filter_mask(eng).cloned();
        if let Some(l) = eng.doc.layers.get_mut(idx as usize) {
            filters::hue_saturation(&mut l.raster, m.as_ref(), hue_deg, sat, light);
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_filter_blur(e: u32, idx: u32, radius: f32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        let m = filter_mask(eng).cloned();
        if let Some(l) = eng.doc.layers.get_mut(idx as usize) {
            filters::gaussian_blur(&mut l.raster, m.as_ref(), radius);
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

// ================= 历史 =================

#[no_mangle]
pub extern "C" fn mya_history_begin(e: u32) -> u32 {
    with_engine(e, |eng| {
        eng.history.begin(&eng.doc);
        1
    })
    .unwrap_or(0)
}

/// 单图层快照（画笔/滤镜/属性修改，大文档性能关键）
#[no_mangle]
pub extern "C" fn mya_history_begin_layer(e: u32, idx: u32) -> u32 {
    with_engine(e, |eng| {
        eng.history.begin_layer(&eng.doc, idx as usize);
        1
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_history_commit(e: u32, label_ptr: u32, label_len: u32) -> u32 {
    with_engine(e, |eng| {
        let label = read_str(label_ptr, label_len);
        if eng.history.commit(label, &eng.doc) {
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_history_cancel(e: u32) -> u32 {
    with_engine(e, |eng| {
        eng.history.cancel();
        1
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_history_undo(e: u32) -> u32 {
    with_engine(e, |eng| {
        if eng.history.undo(&mut eng.doc) {
            bump(eng);
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_history_redo(e: u32) -> u32 {
    with_engine(e, |eng| {
        if eng.history.redo(&mut eng.doc) {
            bump(eng);
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_history_can_undo(e: u32) -> u32 {
    with_engine(e, |eng| eng.history.can_undo() as u32).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_history_can_redo(e: u32) -> u32 {
    with_engine(e, |eng| eng.history.can_redo() as u32).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_history_undo_depth(e: u32) -> u32 {
    with_engine(e, |eng| eng.history.undo.len() as u32).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_history_redo_depth(e: u32) -> u32 {
    with_engine(e, |eng| eng.history.redo.len() as u32).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_history_undo_label(e: u32, i: u32, out: u32) -> u32 {
    match with_engine(e, |eng| {
        let label = eng
            .history
            .undo
            .get(i as usize)
            .map(|x| x.label.clone())
            .unwrap_or_default();
        eng.out_bytes = label.into_bytes();
        (eng.out_bytes.len(), eng.out_bytes.as_ptr() as u32)
    }) {
        Some((len, ptr)) => {
            unsafe { write_out(out, len, ptr) };
            1
        }
        None => 0,
    }
}

#[no_mangle]
pub extern "C" fn mya_history_goto(e: u32, target: u32) -> u32 {
    with_engine(e, |eng| {
        if eng.history.goto(&mut eng.doc, target as usize) {
            bump(eng);
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

// ================= 编码 / 文件 =================

#[no_mangle]
pub extern "C" fn mya_encode_png(e: u32, layer_idx: u32, out: u32) -> u32 {
    match with_engine(e, |eng| {
        let bytes = if layer_idx == u32::MAX {
            let r = eng.refresh_composite();
            codec::encode_png(r)
        } else if let Some(l) = eng.doc.layers.get(layer_idx as usize) {
            codec::encode_png(&l.raster)
        } else {
            Vec::new()
        };
        if bytes.is_empty() {
            None
        } else {
            eng.out_bytes = bytes;
            Some((eng.out_bytes.len(), eng.out_bytes.as_ptr() as u32))
        }
    }) {
        Some(Some((len, ptr))) => {
            unsafe { write_out(out, len, ptr) };
            1
        }
        _ => 0,
    }
}

#[no_mangle]
pub extern "C" fn mya_encode_jpeg(e: u32, layer_idx: u32, quality: u32, out: u32) -> u32 {
    match with_engine(e, |eng| {
        let bytes = if layer_idx == u32::MAX {
            let r = eng.refresh_composite();
            codec::encode_jpeg(r, quality as u8)
        } else if let Some(l) = eng.doc.layers.get(layer_idx as usize) {
            codec::encode_jpeg(&l.raster, quality as u8)
        } else {
            Vec::new()
        };
        if bytes.is_empty() {
            None
        } else {
            eng.out_bytes = bytes;
            Some((eng.out_bytes.len(), eng.out_bytes.as_ptr() as u32))
        }
    }) {
        Some(Some((len, ptr))) => {
            unsafe { write_out(out, len, ptr) };
            1
        }
        _ => 0,
    }
}

#[no_mangle]
pub extern "C" fn mya_import_layer(e: u32, name_ptr: u32, name_len: u32) -> u32 {
    with_engine(e, |eng| {
        let Some((w, h, px)) = eng.imported.clone() else {
            return u32::MAX;
        };
        let name = read_str(name_ptr, name_len);
        let name = if name.is_empty() {
            String::from("导入图层")
        } else {
            name
        };
        let idx = eng.doc.add_raster_layer(name);
        if let Some(l) = eng.doc.layers.get_mut(idx) {
            blit_into(&mut l.raster, w, h, &px);
        }
        idx as u32
    })
    .unwrap_or(u32::MAX)
}

#[no_mangle]
pub extern "C" fn mya_import_size(e: u32, out: u32) -> u32 {
    match with_engine(e, |eng| eng.imported.as_ref().map(|(w, h, _)| (*w, *h))) {
        Some(Some((w, h))) => {
            unsafe {
                write_u32(out, w);
                write_u32(out + 4, h);
            }
            1
        }
        _ => 0,
    }
}

#[no_mangle]
pub extern "C" fn mya_project_bytes(e: u32, out: u32) -> u32 {
    match with_engine(e, |eng| {
        eng.out_bytes = eng.doc.to_bytes();
        (eng.out_bytes.len(), eng.out_bytes.as_ptr() as u32)
    }) {
        Some((len, ptr)) => {
            unsafe { write_out(out, len, ptr) };
            1
        }
        None => 0,
    }
}

#[no_mangle]
pub extern "C" fn mya_load_project(e: u32, ptr: u32, len: u32) -> u32 {
    with_engine(e, |eng| {
        let bytes = unsafe { slice_at(ptr, len) };
        if let Some(doc) = Document::from_bytes(bytes) {
            if doc.w == 0 || doc.h == 0 || doc.layers.is_empty() {
                return 0;
            }
            eng.doc = doc;
            eng.reset_buffers();
            // 加载新文档后清空历史，避免撤销回到旧文档状态
            eng.history.clear();
            bump(eng);
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

// 保留入口，避免链接器优化掉（同时便于调试）
#[no_mangle]
pub extern "C" fn mya_engine_size(e: u32) -> u32 {
    with_engine(e, |eng| {
        eng.doc.layers.iter().map(|l| l.raster.px.len() as u64).sum::<u64>() as u32
    })
    .unwrap_or(0)
}

// ================= 形状 =================

#[allow(clippy::too_many_arguments)]
#[no_mangle]
pub extern "C" fn mya_shape(
    e: u32,
    idx: u32,
    kind: u32,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    size: f32,
    hardness: f32,
    opacity: f32,
    stroke_color: u32,
    stroke_on: u32,
    fill_color: u32,
    fill_on: u32,
) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        let m = if eng.doc.sel_active {
            Some(eng.doc.selection.clone())
        } else {
            None
        };
        if let Some(l) = eng.doc.layers.get_mut(idx as usize) {
            shape::draw_shape(
                &mut l.raster,
                m.as_ref(),
                kind,
                x0,
                y0,
                x1,
                y1,
                size,
                hardness,
                opacity,
                Rgba::from_u32(stroke_color),
                stroke_on != 0,
                Rgba::from_u32(fill_color),
                fill_on != 0,
            );
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

// ================= 变换 =================

#[no_mangle]
pub extern "C" fn mya_translate_layer(e: u32, idx: u32, dx: f32, dy: f32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        if let Some(l) = eng.doc.layers.get_mut(idx as usize) {
            transform::translate(&mut l.raster, dx.round() as i64, dy.round() as i64);
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

/// 移动工具增量平移（不失效复合缓存，会话期间高频调用；整数搬移无损）
#[no_mangle]
pub extern "C" fn mya_translate_delta(e: u32, idx: u32, dx: f32, dy: f32) -> u32 {
    with_engine(e, |eng| {
        if let Some(l) = eng.doc.layers.get_mut(idx as usize) {
            transform::translate(&mut l.raster, dx.round() as i64, dy.round() as i64);
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

/// 为实时编辑会话准备复合拆分缓存（移动/画笔共用）
#[no_mangle]
pub extern "C" fn mya_ensure_comp_split(e: u32, idx: u32) -> u32 {
    with_engine(e, |eng| {
        ensure_comp_cache(eng, idx);
        1
    })
    .unwrap_or(0)
}

/// 取消挂起快照并恢复文档（滤镜实时预览取消用）
#[no_mangle]
pub extern "C" fn mya_history_cancel_restore(e: u32) -> u32 {
    with_engine(e, |eng| {
        eng.history.cancel_restore(&mut eng.doc);
        bump(eng);
        1
    })
    .unwrap_or(0)
}

/// 移动工具实时拖动：以原始快照 src 为基准，清空图层后按偏移 (dx,dy) 重贴
#[no_mangle]
pub extern "C" fn mya_shift_layer_from(
    e: u32,
    idx: u32,
    ptr: u32,
    len: u32,
    dx: f32,
    dy: f32,
) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        let Some(l) = eng.doc.layers.get_mut(idx as usize) else {
            return 0;
        };
        let bytes = unsafe { slice_at(ptr, len) };
        if bytes.len() != l.raster.px.len() {
            return 0;
        }
        let src = match Raster::from_px(l.raster.w, l.raster.h, bytes.to_vec()) {
            Some(r) => r,
            None => return 0,
        };
        l.raster.clear();
        let (dx, dy) = (dx.round() as i64, dy.round() as i64);
        for sy in 0..src.h {
            for sx in 0..src.w {
                let nx = sx as i64 + dx;
                let ny = sy as i64 + dy;
                if nx >= 0 && ny >= 0 && (nx as u32) < l.raster.w && (ny as u32) < l.raster.h {
                    l.raster.set(nx as u32, ny as u32, src.get(sx, sy));
                }
            }
        }
        1
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_transform_layer(
    e: u32,
    idx: u32,
    cx: f32,
    cy: f32,
    sx: f32,
    sy: f32,
    rot: f32,
    tx: f32,
    ty: f32,
) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        if let Some(l) = eng.doc.layers.get_mut(idx as usize) {
            transform::transform(&mut l.raster, None, cx, cy, sx, sy, rot, tx, ty);
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

/// 对选区内像素做变换（自由变换选区内容）：先清除旧位置，再从快照采样
#[no_mangle]
pub extern "C" fn mya_transform_selection(
    e: u32,
    idx: u32,
    cx: f32,
    cy: f32,
    sx: f32,
    sy: f32,
    rot: f32,
    tx: f32,
    ty: f32,
) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        let m = eng.doc.selection.clone();
        if let Some(l) = eng.doc.layers.get_mut(idx as usize) {
            let src = l.raster.clone();
            selection::clear_pixels(&mut l.raster, &m);
            transform::transform_with_source(&mut l.raster, &src, Some(&m), cx, cy, sx, sy, rot, tx, ty);
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

// ================= 油漆桶 / 渐变 =================

#[no_mangle]
pub extern "C" fn mya_bucket_fill(
    e: u32,
    idx: u32,
    x: f32,
    y: f32,
    tolerance: f32,
    contiguous: u32,
    color: u32,
) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        let m = if eng.doc.sel_active {
            Some(eng.doc.selection.clone())
        } else {
            None
        };
        if let Some(l) = eng.doc.layers.get_mut(idx as usize) {
            fill::bucket(
                &mut l.raster,
                m.as_ref(),
                x.floor() as u32,
                y.floor() as u32,
                tolerance,
                contiguous != 0,
                Rgba::from_u32(color),
            );
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_gradient(
    e: u32,
    idx: u32,
    kind: u32,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    c0: u32,
    c1: u32,
) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        let m = if eng.doc.sel_active {
            Some(eng.doc.selection.clone())
        } else {
            None
        };
        if let Some(l) = eng.doc.layers.get_mut(idx as usize) {
            fill::gradient(
                &mut l.raster,
                m.as_ref(),
                kind,
                x0,
                y0,
                x1,
                y1,
                Rgba::from_u32(c0),
                Rgba::from_u32(c1),
            );
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

// ================= 更多调整 =================

#[no_mangle]
pub extern "C" fn mya_filter_invert(e: u32, idx: u32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        let m = filter_mask(eng).cloned();
        if let Some(l) = eng.doc.layers.get_mut(idx as usize) {
            filters::invert(&mut l.raster, m.as_ref());
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_filter_desaturate(e: u32, idx: u32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        let m = filter_mask(eng).cloned();
        if let Some(l) = eng.doc.layers.get_mut(idx as usize) {
            filters::desaturate(&mut l.raster, m.as_ref());
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_filter_threshold(e: u32, idx: u32, level: f32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        let m = filter_mask(eng).cloned();
        if let Some(l) = eng.doc.layers.get_mut(idx as usize) {
            filters::threshold(&mut l.raster, m.as_ref(), level);
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_filter_posterize(e: u32, idx: u32, levels: u32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        let m = filter_mask(eng).cloned();
        if let Some(l) = eng.doc.layers.get_mut(idx as usize) {
            filters::posterize(&mut l.raster, m.as_ref(), levels);
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_filter_levels(e: u32, idx: u32, black: f32, white: f32, gamma: f32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        let m = filter_mask(eng).cloned();
        if let Some(l) = eng.doc.layers.get_mut(idx as usize) {
            filters::levels(&mut l.raster, m.as_ref(), black, white, gamma);
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_filter_curves(e: u32, idx: u32, x1: f32, y1: f32, x2: f32, y2: f32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        let m = filter_mask(eng).cloned();
        if let Some(l) = eng.doc.layers.get_mut(idx as usize) {
            filters::curves(&mut l.raster, m.as_ref(), x1, y1, x2, y2);
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_filter_sharpen(e: u32, idx: u32, amount: f32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        let m = filter_mask(eng).cloned();
        if let Some(l) = eng.doc.layers.get_mut(idx as usize) {
            filters::sharpen(&mut l.raster, m.as_ref(), amount);
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

// ================= 裁剪 / 画布调整 =================

#[no_mangle]
pub extern "C" fn mya_crop(e: u32, x: f32, y: f32, w: f32, h: f32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        let (x, y) = (x.floor() as u32, y.floor() as u32);
        let (w, h) = (w.floor().max(1.0) as u32, h.floor().max(1.0) as u32);
        if eng.doc.crop(x, y, w, h) {
            eng.reset_buffers();
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_resize_canvas(e: u32, w: u32, h: u32, anchor: u32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        if eng.doc.resize_canvas(w, h, anchor) {
            eng.reset_buffers();
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

// ================= 图层蒙版 =================

#[no_mangle]
pub extern "C" fn mya_layer_add_mask(e: u32, idx: u32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        if let Some(l) = eng.doc.layers.get_mut(idx as usize) {
            l.mask = Some(Mask::filled(eng.doc.w, eng.doc.h, 255));
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_layer_remove_mask(e: u32, idx: u32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        if let Some(l) = eng.doc.layers.get_mut(idx as usize) {
            l.mask = None;
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_layer_has_mask(e: u32, idx: u32) -> u32 {
    with_engine(e, |eng| {
        eng.doc
            .layers
            .get(idx as usize)
            .map(|l| l.mask.is_some() as u32)
            .unwrap_or(0)
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_layer_apply_mask(e: u32, idx: u32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        let Some(l) = eng.doc.layers.get_mut(idx as usize) else {
            return 0;
        };
        let Some(m) = l.mask.take() else {
            return 0;
        };
        for i in (0..l.raster.px.len()).step_by(4) {
            let a = l.raster.px[i + 3] as u32 * m.data[i / 4] as u32 / 255;
            l.raster.px[i + 3] = a as u8;
        }
        1
    })
    .unwrap_or(0)
}

fn mask_pts(pts_ptr: u32, pts_count: u32) -> Vec<BrushPoint> {
    let pts = unsafe { f32_at(pts_ptr, pts_count * 3) };
    pts.chunks_exact(3)
        .map(|c| BrushPoint {
            x: c[0],
            y: c[1],
            pressure: c[2],
            tilt_x: 0.0,
            tilt_y: 0.0,
        })
        .collect()
}

/// 开始蒙版笔迹：掩码灰度 → 暂存位图，画笔颜色黑=隐藏/白=显示
#[no_mangle]
pub extern "C" fn mya_mask_begin(
    e: u32,
    idx: u32,
    pts_ptr: u32,
    pts_count: u32,
    size: f32,
    hardness: f32,
    opacity: f32,
    erase: u32,
) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        let v = mask_pts(pts_ptr, pts_count);
        if v.is_empty() {
            return 0;
        }
        let Some(l) = eng.doc.layers.get(idx as usize) else {
            return 0;
        };
        let Some(m) = l.mask.clone() else {
            return 0;
        };
        let mut scratch = Raster::new(eng.doc.w, eng.doc.h);
        for i in 0..m.data.len() {
            let g = m.data[i];
            scratch.px[i * 4] = g;
            scratch.px[i * 4 + 1] = g;
            scratch.px[i * 4 + 2] = g;
            scratch.px[i * 4 + 3] = 255;
        }
        let color = if erase != 0 { Rgba::WHITE } else { Rgba::BLACK };
        let p = BrushParams {
            size,
            hardness,
            opacity,
            color,
            erase: false,
            pressure_size: false,
            pressure_opacity: true,
            pressure_curve: 0,
            tip: 0,
        };
        let mut sess = brush::StrokeSession::begin(p, v[0], None);
        let rest: Vec<BrushPoint> = v.into_iter().skip(1).collect();
        sess.append(&mut scratch, None, &rest);
        eng.mask_scratch = Some((idx, scratch, sess));
        1
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_mask_append(e: u32, pts_ptr: u32, pts_count: u32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        let v = mask_pts(pts_ptr, pts_count);
        if v.is_empty() {
            return 0;
        }
        let Some((_, scratch, sess)) = eng.mask_scratch.as_mut() else {
            return 0;
        };
        sess.append(scratch, None, &v);
        1
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_mask_end(e: u32) -> u32 {
    with_engine(e, |eng| {
        bump(eng);
        let Some((idx, mut scratch, mut sess)) = eng.mask_scratch.take() else {
            return 0;
        };
        sess.finish(&mut scratch, None);
        if let Some(l) = eng.doc.layers.get_mut(idx as usize) {
            if let Some(m) = l.mask.as_mut() {
                for i in 0..m.data.len() {
                    m.data[i] = scratch.px[i * 4];
                }
                return 1;
            }
        }
        0
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_mask_cancel(e: u32) -> u32 {
    with_engine(e, |eng| {
        eng.history.cancel_restore(&mut eng.doc);
        eng.mask_scratch = None;
        1
    })
    .unwrap_or(0)
}

// ================= 内部剪贴板 =================

#[no_mangle]
pub extern "C" fn mya_clip_copy(e: u32, idx: u32) -> u32 {
    with_engine(e, |eng| {
        // 有选区：复制选区包围盒；否则复制整个图层
        if eng.doc.sel_active {
            let Some((x0, y0, x1, y1)) = eng.doc.selection.bounds() else {
                return 0;
            };
            let w = x1 - x0 + 1;
            let h = y1 - y0 + 1;
            let mut px = vec![0u8; (w as usize) * (h as usize) * 4];
            let Some(l) = eng.doc.layers.get(idx as usize) else {
                return 0;
            };
            for j in 0..h {
                for i in 0..w {
                    let sx = x0 + i;
                    let sy = y0 + j;
                    if eng.doc.selection.get(sx, sy) {
                        let p = l.raster.get(sx, sy);
                        let o = ((j * w + i) * 4) as usize;
                        px[o] = p.r;
                        px[o + 1] = p.g;
                        px[o + 2] = p.b;
                        px[o + 3] = p.a;
                    }
                }
            }
            eng.clip = Some((x0, y0, w, h, px));
            1
        } else if let Some(l) = eng.doc.layers.get(idx as usize) {
            eng.clip = Some((0, 0, l.raster.w, l.raster.h, l.raster.px.clone()));
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn mya_clip_paste(e: u32, name_ptr: u32, name_len: u32) -> u32 {
    with_engine(e, |eng| {
        let Some((x, y, w, h, px)) = eng.clip.clone() else {
            return u32::MAX;
        };
        let name = read_str(name_ptr, name_len);
        let name = if name.is_empty() {
            String::from("粘贴图层")
        } else {
            name
        };
        let idx = eng.doc.add_raster_layer(name);
        if let Some(l) = eng.doc.layers.get_mut(idx) {
            for j in 0..h {
                for i in 0..w {
                    let sx = x + i;
                    let sy = y + j;
                    if sx < l.raster.w && sy < l.raster.h {
                        let o = ((j * w + i) * 4) as usize;
                        l.raster.set(sx, sy, Rgba::new(px[o], px[o + 1], px[o + 2], px[o + 3]));
                    }
                }
            }
        }
        idx as u32
    })
    .unwrap_or(u32::MAX)
}

#[no_mangle]
pub extern "C" fn mya_clip_has(e: u32) -> u32 {
    with_engine(e, |eng| eng.clip.is_some() as u32).unwrap_or(0)
}

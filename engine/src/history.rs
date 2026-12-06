//! 撤销/重做历史
//!
//! 两种快照：
//! - Full：全文档快照（结构操作：增删图层/裁剪/画布调整等）
//! - Layer：单图层 XOR 差分（before ⊕ after，RLE 压缩）+ 元数据；
//!   画笔等单层操作只存差异（笔迹区域通常仅几 KB），大文档下内存占用极小。
//!   XOR 对称 → 撤销与重做共用同一条目。
//! - 全栈字节数超限时自动淘汰最旧条目。

use serde::{Deserialize, Serialize};

use crate::document::Document;
use crate::layer::{Layer, TextMeta};
use crate::mask::Mask;
use crate::raster::Raster;
use crate::types::BlendMode;

/// 文档元数据（不含图层像素）
#[derive(Serialize, Deserialize, Clone)]
pub struct LayerMeta {
    pub id: u32,
    pub name: String,
    pub visible: bool,
    pub opacity: f32,
    pub blend: BlendMode,
    /// 仅存非空蒙版（空蒙版不入快照，省内存）
    pub mask: Option<Mask>,
    pub text: Option<TextMeta>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct DocMeta {
    pub w: u32,
    pub h: u32,
    pub layers: Vec<LayerMeta>,
    /// 仅存非空选区（空选区 = None，不入快照）
    pub selection: Option<Mask>,
    pub sel_active: bool,
    pub next_id: u32,
}

impl DocMeta {
    pub fn from_doc(doc: &Document) -> Self {
        Self {
            w: doc.w,
            h: doc.h,
            layers: doc
                .layers
                .iter()
                .map(|l| LayerMeta {
                    id: l.id,
                    name: l.name.clone(),
                    visible: l.visible,
                    opacity: l.opacity,
                    blend: l.blend,
                    mask: l.mask.as_ref().filter(|m| m.any()).cloned(),
                    text: l.text.clone(),
                })
                .collect(),
            selection: if doc.selection.any() {
                Some(doc.selection.clone())
            } else {
                None
            },
            sel_active: doc.sel_active,
            next_id: doc.next_id,
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        postcard::to_allocvec(self).unwrap_or_default()
    }

    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        postcard::from_bytes(b).ok()
    }

    /// 把元数据应用回文档（移动而非克隆像素；层数变化时按索引重排像素）
    pub fn apply(&self, doc: &mut Document) {
        let mut old: Vec<Raster> =
            std::mem::take(&mut doc.layers).into_iter().map(|l| l.raster).collect();
        doc.w = self.w;
        doc.h = self.h;
        doc.selection = self
            .selection
            .clone()
            .unwrap_or_else(|| Mask::new(self.w, self.h));
        doc.sel_active = self.sel_active;
        doc.next_id = self.next_id;
        doc.layers = self
            .layers
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let raster = if let Some(r) = old.get_mut(i) {
                    // 零分配占位（旧光栅直接搬回，不再为每层新建 8MB）
                    std::mem::replace(r, Raster::new(0, 0))
                } else {
                    Raster::new(self.w, self.h)
                };
                Layer {
                    id: m.id,
                    name: m.name.clone(),
                    visible: m.visible,
                    opacity: m.opacity,
                    blend: m.blend,
                    raster,
                    text: m.text.clone(),
                    mask: m.mask.clone(),
                }
            })
            .collect();
    }
}

#[derive(Clone)]
enum EntryKind {
    /// 全文档快照：只存 before；after 在撤销时从当前文档即时生成（内存减半）
    Full { before: Vec<u8> },
    Layer {
        layer: usize,
        meta_before: Vec<u8>,
        meta_after: Vec<u8>,
        /// before ⊕ after 的 RLE（对称：两次 XOR 往返）
        diff_rle: Vec<u8>,
    },
    /// 图层蒙版快照（灰度 RLE，撤销/重做各自恢复）
    Mask {
        layer: usize,
        before: Vec<u8>,
        after: Vec<u8>,
    },
}

impl EntryKind {
    fn bytes(&self) -> usize {
        match self {
            EntryKind::Full { before } => before.len(),
            EntryKind::Layer {
                meta_before,
                meta_after,
                diff_rle,
                ..
            } => meta_before.len() + meta_after.len() + diff_rle.len(),
            EntryKind::Mask {
                before, after, ..
            } => before.len() + after.len(),
        }
    }
}

#[derive(Clone)]
pub struct Entry {
    pub label: String,
    kind: EntryKind,
}

enum Pending {
    None,
    Full(Vec<u8>),
    Layer { layer: usize, meta: Vec<u8>, rle: Vec<u8> },
    /// 蒙版快照（灰度 RLE）
    Mask { layer: usize, rle: Vec<u8> },
}

pub struct History {
    pub undo: Vec<Entry>,
    pub redo: Vec<Entry>,
    pending: Pending,
    pub max_steps: usize,
    max_bytes: usize,
    total_bytes: usize,
    /// 提交时解码 before 快照的持久草稿缓冲（复用，避免每笔 8MB 分配）
    scratch: Option<Raster>,
}

impl History {
    pub fn new(max_steps: usize) -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            pending: Pending::None,
            max_steps: max_steps.max(1),
            max_bytes: 192 * 1024 * 1024,
            total_bytes: 0,
            scratch: None,
        }
    }

    /// 全文档快照（结构操作）
    pub fn begin(&mut self, doc: &Document) {
        if matches!(self.pending, Pending::None) {
            self.pending = Pending::Full(doc.to_bytes());
        }
    }

    /// 单图层快照（画笔/滤镜/属性修改）
    pub fn begin_layer(&mut self, doc: &Document, layer: usize) {
        if !matches!(self.pending, Pending::None) {
            return;
        }
        if layer >= doc.layers.len() {
            self.begin(doc);
            return;
        }
        self.pending = Pending::Layer {
            layer,
            meta: DocMeta::from_doc(doc).to_bytes(),
            rle: doc.layers[layer].raster.encode_rle(),
        };
    }

    /// 蒙版快照（在蒙版上绘制）
    pub fn begin_mask(&mut self, doc: &Document, layer: usize) {
        if !matches!(self.pending, Pending::None) {
            return;
        }
        if layer >= doc.layers.len() {
            self.begin(doc);
            return;
        }
        match doc.layers[layer].mask.as_ref() {
            Some(m) => {
                self.pending = Pending::Mask {
                    layer,
                    rle: crate::mask::encode_rle_bytes(&m.data),
                };
            }
            None => self.begin(doc),
        }
    }

    /// 操作后调用：若状态有变化则入栈
    pub fn commit(&mut self, label: String, doc: &Document) -> bool {
        match std::mem::replace(&mut self.pending, Pending::None) {
            Pending::Full(before) => {
                let after = doc.to_bytes();
                if before == after {
                    return false;
                }
                self.push(Entry {
                    label,
                    kind: EntryKind::Full { before },
                });
                true
            }
            Pending::Layer {
                layer,
                meta: meta_before,
                rle: rle_before,
            } => {
                if layer >= doc.layers.len() {
                    return false;
                }
                let meta_after = DocMeta::from_doc(doc).to_bytes();
                let (w, h) = (doc.w, doc.h);
                // 持久草稿缓冲：解码 before 进复用区，原位 XOR 成 diff
                let scratch = match &mut self.scratch {
                    Some(s) => s,
                    None => {
                        self.scratch = Some(Raster::new(w, h));
                        self.scratch.as_mut().unwrap()
                    }
                };
                if scratch.w != w || scratch.h != h {
                    *scratch = Raster::new(w, h);
                }
                if !Raster::decode_rle_into(&rle_before, scratch) {
                    return false;
                }
                let after_raw = &doc.layers[layer].raster.px;
                if scratch.px.len() != after_raw.len() {
                    return false;
                }
                let mut changed = meta_before != meta_after;
                for i in 0..after_raw.len() {
                    scratch.px[i] ^= after_raw[i];
                    if scratch.px[i] != 0 {
                        changed = true;
                    }
                }
                if !changed {
                    return false;
                }
                let diff_rle = scratch.encode_rle();
                self.push(Entry {
                    label,
                    kind: EntryKind::Layer {
                        layer,
                        meta_before,
                        meta_after,
                        diff_rle,
                    },
                });
                true
            }
            Pending::Mask { layer, rle } => {
                if layer >= doc.layers.len() {
                    return false;
                }
                let Some(mask) = doc.layers[layer].mask.as_ref() else {
                    return false;
                };
                let after = crate::mask::encode_rle_bytes(&mask.data);
                if rle == after {
                    return false;
                }
                self.push(Entry {
                    label,
                    kind: EntryKind::Mask {
                        layer,
                        before: rle,
                        after,
                    },
                });
                true
            }
            Pending::None => false,
        }
    }

    fn push(&mut self, e: Entry) {
        self.total_bytes += e.kind.bytes();
        self.undo.push(e);
        if self.undo.len() > self.max_steps {
            self.total_bytes -= self.undo[0].kind.bytes();
            self.undo.remove(0);
        }
        // 内存上限：淘汰最旧
        while self.total_bytes > self.max_bytes && !self.undo.is_empty() {
            self.total_bytes -= self.undo[0].kind.bytes();
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn cancel(&mut self) {
        self.pending = Pending::None;
    }

    /// 取消挂起事务并恢复其快照（笔画/移动中途取消时回滚已应用的像素）
    pub fn cancel_restore(&mut self, doc: &mut Document) {
        match std::mem::replace(&mut self.pending, Pending::None) {
            Pending::Full(before) => {
                if let Some(restored) = Document::from_bytes(&before) {
                    *doc = restored;
                }
            }
            Pending::Layer { layer, meta, rle } => {
                if let Some(m) = DocMeta::from_bytes(&meta) {
                    m.apply(doc);
                }
                if layer < doc.layers.len() {
                    if let Some(r) = Raster::decode_rle(&rle) {
                        doc.layers[layer].raster = r;
                    }
                }
            }
            Pending::Mask { layer, rle } => {
                if layer < doc.layers.len() {
                    if let Some(m) = doc.layers[layer].mask.as_mut() {
                        crate::mask::decode_rle_bytes(&rle, &mut m.data);
                    }
                }
            }
            Pending::None => {}
        }
    }

    pub fn undo(&mut self, doc: &mut Document) -> bool {
        let Some(e) = self.undo.pop() else {
            return false;
        };
        self.total_bytes -= e.kind.bytes();
        if e.apply_before(doc) {
            // 入重做栈：Full 用当前文档即时生成 after；Layer 的 XOR 对称直接复用
            let kind = match &e.kind {
                EntryKind::Full { .. } => EntryKind::Full {
                    before: doc.to_bytes(),
                },
                EntryKind::Layer { .. } => e.kind.clone(),
                EntryKind::Mask { .. } => e.kind.clone(),
            };
            self.total_bytes += kind.bytes();
            self.redo.push(Entry { label: e.label, kind });
            if self.redo.len() > self.max_steps {
                self.total_bytes -= self.redo[0].kind.bytes();
                self.redo.remove(0);
            }
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self, doc: &mut Document) -> bool {
        let Some(e) = self.redo.pop() else {
            return false;
        };
        self.total_bytes -= e.kind.bytes();
        if e.apply_after(doc) {
            let kind = match &e.kind {
                EntryKind::Full { .. } => EntryKind::Full {
                    before: doc.to_bytes(),
                },
                EntryKind::Layer { .. } => e.kind.clone(),
                EntryKind::Mask { .. } => e.kind.clone(),
            };
            self.total_bytes += kind.bytes();
            self.undo.push(Entry { label: e.label, kind });
            if self.undo.len() > self.max_steps {
                self.total_bytes -= self.undo[0].kind.bytes();
                self.undo.remove(0);
            }
            true
        } else {
            false
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// 撤销栈标签（索引 0 = 最旧）
    pub fn undo_labels(&self) -> Vec<String> {
        self.undo.iter().map(|e| e.label.clone()).collect()
    }

    /// 跳到目标状态：连续撤销直到撤销栈深度为 target（target 从 1 计，最旧）
    pub fn goto(&mut self, doc: &mut Document, target: usize) -> bool {
        let mut steps = 0;
        while self.undo.len() > target {
            if !self.undo(doc) {
                return false;
            }
            steps += 1;
            if steps > self.max_steps + 1 {
                return false;
            }
        }
        true
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.pending = Pending::None;
        self.total_bytes = 0;
    }
}

impl Entry {
    fn apply_diff(doc: &mut Document, layer: usize, diff_rle: &[u8]) -> bool {
        if layer >= doc.layers.len() {
            return false;
        }
        let Some(diff) = Raster::decode_rle(diff_rle) else {
            return false;
        };
        let px = &mut doc.layers[layer].raster.px;
        if px.len() != diff.px.len() {
            return false;
        }
        for i in 0..px.len() {
            px[i] ^= diff.px[i];
        }
        true
    }

    fn apply_before(&self, doc: &mut Document) -> bool {
        match &self.kind {
            EntryKind::Full { before } => {
                if let Some(mut restored) = Document::from_bytes(before) {
                    std::mem::swap(doc, &mut restored);
                    true
                } else {
                    false
                }
            }
            EntryKind::Layer {
                layer,
                meta_before,
                diff_rle,
                ..
            } => {
                if let Some(m) = DocMeta::from_bytes(meta_before) {
                    m.apply(doc);
                }
                Self::apply_diff(doc, *layer, diff_rle)
            }
            EntryKind::Mask { layer, before, .. } => {
                if *layer >= doc.layers.len() {
                    return false;
                }
                let Some(m) = doc.layers[*layer].mask.as_mut() else {
                    return false;
                };
                crate::mask::decode_rle_bytes(before, &mut m.data)
            }
        }
    }

    fn apply_after(&self, doc: &mut Document) -> bool {
        match &self.kind {
            EntryKind::Full { before } => {
                if let Some(mut restored) = Document::from_bytes(before) {
                    std::mem::swap(doc, &mut restored);
                    true
                } else {
                    false
                }
            }
            EntryKind::Layer {
                layer,
                meta_after,
                diff_rle,
                ..
            } => {
                if let Some(m) = DocMeta::from_bytes(meta_after) {
                    m.apply(doc);
                }
                Self::apply_diff(doc, *layer, diff_rle)
            }
            EntryKind::Mask { layer, after, .. } => {
                if *layer >= doc.layers.len() {
                    return false;
                }
                let Some(m) = doc.layers[*layer].mask.as_mut() else {
                    return false;
                };
                crate::mask::decode_rle_bytes(after, &mut m.data)
            }
        }
    }
}

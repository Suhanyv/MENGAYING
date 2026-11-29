//! 撤销/重做历史
//!
//! 两种快照：
//! - Full：全文档快照（结构操作：增删图层/裁剪/画布调整等）
//! - Layer：单图层增量（元数据 + 该层像素 RLE），画笔/滤镜/属性修改用，
//!   大文档下比全量快 10 倍以上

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
    pub mask: Option<Mask>,
    pub text: Option<TextMeta>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct DocMeta {
    pub w: u32,
    pub h: u32,
    pub layers: Vec<LayerMeta>,
    pub selection: Mask,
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
                    mask: l.mask.clone(),
                    text: l.text.clone(),
                })
                .collect(),
            selection: doc.selection.clone(),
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
        doc.selection = self.selection.clone();
        doc.sel_active = self.sel_active;
        doc.next_id = self.next_id;
        doc.layers = self
            .layers
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let raster = if let Some(r) = old.get_mut(i) {
                    std::mem::replace(r, Raster::new(self.w, self.h))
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

enum EntryKind {
    Full { before: Vec<u8>, after: Vec<u8> },
    Layer {
        layer: usize,
        meta_before: Vec<u8>,
        meta_after: Vec<u8>,
        rle_before: Vec<u8>,
        rle_after: Vec<u8>,
    },
}

pub struct Entry {
    pub label: String,
    kind: EntryKind,
}

enum Pending {
    None,
    Full(Vec<u8>),
    Layer { layer: usize, meta: Vec<u8>, rle: Vec<u8> },
}

pub struct History {
    pub undo: Vec<Entry>,
    pub redo: Vec<Entry>,
    pending: Pending,
    pub max_steps: usize,
}

impl History {
    pub fn new(max_steps: usize) -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            pending: Pending::None,
            max_steps: max_steps.max(1),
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
                    kind: EntryKind::Full { before, after },
                });
                true
            }
            Pending::Layer {
                layer,
                meta: meta_before,
                rle: rle_before,
            } => {
                let meta_after = DocMeta::from_doc(doc).to_bytes();
                let rle_after = if layer < doc.layers.len() {
                    doc.layers[layer].raster.encode_rle()
                } else {
                    Vec::new()
                };
                if meta_before == meta_after && rle_before == rle_after {
                    return false;
                }
                self.push(Entry {
                    label,
                    kind: EntryKind::Layer {
                        layer,
                        meta_before,
                        meta_after,
                        rle_before,
                        rle_after,
                    },
                });
                true
            }
            Pending::None => false,
        }
    }

    fn push(&mut self, e: Entry) {
        self.undo.push(e);
        if self.undo.len() > self.max_steps {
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
            Pending::None => {}
        }
    }

    pub fn undo(&mut self, doc: &mut Document) -> bool {
        let Some(e) = self.undo.pop() else {
            return false;
        };
        let now = Entry::capture_now(doc, &e);
        if e.apply_before(doc) {
            self.redo.push(Entry {
                label: e.label,
                kind: now,
            });
            if self.redo.len() > self.max_steps {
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
        let now = Entry::capture_now(doc, &e);
        if e.apply_after(doc) {
            self.undo.push(Entry {
                label: e.label,
                kind: now,
            });
            if self.undo.len() > self.max_steps {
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
    }
}

impl Entry {
    /// 以当前文档状态生成与 e 同类的"现在"快照（用于压入对侧栈）
    fn capture_now(doc: &Document, e: &Entry) -> EntryKind {
        match &e.kind {
            EntryKind::Full { .. } => EntryKind::Full {
                before: doc.to_bytes(),
                after: doc.to_bytes(),
            },
            EntryKind::Layer { layer, .. } => EntryKind::Layer {
                layer: *layer,
                meta_before: DocMeta::from_doc(doc).to_bytes(),
                meta_after: DocMeta::from_doc(doc).to_bytes(),
                rle_before: doc
                    .layers
                    .get(*layer)
                    .map(|l| l.raster.encode_rle())
                    .unwrap_or_default(),
                rle_after: doc
                    .layers
                    .get(*layer)
                    .map(|l| l.raster.encode_rle())
                    .unwrap_or_default(),
            },
        }
    }

    fn apply_before(&self, doc: &mut Document) -> bool {
        match &self.kind {
            EntryKind::Full { before, .. } => {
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
                rle_before,
                ..
            } => {
                if let Some(m) = DocMeta::from_bytes(meta_before) {
                    m.apply(doc);
                }
                if *layer < doc.layers.len() {
                    if let Some(r) = Raster::decode_rle(rle_before) {
                        doc.layers[*layer].raster = r;
                        return true;
                    }
                }
                false
            }
        }
    }

    fn apply_after(&self, doc: &mut Document) -> bool {
        match &self.kind {
            EntryKind::Full { after, .. } => {
                if let Some(mut restored) = Document::from_bytes(after) {
                    std::mem::swap(doc, &mut restored);
                    true
                } else {
                    false
                }
            }
            EntryKind::Layer {
                layer,
                meta_after,
                rle_after,
                ..
            } => {
                if let Some(m) = DocMeta::from_bytes(meta_after) {
                    m.apply(doc);
                }
                if *layer < doc.layers.len() {
                    if let Some(r) = Raster::decode_rle(rle_after) {
                        doc.layers[*layer].raster = r;
                        return true;
                    }
                }
                false
            }
        }
    }
}

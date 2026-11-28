//! 撤销/重做历史：全文档快照（RLE 压缩），简单可靠

use crate::document::Document;

pub struct Entry {
    pub label: String,
    pub before: Vec<u8>,
    pub after: Vec<u8>,
}

pub struct History {
    pub undo: Vec<Entry>,
    pub redo: Vec<Entry>,
    pub pending: Option<Vec<u8>>,
    pub max_steps: usize,
}

impl History {
    pub fn new(max_steps: usize) -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            pending: None,
            max_steps: max_steps.max(1),
        }
    }

    /// 操作前调用：记录当前状态
    pub fn begin(&mut self, doc: &Document) {
        if self.pending.is_none() {
            self.pending = Some(doc.to_bytes());
        }
    }

    /// 操作后调用：若状态有变化则入栈
    pub fn commit(&mut self, label: String, doc: &Document) -> bool {
        let Some(before) = self.pending.take() else {
            return false;
        };
        let after = doc.to_bytes();
        if before == after {
            return false;
        }
        self.undo.push(Entry { label, before, after });
        if self.undo.len() > self.max_steps {
            self.undo.remove(0);
        }
        self.redo.clear();
        true
    }

    pub fn cancel(&mut self) {
        self.pending = None;
    }

    /// 取消挂起事务并恢复其快照（笔画/移动中途取消时回滚已应用的像素）
    pub fn cancel_restore(&mut self, doc: &mut Document) {
        if let Some(before) = self.pending.take() {
            if let Some(restored) = Document::from_bytes(&before) {
                *doc = restored;
            }
        }
    }

    pub fn undo(&mut self, doc: &mut Document) -> bool {
        let Some(e) = self.undo.pop() else {
            return false;
        };
        let now = doc.to_bytes();
        if let Some(mut restored) = Document::from_bytes(&e.before) {
            self.redo.push(Entry {
                label: e.label,
                before: now,
                after: e.after,
            });
            if self.redo.len() > self.max_steps {
                self.redo.remove(0);
            }
            std::mem::swap(doc, &mut restored);
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self, doc: &mut Document) -> bool {
        let Some(e) = self.redo.pop() else {
            return false;
        };
        let now = doc.to_bytes();
        if let Some(mut restored) = Document::from_bytes(&e.after) {
            self.undo.push(Entry {
                label: e.label,
                before: now,
                after: e.before,
            });
            if self.undo.len() > self.max_steps {
                self.undo.remove(0);
            }
            std::mem::swap(doc, &mut restored);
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
        self.pending = None;
    }
}

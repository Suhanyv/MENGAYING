//! MENGAYING 核心引擎：文档 + 历史 + 可复用导出缓冲

pub mod abi;
pub mod brush;
pub mod codec;
pub mod composite;
pub mod document;
pub mod fill;
pub mod filters;
pub mod history;
pub mod layer;
pub mod mask;
pub mod raster;
pub mod selection;
pub mod shape;
pub mod transform;
pub mod types;

pub use document::Document;
pub use history::History;
pub use types::{BlendMode, Rgba};

/// 引擎实例：文档 + 历史 + 内部输出缓冲。
pub struct Engine {
    pub doc: Document,
    pub history: History,
    /// 最近复合结果（前端显示用，可复用导出缓冲）
    pub out_rgba: raster::Raster,
    /// 选区掩码导出缓冲
    pub out_mask: mask::Mask,
    /// 单图层像素导出缓冲
    pub out_layer: raster::Raster,
    /// 缩略图导出缓冲 (w, h, rgba)
    pub out_thumb: Option<(u32, u32, Vec<u8>)>,
    /// 字节导出缓冲（PNG/JPG/工程文件/字符串）
    pub out_bytes: Vec<u8>,
    /// 最近解码的图像（导入用）
    pub imported: Option<(u32, u32, Vec<u8>)>,
    /// 进行中的笔迹会话（实时预览）
    pub stroke_session: Option<(u32, brush::StrokeSession)>,
    /// 蒙版画笔会话（实时预览）：(图层索引, 灰度暂存位图, 笔迹会话)
    pub mask_scratch: Option<(u32, raster::Raster, brush::StrokeSession)>,
    /// 内部剪贴板：(x, y, w, h, rgba)
    pub clip: Option<(u32, u32, u32, u32, Vec<u8>)>,
    /// 文档版本号（复合缓存失效用）
    pub doc_version: u64,
    /// 复合拆分缓存：(版本, 拆分图层, 下层合成, 上层合成)
    pub comp_cache: Option<(u64, u32, raster::Raster, raster::Raster)>,
    /// 自定义笔触图像 (w, h, rgba)
    pub brush_image: Option<(u32, u32, Vec<u8>)>,
    /// 光栅复用池（复合中间结果，避免反复大分配导致 WASM 内存只增不减）
    pub raster_pool: Vec<raster::Raster>,
}

impl Engine {
    pub fn new(w: u32, h: u32, background: Rgba) -> Self {
        let doc = Document::new(w, h, background);
        let out_rgba = raster::Raster::new(w, h);
        let out_mask = mask::Mask::new(w, h);
        let out_layer = raster::Raster::new(w, h);
        Self {
            doc,
            history: History::new(50),
            out_rgba,
            out_mask,
            out_layer,
            out_thumb: None,
            out_bytes: Vec::new(),
            imported: None,
            stroke_session: None,
            mask_scratch: None,
            clip: None,
            doc_version: 0,
            comp_cache: None,
            brush_image: None,
            raster_pool: Vec::new(),
        }
    }

    /// 刷新复合缓存并返回引用
    pub fn refresh_composite(&mut self) -> &raster::Raster {
        self.doc
            .composite_range_into(0, self.doc.layers.len(), &mut self.out_rgba);
        &self.out_rgba    }

    /// 加载工程后重置导出缓冲尺寸
    pub fn reset_buffers(&mut self) {
        self.out_rgba = raster::Raster::new(self.doc.w, self.doc.h);
        self.out_mask = mask::Mask::new(self.doc.w, self.doc.h);
        self.out_layer = raster::Raster::new(self.doc.w, self.doc.h);
    }
}

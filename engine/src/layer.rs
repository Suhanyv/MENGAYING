//! 图层：栅格数据 + 文本元数据 + 属性

use serde::{Deserialize, Serialize};

use crate::mask::Mask;
use crate::raster::Raster;
use crate::types::{BlendMode, Rgba};

/// 文本图层元数据（像素由前端栅格化后写入 raster）
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TextMeta {
    pub text: String,
    pub font_family: String,
    pub font_size: f32,
    pub color: Rgba,
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Layer {
    pub id: u32,
    pub name: String,
    pub visible: bool,
    pub opacity: f32,
    pub blend: BlendMode,
    pub raster: Raster,
    pub text: Option<TextMeta>,
    pub mask: Option<Mask>,
}

impl Layer {
    pub fn new_raster(id: u32, name: String, raster: Raster) -> Self {
        Self {
            id,
            name,
            visible: true,
            opacity: 1.0,
            blend: BlendMode::Normal,
            raster,
            text: None,
            mask: None,
        }
    }

    pub fn new_text(
        id: u32,
        name: String,
        raster: Raster,
        meta: TextMeta,
    ) -> Self {
        Self {
            id,
            name,
            visible: true,
            opacity: 1.0,
            blend: BlendMode::Normal,
            raster,
            text: Some(meta),
            mask: None,
        }
    }
}

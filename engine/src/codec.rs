//! PNG / JPEG 编解码（基于 image crate，纯 Rust，可跑在 WASM）

use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder};

use crate::raster::Raster;

/// 解码 PNG/JPEG → (w, h, RGBA8)
pub fn decode_image(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    Some((w, h, img.into_raw()))
}

/// 编码 PNG
pub fn encode_png(r: &Raster) -> Vec<u8> {
    let mut out = Vec::new();
    let enc = PngEncoder::new(&mut out);
    if enc
        .write_image(r.bytes(), r.w, r.h, ExtendedColorType::Rgba8)
        .is_err()
    {
        return Vec::new();
    }
    out
}

/// 编码 JPEG（quality 1..=100）
pub fn encode_jpeg(r: &Raster, quality: u8) -> Vec<u8> {
    let mut out = Vec::new();
    let enc = JpegEncoder::new_with_quality(&mut out, quality.clamp(1, 100));
    if enc
        .write_image(r.bytes(), r.w, r.h, ExtendedColorType::Rgba8)
        .is_err()
    {
        return Vec::new();
    }
    out
}

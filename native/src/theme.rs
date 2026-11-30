//! 主题系统：强调色 A/B + 底色 → 整套 egui 样式自动推导

use eframe::egui;
use egui::{Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle};

#[derive(Clone, Copy, PartialEq)]
pub struct ThemeDef {
    pub accent_a: [u8; 3],
    pub accent_b: [u8; 3],
    pub bg: [u8; 3],
}

pub const DEFAULT_THEME: ThemeDef = ThemeDef {
    accent_a: [109, 141, 242],
    accent_b: [233, 122, 181],
    bg: [21, 23, 33],
};

pub const PRESETS: &[(&str, ThemeDef)] = &[
    ("深空蓝紫", ThemeDef { accent_a: [109, 141, 242], accent_b: [233, 122, 181], bg: [21, 23, 33] }),
    ("极夜紫青", ThemeDef { accent_a: [154, 111, 240], accent_b: [79, 209, 197], bg: [25, 19, 39] }),
    ("薄荷", ThemeDef { accent_a: [52, 211, 153], accent_b: [96, 165, 250], bg: [18, 33, 31] }),
    ("暖阳", ThemeDef { accent_a: [245, 158, 11], accent_b: [239, 95, 141], bg: [33, 26, 21] }),
    ("石墨", ThemeDef { accent_a: [142, 148, 163], accent_b: [194, 200, 212], bg: [24, 25, 28] }),
];

pub fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2]))
}

pub fn accent(def: &ThemeDef) -> Color32 {
    mix(def.accent_a, def.accent_b, 0.4)
}

pub fn arr(c: Color32) -> [u8; 3] {
    [c.r(), c.g(), c.b()]
}

pub fn accent_light(def: &ThemeDef) -> Color32 {
    mix(arr(mix(def.accent_a, def.accent_b, 0.4)), [255, 255, 255], 0.25)
}

/// 由主题生成完整 egui 样式
pub fn app_style(def: &ThemeDef) -> egui::Style {
    let _bg = Color32::from_rgb(def.bg[0], def.bg[1], def.bg[2]);
    let panel = mix(def.bg, [255, 255, 255], 0.045);
    let window = mix(def.bg, [255, 255, 255], 0.08);
    let faint = mix(def.bg, [255, 255, 255], 0.14);
    let extreme = mix(def.bg, [0, 0, 0], 0.30);
    let ac = accent(def);
    let ac2 = accent_light(def);

    let mut style = egui::Style::default();
    style.spacing.item_spacing = egui::vec2(6.0, 7.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.slider_width = 140.0;
    let mut v = egui::Visuals::dark();
    v.panel_fill = panel;
    v.window_fill = window;
    v.faint_bg_color = faint;
    v.extreme_bg_color = extreme;
    v.override_text_color = Some(mix([255, 255, 255], def.bg, 0.06));
    v.selection.bg_fill = ac;
    v.selection.stroke = Stroke::new(1.0_f32, ac2);
    v.window_stroke = Stroke::new(1.0_f32, mix(def.bg, [255, 255, 255], 0.25));
    v.window_corner_radius = CornerRadius::same(9);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, mix(def.bg, [255, 255, 255], 0.2));
    v.widgets.inactive.weak_bg_fill = mix(def.bg, [255, 255, 255], 0.06);
    v.widgets.inactive.bg_fill = mix(def.bg, [255, 255, 255], 0.085);
    v.widgets.inactive.corner_radius = CornerRadius::same(6);
    v.widgets.hovered.weak_bg_fill = mix(def.bg, [255, 255, 255], 0.12);
    v.widgets.hovered.bg_fill = mix(def.bg, [255, 255, 255], 0.15);
    v.widgets.hovered.corner_radius = CornerRadius::same(6);
    v.widgets.active.weak_bg_fill = mix(arr(ac), def.bg, 0.25);
    v.widgets.active.bg_fill = mix(arr(ac), def.bg, 0.25);
    v.widgets.active.corner_radius = CornerRadius::same(6);
    v.widgets.open.bg_fill = mix(def.bg, [255, 255, 255], 0.18);
    style.visuals = v;
    style.text_styles.insert(TextStyle::Body, FontId::new(14.5, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Button, FontId::new(14.5, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Heading, FontId::new(17.0, FontFamily::Proportional));
    style.text_styles.insert(TextStyle::Small, FontId::new(12.0, FontFamily::Proportional));
    style
}

/// 主题 ↔ 文件行（"r,g,b|r,g,b|r,g,b"）
pub fn to_line(def: &ThemeDef) -> String {
    format!(
        "{},{},{}|{},{},{}|{},{},{}",
        def.accent_a[0], def.accent_a[1], def.accent_a[2],
        def.accent_b[0], def.accent_b[1], def.accent_b[2],
        def.bg[0], def.bg[1], def.bg[2]
    )
}

pub fn from_line(line: &str) -> Option<ThemeDef> {
    let parts: Vec<&str> = line.trim().split('|').collect();
    if parts.len() != 3 {
        return None;
    }
    let parse = |s: &str| -> Option<[u8; 3]> {
        let v: Vec<u8> = s.split(',').filter_map(|n| n.parse().ok()).collect();
        if v.len() == 3 {
            Some([v[0], v[1], v[2]])
        } else {
            None
        }
    };
    Some(ThemeDef {
        accent_a: parse(parts[0])?,
        accent_b: parse(parts[1])?,
        bg: parse(parts[2])?,
    })
}

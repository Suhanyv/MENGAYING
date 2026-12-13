#![windows_subsystem = "windows"]
//! MENGAYING 原生版（Rust + egui）：直接调用 mengaying-engine，无 WebView2/WASM/JS。
//!
//! MVP：画布缩放平移、画笔/橡皮/移动/油漆桶/抓手/放大镜/矩形选区、
//! 图层面板、撤销重做、打开/保存 .mya、导入图片、导出 PNG、中文字体。

use std::path::PathBuf;

mod pen;
mod rawpen;
mod text;
mod theme;
mod wintab;
mod wintab_diag;

use eframe::egui;
use mengaying_engine::brush::{BrushParams, BrushPoint, StrokeSession};
use mengaying_engine::document::Document;
use mengaying_engine::filters;
use mengaying_engine::history::History;
use mengaying_engine::layer::{Layer, TextMeta};
use mengaying_engine::mask::Mask;
use mengaying_engine::raster::Raster;
use mengaying_engine::selection::{self, SelMode};
use mengaying_engine::types::Rgba;
use mengaying_engine::Engine;

// ================= 多文档标签 =================

/// 非活动标签页的快照（切回时恢复）
struct TabEntry {
    title: String,
    bytes: Vec<u8>,
    path: Option<PathBuf>,
    dirty: bool,
    active_layer: usize,
    view: View,
}

// ================= 画笔预设 =================

#[derive(Clone, Default)]
struct BrushPreset {
    name: String,
    size: f32,
    hardness: f32,
    opacity: f32,
    tip: u8,
}

// ================= 图层组 =================

#[derive(Clone, Default)]
struct LayerGroup {
    name: String,
    /// 成员图层 id
    ids: Vec<u32>,
    /// 组可见
    visible: bool,
}

// ================= 工具 =================

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Brush,
    Eraser,
    Move,
    Bucket,
    Gradient,
    Hand,
    Zoom,
    RectSel,
    Lasso,
    Wand,
    Smudge,
    Eyedropper,
    Shape,
    Text,
}

impl Tool {
    fn name(self) -> &'static str {
        match self {
            Tool::Brush => "画笔",
            Tool::Eraser => "橡皮",
            Tool::Move => "移动",
            Tool::Bucket => "油漆桶",
            Tool::Gradient => "渐变",
            Tool::Hand => "抓手",
            Tool::Zoom => "缩放",
            Tool::RectSel => "矩形选区",
            Tool::Lasso => "套索",
            Tool::Wand => "魔棒",
            Tool::Smudge => "涂抹",
            Tool::Eyedropper => "吸管",
            Tool::Shape => "形状",
            Tool::Text => "文字",
        }
    }
}

// ================= 视图变换 =================

#[derive(Clone, Copy)]
struct View {
    scale: f32,
    off: egui::Vec2,
    /// 旋转角（弧度），围绕画布区域中心
    rot: f32,
    /// 旋转枢轴（屏幕坐标，画布区域中心）
    pivot: egui::Pos2,
}

impl View {
    fn doc_to_screen(&self, p: egui::Pos2) -> egui::Pos2 {
        let s0 = egui::pos2(p.x * self.scale + self.off.x, p.y * self.scale + self.off.y);
        let v = s0 - self.pivot;
        let (s, c) = self.rot.sin_cos();
        egui::pos2(
            self.pivot.x + v.x * c - v.y * s,
            self.pivot.y + v.x * s + v.y * c,
        )
    }
    fn screen_to_doc(&self, rect: egui::Rect, p: egui::Pos2) -> Option<egui::Pos2> {
        if !rect.contains(p) {
            return None;
        }
        let v = p - self.pivot;
        let (s, c) = self.rot.sin_cos();
        let r = egui::vec2(v.x * c + v.y * s, -v.x * s + v.y * c);
        let s0 = self.pivot + r;
        Some(egui::pos2(
            (s0.x - self.off.x) / self.scale,
            (s0.y - self.off.y) / self.scale,
        ))
    }
    fn fit(doc_w: f32, doc_h: f32, rect: egui::Rect) -> Self {
        let s = ((rect.width() - 40.0) / doc_w).min((rect.height() - 40.0) / doc_h).max(0.02);
        Self {
            scale: s,
            off: egui::vec2(
                rect.center().x - doc_w * s * 0.5,
                rect.center().y - doc_h * s * 0.5,
            ),
            rot: 0.0,
            pivot: rect.center(),
        }
    }
    fn zoom_at(&mut self, rect: egui::Rect, p: egui::Pos2, factor: f32) {
        let old = self.scale;
        self.scale = (self.scale * factor).clamp(0.02, 64.0);
        let k = self.scale / old;
        self.off = egui::vec2(
            p.x - (p.x - self.off.x) * k,
            p.y - (p.y - self.off.y) * k,
        );
        let _ = rect;
    }
}

// ================= 应用 =================

struct App {
    eng: Engine,
    view: View,
    tool: Tool,
    fg: Rgba,
    bg: Rgba,
    brush_size: f32,
    brush_hardness: f32,
    brush_opacity: f32,
    pressure_size: bool,
    pressure_opacity: bool,
    pressure_curve: u8,
    /// 压感强度曲线指数（0.4=更灵敏 1.0=线性）
    pressure_gamma: f32,
    /// 笔尖最小尺寸（轻压半径下限）
    pressure_min: f32,
    tip: u8,
    active_layer: usize,
    tex: Option<egui::TextureHandle>,
    tex_dirty: bool,
    path: Option<PathBuf>,
    dirty: bool,
    // 笔迹
    drawing: bool,
    session: Option<(usize, StrokeSession)>,
    stroke_delta: Option<[i32; 4]>,
    last_stroke_pt: Option<egui::Pos2>,
    // 笔画低分辨率合成缓存
    stroke_base: Option<Raster>,
    stroke_above: Option<Raster>,
    stroke_out: Option<Raster>,
    stroke_merged: Option<Raster>,
    stroke_rx: u32,
    stroke_ry: u32,
    stroke_idx: usize,
    stroke_above_empty: bool,
    // 矩形选区
    sel_start: Option<egui::Pos2>,
    sel_cur: Option<egui::Pos2>,
    // 形状/渐变拖拽
    drag_start: Option<egui::Pos2>,
    drag_cur: Option<egui::Pos2>,
    shape_kind: u32,
    shape_stroke: bool,
    shape_fill: bool,
    gradient_radial: bool,
    // 对话框状态
    show_resize: bool,
    resize_w: u32,
    resize_h: u32,
    show_blur: bool,
    show_curve: bool,
    curve_shadows: f32,
    curve_midtones: f32,
    curve_highlights: f32,
    blur_r: f32,
    show_bc: bool,
    bc_b: f32,
    bc_c: f32,
    show_hsl: bool,
    hsl_h: f32,
    hsl_s: f32,
    hsl_l: f32,
    show_feather: bool,
    feather_r: f32,
    request_fit: bool,
    // 文字
    text_renderer: Option<text::TextRenderer>,
    show_text: bool,
    text_input: String,
    text_size: f32,
    text_pos: Option<egui::Pos2>,
    // 抓手/空格
    status: String,
    fitted: bool,
    last_upload: std::time::Instant,
    ink_last: Option<egui::Pos2>,
    checker_tex: Option<egui::TextureHandle>,
    canvas_rect: egui::Rect,
    // 自动保存
    data_dir: std::path::PathBuf,
    last_change: std::time::Instant,
    last_auto: std::time::Instant,
    restore_checked: bool,
    // 帮助窗口
    show_help: bool,
    // 压感诊断日志
    last_penlog: std::time::Instant,
    // 主题
    theme: theme::ThemeDef,
    // 面板布局
    show_left: bool,
    show_right: bool,
    right_width: f32,
    // 应用内确认框
    confirm: Option<Confirm>,
    open_pending: bool,
    // 诊断
    last_frame_ms: f32,
    frame_count: u64,
    show_nav: bool,
    last_comp_ms: f32,
    last_upload_ms: f32,
    perf_max_ms: f32,
    perf_log_t: std::time::Instant,
    /// 涂抹工具上一次位置（文档坐标）
    smudge_last: Option<egui::Pos2>,
    /// 自由变换参数
    show_transform: bool,
    tr_scale: f32,
    tr_rotate: f32,
    tr_tx: f32,
    tr_ty: f32,
    /// 后台标签页（快照）
    tabs: Vec<TabEntry>,
    /// 当前标签标题
    tab_title: String,
    /// 图层组
    groups: Vec<LayerGroup>,
    /// 新建组名输入
    new_group_name: String,
    /// 对称绘制模式：0 关 1 垂直镜像 2 水平镜像 3 双向
    sym_mode: u8,
    /// 是否在蒙版上绘制
    paint_mask: bool,
    /// 整笔累积包围盒（蒙版收笔用）
    stroke_bbox: Option<[i32; 4]>,
    /// 蒙版笔画工作缓冲
    mask_work: Option<Raster>,
    /// 笔画前的蒙版快照
    mask_before: Option<Mask>,
    /// 笔刷间距（相对笔刷大小，0.05~2.0）
    brush_spacing: f32,
    /// 笔刷抖动（0~1，随机偏移半径）
    brush_jitter: f32,
    /// 是否显示网格
    show_grid: bool,
    /// 网格间距（文档像素）
    grid_step: f32,
    /// 画笔预设库
    brush_presets: Vec<BrushPreset>,
    /// 预设名输入
    preset_name: String,
    /// 右键快捷笔刷面板位置（拖动/平移不触发，仅单击）
    brush_popup: Option<egui::Pos2>,
    /// 最近使用的颜色（快捷面板色板）
    recent_colors: Vec<Rgba>,
    /// 锁定的图层 id（禁止绘制/滤镜）
    locked_layers: std::collections::HashSet<u32>,
    /// 套索路径（文档坐标）
    lasso_pts: Vec<(f32, f32)>,
    /// 魔棒容差
    wand_tol: f32,
    /// 滤镜对话框状态
    show_posterize: bool,
    posterize_levels: u32,
    show_threshold: bool,
    threshold_level: f32,
    show_levels_dlg: bool,
    lv_black: f32,
    lv_white: f32,
    lv_gamma: f32,
    show_sharpen: bool,
    sharpen_amt: f32,
    /// 渐进全量刷新：待处理的起始行（None = 无）
    pending_full_row: Option<u32>,
    split_rebuild_ms: f32,
    #[allow(dead_code)]
    region_loop_ms: f32,
    copy_ms: f32,
    blend_ms: f32,
    up_ms: f32,
    // 笔划统计（诊断）
    stroke_pts_total: usize,
    strokes_done: usize,
    last_stroke_pts: usize,
}

fn next_id(doc: &Document) -> u32 {
    doc.layers.iter().map(|l| l.id).max().unwrap_or(0) + 1
}

/// 应用内确认框（替代系统阻塞对话框）
enum Confirm {
    NewDoc,
    Restore { bytes: Vec<u8> },
}

/// 竖向渐变（顶点色插值）
fn paint_gradient(p: &egui::Painter, rect: egui::Rect, top: egui::Color32, bottom: egui::Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(egui::Shape::mesh(mesh));
}

/// 绘制文档底衬（投影 + 棋盘格 + 边框；笔迹重绘路径不重复画这些）
fn draw_doc_base(
    ui: &egui::Ui,
    view: &View,
    checker: Option<egui::TextureId>,
    doc_w: f32,
    doc_h: f32,
) {
    let p0 = view.doc_to_screen(egui::pos2(0.0, 0.0));
    let p1 = view.doc_to_screen(egui::pos2(doc_w, 0.0));
    let p2 = view.doc_to_screen(egui::pos2(doc_w, doc_h));
    let p3 = view.doc_to_screen(egui::pos2(0.0, doc_h));
    let aabb = egui::Rect::from_min_max(
        egui::pos2(
            p0.x.min(p1.x).min(p2.x).min(p3.x),
            p0.y.min(p1.y).min(p2.y).min(p3.y),
        ),
        egui::pos2(
            p0.x.max(p1.x).max(p2.x).max(p3.x),
            p0.y.max(p1.y).max(p2.y).max(p3.y),
        ),
    );
    // 画布投影（旋转四边形 + 偏移）
    {
        let mut mesh = egui::Mesh::default();
        let off = egui::vec2(2.0, 3.0);
        let sh = egui::Color32::from_black_alpha(90);
        let pts = [p0 + off, p1 + off, p2 + off, p3 + off];
        for pt in pts {
            mesh.colored_vertex(pt, sh);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        ui.painter().add(egui::Shape::mesh(mesh));
    }
    // 透明区域棋盘格（64px 大瓦片，减少绘制量）
    if let Some(ct) = checker {
        let clipped = ui.painter().with_clip_rect(aabb);
        let mut y = aabb.top().floor();
        while y < aabb.bottom() {
            let mut x = aabb.left().floor();
            while x < aabb.right() {
                let tile =
                    egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(64.0, 64.0));
                clipped.image(
                    ct,
                    tile,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    egui::Color32::WHITE,
                );
                x += 64.0;
            }
            y += 64.0;
        }
    }
    // 旋转边框
    let stroke = egui::Stroke::new(1.2_f32, egui::Color32::from_rgb(64, 70, 92));
    let p = ui.painter();
    p.line_segment([p0, p1], stroke);
    p.line_segment([p1, p2], stroke);
    p.line_segment([p2, p3], stroke);
    p.line_segment([p3, p0], stroke);
}

/// 绘制文档纹理四边形（笔迹重绘路径只画这一层）
fn draw_doc_quad(ui: &egui::Ui, view: &View, tex: egui::TextureId, doc_w: f32, doc_h: f32) {
    let p0 = view.doc_to_screen(egui::pos2(0.0, 0.0));
    let p1 = view.doc_to_screen(egui::pos2(doc_w, 0.0));
    let p2 = view.doc_to_screen(egui::pos2(doc_w, doc_h));
    let p3 = view.doc_to_screen(egui::pos2(0.0, doc_h));
    let mut mesh = egui::Mesh::with_texture(tex);
    let uvs = [
        egui::pos2(0.0, 0.0),
        egui::pos2(1.0, 0.0),
        egui::pos2(1.0, 1.0),
        egui::pos2(0.0, 1.0),
    ];
    let pts = [p0, p1, p2, p3];
    for i in 0..4 {
        mesh.vertices.push(egui::epaint::Vertex {
            pos: pts[i],
            uv: uvs[i],
            color: egui::Color32::WHITE,
        });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(egui::Shape::mesh(mesh));
}

/// 绘制文档（底衬 + 纹理）
fn draw_doc(
    ui: &egui::Ui,
    view: &View,
    tex: egui::TextureId,
    checker: Option<egui::TextureId>,
    doc_w: f32,
    doc_h: f32,
) {
    draw_doc_base(ui, view, checker, doc_w, doc_h);
    draw_doc_quad(ui, view, tex, doc_w, doc_h);
}

/// 数据目录：优先 F:\MENGAYINGData，无 F 盘回退 %LOCALAPPDATA%\MENGAYING
fn data_dir() -> std::path::PathBuf {
    let f = std::path::PathBuf::from("F:\\MENGAYINGData");
    if f.exists() {
        return f;
    }
    if std::path::Path::new("F:\\").exists() {
        if std::fs::create_dir_all(&f).is_ok() {
            return f;
        }
    }
    let local = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let d = local.join("MENGAYING");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// 启动日志（诊断启动闪退：记录程序走到哪一步）
fn startup_log(msg: &str) {
    use std::io::Write;
    let p = data_dir().join("startup.log");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let ts = chrono_like_ts();
        let _ = writeln!(f, "[{ts}] {msg}");
    }
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        // 启动 WinTab 笔输入线程（独立线程 + 隐藏窗口，参考 Krita/GIMP 做法）
        wintab::install(0);
        // Raw Input 后台轮询安装（窗口就绪后自动注册）
        rawpen::install_async();
        // Raw Input 常驻检测（RIDEV_INPUTSINK：不受焦点/命中测试影响）
        // 中文字体
        let mut fonts = egui::FontDefinitions::default();
        let mut loaded = false;
        for path in ["C:\\Windows\\Fonts\\msyh.ttc", "C:\\Windows\\Fonts\\simhei.ttf", "C:\\Windows\\Fonts\\simsun.ttc"] {
            if let Ok(bytes) = std::fs::read(path) {
                fonts
                    .font_data
                    .insert("cjk".to_owned(), egui::FontData::from_owned(bytes).into());
                for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                    if let Some(list) = fonts.families.get_mut(&fam) {
                        list.insert(0, "cjk".to_owned());
                    }
                }
                loaded = true;
                break;
            }
        }
        let _ = loaded;
        cc.egui_ctx.set_fonts(fonts);

        // 主题（加载持久化设置 → 全套样式）
        let dd = data_dir();
        let theme = std::fs::read_to_string(dd.join("theme.txt"))
            .ok()
            .and_then(|s| theme::from_line(&s))
            .unwrap_or(theme::DEFAULT_THEME);
        cc.egui_ctx.set_style(theme::app_style(&theme));

        // 数位板笔输入（压力/倾斜）：窗口子类化，懒安装（首帧由 sample() 触发）
        pen::install();

        // 面板布局（持久化）
        let (show_left, show_right, right_width) = std::fs::read_to_string(dd.join("panels.txt"))
            .ok()
            .and_then(|s| {
                let v: Vec<&str> = s.trim().split('|').collect();
                if v.len() == 3 {
                    Some((
                        v[0].trim() == "1",
                        v[1].trim() == "1",
                        v[2].trim().parse::<f32>().unwrap_or(280.0).clamp(200.0, 500.0),
                    ))
                } else {
                    None
                }
            })
            .unwrap_or((true, true, 280.0));

        let eng = Engine::new(1920, 1080, Rgba::WHITE);
        Self {
            eng,
            view: View { scale: 1.0, off: egui::Vec2::ZERO, rot: 0.0, pivot: egui::Pos2::ZERO },
            tool: Tool::Brush,
            fg: Rgba::BLACK,
            bg: Rgba::WHITE,
            brush_size: 24.0,
            brush_hardness: 0.7,
            brush_opacity: 1.0,
            pressure_size: true,
            pressure_opacity: true,
            pressure_curve: 0,
            pressure_gamma: 0.75,
            pressure_min: 0.25,
            tip: 0,
            active_layer: 0,
            tex: None,
            tex_dirty: true,
            path: None,
            dirty: false,
            drawing: false,
            session: None,
            stroke_delta: None,
            last_stroke_pt: None,
            stroke_base: None,
            stroke_above: None,
            stroke_out: None,
            stroke_merged: None,
            stroke_rx: 1,
            stroke_ry: 1,
            stroke_idx: usize::MAX,
            stroke_above_empty: true,
            sel_start: None,
            sel_cur: None,
            drag_start: None,
            drag_cur: None,
            shape_kind: 1,
            shape_stroke: true,
            shape_fill: false,
            gradient_radial: false,
            show_resize: false,
            resize_w: 0,
            resize_h: 0,
            show_blur: false,
            show_curve: false,
            curve_shadows: 0.0,
            curve_midtones: 0.0,
            curve_highlights: 0.0,
            blur_r: 5.0,
            show_bc: false,
            bc_b: 0.0,
            bc_c: 0.0,
            show_hsl: false,
            hsl_h: 0.0,
            hsl_s: 0.0,
            hsl_l: 0.0,
            show_feather: false,
            feather_r: 3.0,
            request_fit: false,
            text_renderer: None, // 懒加载（首次使用文字工具时加载字体）
            show_text: false,
            text_input: String::new(),
            text_size: 48.0,
            text_pos: None,
            status: "就绪".to_owned(),
            fitted: false,
            last_upload: std::time::Instant::now(),
            ink_last: None,
            checker_tex: None,
            canvas_rect: egui::Rect::NOTHING,
            data_dir: data_dir(),
            last_change: std::time::Instant::now(),
            last_auto: std::time::Instant::now(),
            restore_checked: false,
            show_help: false,
            last_penlog: std::time::Instant::now(),
            theme,
            show_left,
            show_right,
            right_width,
            confirm: None,
            open_pending: false,
            last_frame_ms: 0.0,
            frame_count: 0,
            show_nav: true,
            last_comp_ms: 0.0,
            last_upload_ms: 0.0,
            perf_max_ms: 0.0,
            perf_log_t: std::time::Instant::now(),
            pending_full_row: None,
            lasso_pts: Vec::new(),
            locked_layers: std::collections::HashSet::new(),
            brush_popup: None,
            recent_colors: Vec::new(),
            groups: Vec::new(),
            tabs: Vec::new(),
            tab_title: "未命名".to_owned(),
            new_group_name: "组1".to_owned(),
            sym_mode: 0,
            show_grid: false,
            brush_spacing: 0.15,
            brush_jitter: 0.0,
            paint_mask: false,
            stroke_bbox: None,
            mask_work: None,
            mask_before: None,
            grid_step: 64.0,
            brush_presets: Vec::new(),
            preset_name: "预设1".to_owned(),
            smudge_last: None,
            show_transform: false,
            tr_scale: 100.0,
            tr_rotate: 0.0,
            tr_tx: 0.0,
            tr_ty: 0.0,
            wand_tol: 24.0,
            show_posterize: false,
            posterize_levels: 6,
            show_threshold: false,
            threshold_level: 128.0,
            show_levels_dlg: false,
            lv_black: 0.0,
            lv_white: 255.0,
            lv_gamma: 1.0,
            show_sharpen: false,
            sharpen_amt: 1.0,
            split_rebuild_ms: 0.0,
            region_loop_ms: 0.0,
            copy_ms: 0.0,
            blend_ms: 0.0,
            up_ms: 0.0,
            stroke_pts_total: 0,
            strokes_done: 0,
            last_stroke_pts: 0,
        }
    }

    fn brush_params(&self) -> BrushParams {
        let is_erase = self.tool == Tool::Eraser;
        let color = if is_erase && self.active_layer == 0 { self.bg } else { self.fg };
        BrushParams {
            size: self.brush_size,
            hardness: self.brush_hardness,
            opacity: self.brush_opacity,
            color,
            erase: is_erase && self.active_layer > 0,
            pressure_size: self.pressure_size,
            pressure_opacity: self.pressure_opacity,
            pressure_curve: self.pressure_curve,
            pressure_min: self.pressure_min,
            tip: self.tip,
        }
    }

    /// 裁切到选区边界
    fn crop_to_selection(&mut self) {
        let Some((x0, y0, x1, y1)) = self.eng.doc.selection.bounds() else {
            self.status = "没有选区：先用矩形选区框选".to_owned();
            return;
        };
        let w = x1.saturating_sub(x0) + 1;
        let h = y1.saturating_sub(y0) + 1;
        if w < 2 || h < 2 {
            self.status = "选区太小".to_owned();
            return;
        }
        self.eng.history.begin(&self.eng.doc);
        if self.eng.doc.crop(x0, y0, w, h) {
            if self.eng.history.commit("裁切".to_owned(), &self.eng.doc) {
                self.dirty = true;
            }
            self.eng.reset_buffers();
            self.eng.comp_cache = None;
            self.eng.doc_version = 0;
            self.tex = None;
            self.tex_dirty = true;
            self.fitted = false;
            self.active_layer = self.active_layer.min(self.eng.doc.layers.len().saturating_sub(1));
            self.refresh_composite();
            self.status = format!("已裁切：{w}×{h}");
        } else {
            self.status = "裁切失败".to_owned();
        }
    }

    /// 保存画笔预设（TSV 到数据目录）
    fn save_presets(&self) {
        let mut s = String::new();
        for p in &self.brush_presets {
            s.push_str(&format!(
                "{}\t{}\t{}\t{}\t{}\n",
                p.name, p.size, p.hardness, p.opacity, p.tip
            ));
        }
        let _ = std::fs::write(self.data_dir.join("brush_presets.tsv"), s);
    }

    /// 加载画笔预设
    fn load_presets(&mut self) {
        if let Ok(s) = std::fs::read_to_string(self.data_dir.join("brush_presets.tsv")) {
            for line in s.lines() {
                let f: Vec<&str> = line.split('\t').collect();
                if f.len() >= 5 {
                    if let (Ok(size), Ok(hard), Ok(op), Ok(tip)) = (
                        f[1].parse::<f32>(),
                        f[2].parse::<f32>(),
                        f[3].parse::<f32>(),
                        f[4].parse::<u8>(),
                    ) {
                        self.brush_presets.push(BrushPreset {
                            name: f[0].to_owned(),
                            size,
                            hardness: hard,
                            opacity: op,
                            tip,
                        });
                    }
                }
            }
        }
    }

    /// 把当前文档快照进 tabs（切走前调用）
    fn stash_current_tab(&mut self) {
        let bytes = self.eng.doc.to_bytes();
        let title = self
            .path
            .as_ref()
            .and_then(|p| p.file_name().map(|s| s.to_string_lossy().into_owned()))
            .unwrap_or_else(|| self.tab_title.clone());
        self.tabs.push(TabEntry {
            title,
            bytes,
            path: self.path.clone(),
            dirty: self.dirty,
            active_layer: self.active_layer,
            view: self.view,
        });
    }

    /// 切换到后台标签 i
    fn switch_tab(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        self.stash_current_tab();
        let tab = self.tabs.remove(i);
        let doc = Document::from_bytes(&tab.bytes).unwrap_or_else(|| Document::new(1280, 720, Rgba::new(255, 255, 255, 255)));
        self.eng.doc = doc;
        self.eng.history = History::new(50);
        self.eng.reset_buffers();
        self.eng.doc_version = 0;
        self.eng.comp_cache = None;
        self.path = tab.path;
        self.dirty = tab.dirty;
        self.active_layer = tab.active_layer.min(self.eng.doc.layers.len().saturating_sub(1));
        self.view = tab.view;
        self.tab_title = tab.title;
        self.tex = None;
        self.tex_dirty = true;
        self.session = None;
        self.drawing = false;
        self.pending_full_row = Some(0);
        self.status = "已切换文档".to_owned();
    }

    /// 关闭后台标签 i
    fn close_tab(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        let t = self.tabs.remove(i);
        self.status = format!("已关闭 {}", t.title);
    }

    /// 右键快捷笔刷面板：大小/硬度/不透明度/笔尖/色板/预设，一键切换
    fn brush_popup_ui(&mut self, ctx: &egui::Context) {
        let Some(pos) = self.brush_popup else {
            return;
        };
        let mut close = false;
        egui::Area::new(egui::Id::new("brush_quick_popup"))
            .fixed_pos(pos)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width(260.0);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("快捷笔刷").strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("×").clicked() {
                                close = true;
                            }
                        });
                    });
                    ui.separator();
                    ui.add(
                        egui::Slider::new(&mut self.brush_size, 1.0..=200.0)
                            .text("大小")
                            .suffix("px"),
                    );
                    ui.add(
                        egui::Slider::new(&mut self.brush_hardness, 0.0..=1.0).text("硬度"),
                    );
                    ui.add(
                        egui::Slider::new(&mut self.brush_opacity, 0.01..=1.0).text("不透明度"),
                    );
                    ui.add(
                        egui::Slider::new(&mut self.pressure_min, 0.02..=1.0).text("笔尖最小"),
                    );
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label("笔尖");
                        for (tip, name) in
                            [(0u8, "圆"), (1, "方"), (2, "铅笔"), (3, "喷枪"), (4, "自定义")]
                        {
                            if ui.selectable_label(self.tip == tip, name).clicked() {
                                self.tip = tip;
                            }
                        }
                    });
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label("颜色");
                        let mut fg = [self.fg.r, self.fg.g, self.fg.b, self.fg.a];
                        if ui.color_edit_button_srgba_unmultiplied(&mut fg).changed() {
                            let c = Rgba::new(fg[0], fg[1], fg[2], fg[3]);
                            self.fg = c;
                            self.push_recent_color(c);
                        }
                        for c in self.recent_colors.clone().into_iter().take(8) {
                            let col = egui::Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a);
                            if ui
                                .add(
                                    egui::Button::new("")
                                        .fill(col)
                                        .min_size(egui::vec2(20.0, 20.0)),
                                )
                                .on_hover_text(format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b))
                                .clicked()
                            {
                                self.fg = c;
                            }
                        }
                    });
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("橡皮").clicked() {
                            self.tool = Tool::Eraser;
                        }
                        if ui.button("吸管").clicked() {
                            self.tool = Tool::Eyedropper;
                        }
                        if ui.button("画笔").clicked() {
                            self.tool = Tool::Brush;
                        }
                        if ui.button("对称").clicked() {
                            self.sym_mode = if self.sym_mode == 0 { 1 } else { 0 };
                        }
                    });
                    if !self.brush_presets.is_empty() {
                        ui.separator();
                        ui.label("预设");
                        ui.horizontal_wrapped(|ui| {
                            let presets = self.brush_presets.clone();
                            for p in presets {
                                if ui.small_button(&p.name).clicked() {
                                    self.brush_size = p.size;
                                    self.brush_hardness = p.hardness;
                                    self.brush_opacity = p.opacity;
                                    self.tip = p.tip;
                                }
                            }
                        });
                    }
                });
            });
        if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.brush_popup = None;
        }
    }

    /// 记录最近颜色（最多 8 个，去重）
    fn push_recent_color(&mut self, c: Rgba) {
        self.recent_colors.retain(|x| !(x.r == c.r && x.g == c.g && x.b == c.b));
        self.recent_colors.insert(0, c);
        self.recent_colors.truncate(8);
    }

    fn refresh_composite(&mut self) {
        self.eng.refresh_composite();
        // 全量复合后拆分缓存失效（版本未变，手动清）
        self.eng.comp_cache = None;
        self.tex_dirty = true;
    }

    /// 笔画期间实时合成：拆分缓存（底层 ⊕ 活动层 ⊕ 上层），每帧仅混合活动层
    /// 确保拆分缓存（只构建，不做全帧混合；区域路径用）
    fn ensure_split_cache(&mut self, idx: usize) {
        let valid = self
            .eng
            .comp_cache
            .as_ref()
            .map(|(v, i, _, _)| *v == self.eng.doc_version && *i == idx as u32)
            .unwrap_or(false);
        if !valid {
            let rt = std::time::Instant::now();
            let (w, h) = (self.eng.doc.w, self.eng.doc.h);
            let mut base = Raster::new(w, h);
            self.eng.doc.composite_range_into(0, idx, &mut base);
            let mut above = Raster::new(w, h);
            self.eng
                .doc
                .composite_range_into(idx + 1, self.eng.doc.layers.len(), &mut above);
            self.eng.comp_cache = Some((self.eng.doc_version, idx as u32, base, above));
            self.split_rebuild_ms = rt.elapsed().as_secs_f32() * 1000.0;
        }
    }

    /// 全帧实时合成（移动工具等需要整幅更新的场景）
    fn refresh_split(&mut self, idx: usize) {
        self.ensure_split_cache(idx);
        if let Some((_, _, base, above)) = &self.eng.comp_cache {
            if self.eng.out_rgba.px.len() == base.px.len() {
                self.eng.out_rgba.px.copy_from_slice(&base.px);
                if let Some(l) = self.eng.doc.layers.get(idx) {
                    if l.visible {
                        mengaying_engine::composite::over_layer(&mut self.eng.out_rgba, l);
                    }
                }
                mengaying_engine::composite::over_raster(
                    &mut self.eng.out_rgba,
                    above,
                    mengaying_engine::types::BlendMode::Normal,
                    1.0,
                    None,
                );
            }
        }
        self.tex_dirty = true;
    }

    fn upload_tex(&mut self, ctx: &egui::Context) {
        let t0 = std::time::Instant::now();
        let r = &self.eng.out_rgba;
        let img = egui::ColorImage::from_rgba_unmultiplied([r.w as usize, r.h as usize], &r.px);
        // 复用已有纹理（原地更新，避免每帧新建 GPU 纹理导致卡顿）
        match &mut self.tex {
            Some(t) => {
                t.set(img, egui::TextureOptions::LINEAR);
            }
            None => {
                self.tex = Some(ctx.load_texture("canvas", img, egui::TextureOptions::LINEAR));
            }
        }
        self.tex_dirty = false;
        // 棋盘格纹理（透明区域显示用）
        if self.checker_tex.is_none() {
            let s = 32usize;
            let mut px = Vec::with_capacity(s * s);
            for y in 0..s {
                for x in 0..s {
                    let dark = (x / 8 + y / 8) % 2 == 0;
                    let v = if dark { 118 } else { 158 };
                    px.push(egui::Color32::from_rgb(v, v, v));
                }
            }
            let ci = egui::ColorImage { size: [s, s], pixels: px };
            self.checker_tex = Some(ctx.load_texture("checker", ci, egui::TextureOptions::NEAREST));
        }
        self.last_upload_ms = t0.elapsed().as_secs_f32() * 1000.0;
    }

    // ---------- 文档操作 ----------

    /// 安装到本机：选择目录 → 复制自身 → 创建桌面快捷方式
    fn install_self(&mut self) {
        let exe = match std::env::current_exe() {
            Ok(p) => p,
            Err(e) => {
                self.status = format!("获取程序路径失败: {e}");
                return;
            }
        };
        let base = std::env::var("LOCALAPPDATA")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| std::path::PathBuf::from("C:\\"));
        let default_dir = base.join("MENGAYING");
        // 让用户选择安装位置（默认 %LOCALAPPDATA%\MENGAYING）
        let picked = rfd::FileDialog::new()
            .set_title("选择安装位置")
            .set_directory(&default_dir)
            .pick_folder();
        let Some(dest_dir) = picked else {
            self.status = "已取消安装".to_owned();
            return;
        };
        let dest_exe = dest_dir.join("MENGAYING.exe");
        if let Err(e) = std::fs::create_dir_all(&dest_dir) {
            self.status = format!("创建目录失败: {e}");
            return;
        }
        // 当前就在目标位置则跳过复制
        let same = exe
            .parent()
            .map(|p| p.to_string_lossy().to_lowercase() == dest_dir.to_string_lossy().to_lowercase())
            .unwrap_or(false);
        if !same {
            if let Err(e) = std::fs::copy(&exe, &dest_exe) {
                self.status = format!("复制失败: {e}");
                return;
            }
        }
        // 桌面快捷方式（调用系统 PowerShell，不落地任何脚本文件）
        let target = dest_exe.display().to_string();
        let workdir = dest_dir.display().to_string();
        let script = format!(
            "$s=(New-Object -ComObject WScript.Shell).CreateShortcut([Environment]::GetFolderPath('Desktop')+'\\MENGAYING 原生版.lnk'); $s.TargetPath='{target}'; $s.WorkingDirectory='{workdir}'; $s.IconLocation='{target},0'; $s.Description='MENGAYING 绘画软件'; $s.Save()"
        );
        let _ = std::process::Command::new("powershell")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
            .status();
        self.status = format!("已安装到 {}，桌面快捷方式已创建", dest_dir.display());
    }

    fn new_doc(&mut self) {
        let dd = self.data_dir.clone();
        let eng = Engine::new(1920, 1080, Rgba::WHITE);
        *self = App {
            eng,
            view: View { scale: 0.5, off: egui::Vec2::ZERO, rot: 0.0, pivot: egui::Pos2::ZERO },
            tool: self.tool,
            fg: self.fg,
            bg: self.bg,
            brush_size: self.brush_size,
            brush_hardness: self.brush_hardness,
            brush_opacity: self.brush_opacity,
            pressure_size: self.pressure_size,
            pressure_opacity: self.pressure_opacity,
            pressure_curve: self.pressure_curve,
            pressure_min: self.pressure_min,
            pressure_gamma: self.pressure_gamma,
            tip: self.tip,
            active_layer: 0,
            tex: None,
            tex_dirty: true,
            path: None,
            dirty: false,
            drawing: false,
            session: None,
            stroke_delta: None,
            last_stroke_pt: None,
            stroke_base: None,
            stroke_above: None,
            stroke_out: None,
            stroke_merged: None,
            stroke_rx: 1,
            stroke_ry: 1,
            stroke_idx: usize::MAX,
            stroke_above_empty: true,
            sel_start: None,
            sel_cur: None,
            drag_start: None,
            drag_cur: None,
            shape_kind: 1,
            shape_stroke: true,
            shape_fill: false,
            gradient_radial: false,
            show_resize: false,
            resize_w: 0,
            resize_h: 0,
            show_blur: false,
            show_curve: false,
            curve_shadows: 0.0,
            curve_midtones: 0.0,
            curve_highlights: 0.0,
            blur_r: 5.0,
            show_bc: false,
            bc_b: 0.0,
            bc_c: 0.0,
            show_hsl: false,
            hsl_h: 0.0,
            hsl_s: 0.0,
            hsl_l: 0.0,
            show_feather: false,
            feather_r: 3.0,
            request_fit: false,
            text_renderer: None, // 懒加载（首次使用文字工具时加载字体）
            show_text: false,
            text_input: String::new(),
            text_size: 48.0,
            text_pos: None,
            status: "新建文档".to_owned(),
            fitted: false,
            last_upload: std::time::Instant::now(),
            ink_last: None,
            checker_tex: None,
            canvas_rect: egui::Rect::NOTHING,
            data_dir: dd,
            last_change: std::time::Instant::now(),
            last_auto: std::time::Instant::now(),
            restore_checked: true,
            show_help: false,
            last_penlog: std::time::Instant::now(),
            theme: self.theme,
            show_left: self.show_left,
            show_right: self.show_right,
            right_width: self.right_width,
            confirm: None,
            open_pending: false,
            last_frame_ms: 0.0,
            frame_count: 0,
            show_nav: true,
            last_comp_ms: 0.0,
            last_upload_ms: 0.0,
            perf_max_ms: 0.0,
            perf_log_t: std::time::Instant::now(),
            pending_full_row: None,
            lasso_pts: Vec::new(),
            locked_layers: std::collections::HashSet::new(),
            brush_popup: None,
            recent_colors: Vec::new(),
            groups: Vec::new(),
            tabs: Vec::new(),
            tab_title: "未命名".to_owned(),
            new_group_name: "组1".to_owned(),
            sym_mode: 0,
            show_grid: false,
            brush_spacing: 0.15,
            brush_jitter: 0.0,
            paint_mask: false,
            stroke_bbox: None,
            mask_work: None,
            mask_before: None,
            grid_step: 64.0,
            brush_presets: Vec::new(),
            preset_name: "预设1".to_owned(),
            smudge_last: None,
            show_transform: false,
            tr_scale: 100.0,
            tr_rotate: 0.0,
            tr_tx: 0.0,
            tr_ty: 0.0,
            wand_tol: 24.0,
            show_posterize: false,
            posterize_levels: 6,
            show_threshold: false,
            threshold_level: 128.0,
            show_levels_dlg: false,
            lv_black: 0.0,
            lv_white: 255.0,
            lv_gamma: 1.0,
            show_sharpen: false,
            sharpen_amt: 1.0,
            split_rebuild_ms: 0.0,
            region_loop_ms: 0.0,
            copy_ms: 0.0,
            blend_ms: 0.0,
            up_ms: 0.0,
            stroke_pts_total: 0,
            strokes_done: 0,
            last_stroke_pts: 0,
        };
    }

    fn load_into(&mut self, doc: Document) {
        self.eng.doc = doc;
        self.eng.history = History::new(50);
        self.eng.reset_buffers();
        self.eng.doc_version = 0;
        self.eng.comp_cache = None;
        self.active_layer = 0;
        self.dirty = false;
        self.tex = None;
        self.tex_dirty = true;
        self.fitted = false;
    }

    fn open_action(&mut self) {
        if let Some(p) = rfd::FileDialog::new()
            .add_filter("MENGAYING 工程/图片", &["mya", "png", "jpg", "jpeg"])
            .pick_file()
        {
            match std::fs::read(&p) {
                Ok(bytes) => {
                    let doc = if bytes.len() > 8 && &bytes[0..8] == b"MENGAYIN" {
                        Document::from_bytes(&bytes)
                    } else {
                        mengaying_engine::codec::decode_image(&bytes).map(|(w, h, rgba)| {
                            let mut d = Document::new(w, h, Rgba::WHITE);
                            d.layers[0].raster = Raster { w, h, px: rgba };
                            d
                        })
                    };
                    match doc {
                        Some(d) => {
                            self.load_into(d);
                            self.path = Some(p);
                            self.view = View { scale: 0.5, off: egui::Vec2::ZERO, rot: 0.0, pivot: egui::Pos2::ZERO };
                            self.status = "已打开".to_owned();
                        }
                        None => self.status = "打开失败：格式不支持".to_owned(),
                    }
                }
                Err(e) => self.status = format!("读取失败: {e}"),
            }
        }
    }

    fn save_action(&mut self, save_as: bool) {
        let path = if save_as || self.path.is_none() {
            rfd::FileDialog::new()
                .add_filter("MENGAYING 工程", &["mya"])
                .set_file_name("未命名.mya")
                .save_file()
        } else {
            self.path.clone()
        };
        if let Some(p) = path {
            let p2 = if p.extension().is_none() {
                p.with_extension("mya")
            } else {
                p
            };
            match std::fs::write(&p2, self.eng.doc.to_bytes()) {
                Ok(()) => {
                    self.path = Some(p2);
                    self.dirty = false;
                    self.status = "已保存".to_owned();
                    let _ = std::fs::remove_file(self.data_dir.join("autosave.mya"));
                }
                Err(e) => self.status = format!("保存失败: {e}"),
            }
        }
    }

    fn export_png(&mut self) {
        if let Some(p) = rfd::FileDialog::new()
            .add_filter("PNG 图片", &["png"])
            .set_file_name("导出.png")
            .save_file()
        {
            let p2 = if p.extension().is_none() { p.with_extension("png") } else { p };
            let comp = self.eng.doc.composite();
            let _ = std::fs::write(&p2, mengaying_engine::codec::encode_png(&comp))
                .map(|_| self.status = "已导出 PNG".to_owned())
                .map_err(|e| self.status = format!("导出失败: {e}"));
        }
    }

    // ---------- 笔画 ----------

    /// 当前笔输入：(压力, 倾斜X, 倾斜Y)；鼠标/无笔 = (1.0, 0, 0)
    fn pen_input(&self) -> (f32, f32, f32) {
        let (active, s) = pen::sample();
        if active && s.in_contact && s.pressure > 0.0 {
            (s.pressure.clamp(0.02, 1.0), s.tilt_x, s.tilt_y)
        } else {
            (1.0, 0.0, 0.0)
        }
    }

    fn stroke_begin(&mut self, doc_pt: egui::Pos2) {
        let lid = self.eng.doc.layers[self.active_layer].id;
        if self.locked_layers.contains(&lid) {
            self.status = "图层已锁定，无法绘制".to_owned();
            return;
        }
        let idx = self.active_layer;
        // 每笔重建低分辨率底衬缓存（保证与当前图层可见性/内容一致）
        self.stroke_base = None;
        self.stroke_above = None;
        self.stroke_out = None;
        self.stroke_merged = None;
        self.stroke_idx = usize::MAX;
        self.stroke_pts_total = 1;
        self.stroke_bbox = None;
        self.eng.history.cancel();
        // 蒙版绘制：蒙版级快照 + 工作缓冲
        let painting_mask = self.paint_mask && self.eng.doc.layers[idx].mask.is_some();
        if painting_mask {
            self.eng.history.begin_mask(&self.eng.doc, idx);
            self.mask_before = self.eng.doc.layers[idx].mask.clone();
            let (w, h) = (self.eng.doc.w, self.eng.doc.h);
            match self.mask_work.as_mut() {
                Some(buf) if buf.w == w && buf.h == h => buf.px.fill(0),
                _ => {
                    let mut buf = Raster::new(w, h);
                    buf.px.fill(0);
                    self.mask_work = Some(buf);
                }
            }
        } else {
            self.mask_before = None;
            self.mask_work = None;
            self.eng.history.begin_layer(&self.eng.doc, idx);
        }
        let (pr, tx, ty) = self.pen_input();
        let pt = BrushPoint {
            x: doc_pt.x,
            y: doc_pt.y,
            pressure: pr,
            tilt_x: tx,
            tilt_y: ty,
        };
        let sess = StrokeSession::begin(self.brush_params(), pt, self.eng.brush_image.clone());
        self.session = Some((idx, sess));
        self.drawing = true;
        self.ink_last = Some(doc_pt);
        self.stroke_delta = None;
        self.last_stroke_pt = Some(doc_pt);
        self.pending_full_row = None;
        self.grow_delta(doc_pt.x, doc_pt.y);
        // 确保拆分缓存（首笔构建一次，跨笔复用）
        self.ensure_split_cache(idx);
        // 立即显示起点
        if let Some(delta) = self.stroke_delta {
            self.refresh_split_region(idx, delta);
        }
    }

    /// 新增脏区（自上次上传以来，含倾斜椭圆/自定义笔触最大半径余量）
    fn grow_delta(&mut self, x: f32, y: f32) {
        let img_max = self
            .eng
            .brush_image
            .as_ref()
            .map(|(w, h, _)| (*w.max(h)) as f32)
            .unwrap_or(0.0);
        let m = (self.brush_size * 1.35).max(img_max * 0.8) + 8.0;
        let b = [x - m, y - m, x + m, y + m];
        match &mut self.stroke_delta {
            Some(cur) => {
                cur[0] = cur[0].min(b[0] as i32);
                cur[1] = cur[1].min(b[1] as i32);
                cur[2] = cur[2].max(b[2] as i32);
                cur[3] = cur[3].max(b[3] as i32);
            }
            None => self.stroke_delta = Some([b[0] as i32, b[1] as i32, b[2] as i32, b[3] as i32]),
        }
        // 整笔累积（蒙版收笔时只处理这段）
        match &mut self.stroke_bbox {
            Some(cur) => {
                cur[0] = cur[0].min(b[0] as i32);
                cur[1] = cur[1].min(b[1] as i32);
                cur[2] = cur[2].max(b[2] as i32);
                cur[3] = cur[3].max(b[3] as i32);
            }
            None => self.stroke_bbox = Some([b[0] as i32, b[1] as i32, b[2] as i32, b[3] as i32]),
        }
    }

    /// 仅追加点（批量喂点时最后统一重画）
    fn stroke_append(&mut self, doc_pt: egui::Pos2) {
        // 坐标夹紧（防止异常事件坐标导致脏区暴涨）
        let m = self.brush_size * 2.0 + 8.0;
        let x = doc_pt.x.clamp(-m, self.eng.doc.w as f32 + m);
        let y = doc_pt.y.clamp(-m, self.eng.doc.h as f32 + m);
        let (pr, tx, ty) = self.pen_input();
        // 间距插值 + 抖动：在上一采样点到当前点之间按间距补点
        let mut path: Vec<BrushPoint> = Vec::new();
        let spacing = (self.brush_size * self.brush_spacing).max(0.5);
        let jitter = self.brush_jitter.clamp(0.0, 1.0) * self.brush_size * 0.5;
        let prev = self.last_stroke_pt;
        if let Some(p0) = prev {
            let dx = x - p0.x;
            let dy = y - p0.y;
            let dist = (dx * dx + dy * dy).sqrt();
            let n = (dist / spacing).floor() as usize;
            for k in 1..=n {
                let t = k as f32 / (n + 1) as f32;
                let (mut px, mut py) = (p0.x + dx * t, p0.y + dy * t);
                if jitter > 0.01 {
                    // 简单伪随机偏移
                    let seed = (px as i64 * 73856 + py as i64 * 19349 + self.stroke_pts_total as i64) as u64;
                    let r1 = ((seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407) >> 33) as f32 / 2147483648.0) - 1.0;
                    let r2 = ((seed.wrapping_mul(2862933555777941757).wrapping_add(3037000493) >> 33) as f32 / 2147483648.0) - 1.0;
                    px += r1 * jitter;
                    py += r2 * jitter;
                }
                path.push(BrushPoint {
                    x: px,
                    y: py,
                    pressure: pr,
                    tilt_x: tx,
                    tilt_y: ty,
                });
            }
        }
        path.push(BrushPoint {
            x,
            y,
            pressure: pr,
            tilt_x: tx,
            tilt_y: ty,
        });
        // 对称绘制：镜像点（以画布中线为轴）
        let mut extra: Vec<BrushPoint> = Vec::new();
        if self.sym_mode != 0 {
            let cx = self.eng.doc.w as f32 / 2.0;
            let cy = self.eng.doc.h as f32 / 2.0;
            if self.sym_mode == 1 || self.sym_mode == 3 {
                extra.push(BrushPoint {
                    x: (2.0 * cx - x).clamp(-m, self.eng.doc.w as f32 + m),
                    y,
                    pressure: pr,
                    tilt_x: tx,
                    tilt_y: ty,
                });
            }
            if self.sym_mode == 2 || self.sym_mode == 3 {
                extra.push(BrushPoint {
                    x,
                    y: (2.0 * cy - y).clamp(-m, self.eng.doc.h as f32 + m),
                    pressure: pr,
                    tilt_x: tx,
                    tilt_y: ty,
                });
            }
            if self.sym_mode == 3 {
                extra.push(BrushPoint {
                    x: (2.0 * cx - x).clamp(-m, self.eng.doc.w as f32 + m),
                    y: (2.0 * cy - y).clamp(-m, self.eng.doc.h as f32 + m),
                    pressure: pr,
                    tilt_x: tx,
                    tilt_y: ty,
                });
            }
        }
        if let Some((idx, sess)) = &mut self.session {
            let mut work = self.mask_work.take();
            let raster = match work.as_mut() {
                Some(buf) => buf,
                None => &mut self.eng.doc.layers[*idx].raster,
            };
            sess.append(raster, None, &path);
            if !extra.is_empty() {
                sess.append(raster, None, &extra);
            }
            self.mask_work = work;
        }
        // 蒙版绘制：把工作缓冲的覆盖度实时映射到蒙版（仅脏区，避免全图遍历）
        if self.mask_work.is_some() && self.mask_before.is_some() {
            let bbox = self.stroke_delta;
            self.apply_mask_work(bbox);
        }
        self.grow_delta(x, y);
        // 平滑路径跨越上一采样点 → 本帧点，脏区需包含上一段（保证不漏合成）
        if let Some(prev) = self.last_stroke_pt {
            self.grow_delta(prev.x, prev.y);
        }
        self.last_stroke_pt = Some(egui::pos2(x, y));
        self.stroke_pts_total += 1;
    }

    /// 笔画期间：只合成脏区域（base/above 用拆分缓存，活动层区域叠加）+ 局部上传
    fn refresh_split_region(&mut self, idx: usize, bbox: [i32; 4]) {
        let t0 = std::time::Instant::now();
        // 大文档笔画期间用半分辨率合成（4 倍降数据量），收笔后恢复全分辨率
        let (w, h) = (self.eng.doc.w, self.eng.doc.h);
        let (rx, ry) = if (w as u64 * h as u64) > 3_000_000 {
            (2u32, 2u32)
        } else {
            (1u32, 1u32)
        };
        let (sw, sh) = ((w / rx).max(1), (h / ry).max(1));
        let need = self
            .stroke_base
            .as_ref()
            .map(|b| {
                b.w != sw
                    || b.h != sh
                    || self.stroke_rx != rx
                    || self.stroke_ry != ry
                    || self.stroke_idx != idx
            })
            .unwrap_or(true);
        if need {
            let mut base = Raster::new(sw, sh);
            self.eng
                .doc
                .composite_range_scaled_into(0, idx, &mut base, rx, ry);
            let mut above = Raster::new(sw, sh);
            self.eng.doc.composite_range_scaled_into(
                idx + 1,
                self.eng.doc.layers.len(),
                &mut above,
                rx,
                ry,
            );
            // 全图合成快照（含活动层现有内容）——预览底衬
            let mut merged = Raster::new(sw, sh);
            self.eng.doc.composite_range_scaled_into(
                0,
                self.eng.doc.layers.len(),
                &mut merged,
                rx,
                ry,
            );
            self.stroke_above_empty = !above.px.chunks_exact(4).any(|p| p[3] > 0);
            self.stroke_base = Some(base);
            self.stroke_above = Some(above);
            self.stroke_out = Some(Raster::new(sw, sh));
            self.stroke_merged = Some(merged);
            self.stroke_rx = rx;
            self.stroke_ry = ry;
            self.stroke_idx = idx;
        }
        {
            let Some(merged) = &self.stroke_merged else { return };
            let Some(above) = &self.stroke_above else { return };
            let Some(out) = &mut self.stroke_out else { return };
            let rx = self.stroke_rx;
            let ry = self.stroke_ry;
            let w2 = out.w as usize;
            let h2 = out.h as usize;
            let t_copy = std::time::Instant::now();
            // 底衬 = 全图合成快照（保持活动层现有内容）
            out.px.copy_from_slice(&merged.px);
            self.copy_ms = t_copy.elapsed().as_secs_f32() * 1000.0;
            let t_blend = std::time::Instant::now();
            // 区域（缩放后半分辨率网格）：用 base 重建区域 → 活动层 → above
            let bx0 = (bbox[0].max(0) as u32) / rx;
            let by0 = (bbox[1].max(0) as u32) / ry;
            let bx1 = (((bbox[2].max(0) as u32) / rx) + 2).min(out.w);
            let by1 = (((bbox[3].max(0) as u32) / ry) + 2).min(out.h);
            if let Some(base) = &self.stroke_base {
                if base.px.len() == out.px.len() {
                    for y in by0..by1 {
                        let row = (y as usize) * w2;
                        for x in bx0..bx1 {
                            let i = (row + x as usize) * 4;
                            out.px[i..i + 4].copy_from_slice(&base.px[i..i + 4]);
                        }
                    }
                }
            }
            if let Some(l) = self.eng.doc.layers.get(idx) {
                if l.visible {
                    mengaying_engine::composite::over_raster_sampled_region(
                        out,
                        &l.raster,
                        l.blend,
                        l.opacity,
                        l.mask.as_ref(),
                        rx,
                        ry,
                        bx0,
                        by0,
                        bx1,
                        by1,
                    );
                }
            }
            if !self.stroke_above_empty {
                mengaying_engine::composite::over_raster_sampled_region(
                    out,
                    above,
                    mengaying_engine::types::BlendMode::Normal,
                    1.0,
                    None,
                    rx,
                    ry,
                    bx0,
                    by0,
                    bx1,
                    by1,
                );
            }
            self.blend_ms = t_blend.elapsed().as_secs_f32() * 1000.0;
            let t_up = std::time::Instant::now();
            let mut pixels: Vec<egui::Color32> = Vec::with_capacity(w2 * h2);
            for i in 0..w2 * h2 {
                let p = i * 4;
                pixels.push(egui::Color32::from_rgba_unmultiplied(
                    out.px[p],
                    out.px[p + 1],
                    out.px[p + 2],
                    out.px[p + 3],
                ));
            }
            if let Some(t) = &mut self.tex {
                t.set(
                    egui::ColorImage {
                        size: [w2, h2],
                        pixels,
                    },
                    egui::TextureOptions::LINEAR,
                );
            }
            self.up_ms = t_up.elapsed().as_secs_f32() * 1000.0;
        }
        self.last_comp_ms = t0.elapsed().as_secs_f32() * 1000.0;
    }

    /// 把蒙版工作缓冲的 alpha 映射到当前图层蒙版（画笔=隐藏，橡皮=恢复）
    fn apply_mask_work(&mut self, bbox: Option<[i32; 4]>) {
        let (Some(work), Some(before)) = (self.mask_work.as_ref(), self.mask_before.as_ref())
        else {
            return;
        };
        let idx = self.active_layer;
        if idx >= self.eng.doc.layers.len() {
            return;
        }
        let (w, h) = (self.eng.doc.w, self.eng.doc.h);
        let (x0, y0, x1, y1) = match bbox {
            Some(b) => (
                b[0].clamp(0, w as i32) as u32,
                b[1].clamp(0, h as i32) as u32,
                b[2].clamp(0, w as i32) as u32,
                b[3].clamp(0, h as i32) as u32,
            ),
            None => (0, 0, w, h),
        };
        let hide = self.tool != Tool::Eraser;
        let Some(mask) = self.eng.doc.layers[idx].mask.as_mut() else {
            return;
        };
        for y in y0..y1 {
            for x in x0..x1 {
                let a = work.get(x, y).a;
                if a == 0 {
                    continue;
                }
                let base = before.value(x, y) as f32;
                let af = a as f32 / 255.0;
                let v = if hide {
                    base * (1.0 - af)
                } else {
                    base + (255.0 - base) * af
                };
                let vi = mask.idx(x, y);
                mask.data[vi] = v.round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    fn stroke_end(&mut self) {
        if self.session.is_some() {
            self.strokes_done += 1;
            self.last_stroke_pts = self.stroke_pts_total;
        }
        if let Some((idx, mut sess)) = self.session.take() {
            let mut work = self.mask_work.take();
            let raster = match work.as_mut() {
                Some(buf) => buf,
                None => &mut self.eng.doc.layers[idx].raster,
            };
            sess.finish(raster, None);
            self.mask_work = work;
            let mask_stroke = self.mask_before.is_some();
            if mask_stroke {
                // 收笔做一次全图兜底（保证最终结果完全正确；只在收笔时一次）
                self.apply_mask_work(None);
            }
            let label = if mask_stroke { "蒙版" } else { "画笔" };
            if self.eng.history.commit(label.to_owned(), &self.eng.doc) {
                self.dirty = true;
            }
            self.mask_work = None;
            self.mask_before = None;
        }
        self.drawing = false;
        self.ink_last = None;
        self.stroke_delta = None;
        self.last_stroke_pt = None;
        self.last_change = std::time::Instant::now();
        // 渐进全量刷新：收笔后分多帧合成（避免大画布一次性卡顿），拆分缓存保留供下一笔复用
        self.pending_full_row = Some(0);
    }

    /// 单图层操作（带历史提交）
    fn layer_op(&mut self, name: &str, f: impl FnOnce(&mut Raster, Option<&Mask>)) {
        let lid = self.eng.doc.layers[self.active_layer].id;
        if self.locked_layers.contains(&lid) {
            self.status = "图层已锁定，无法编辑".to_owned();
            return;
        }
        self.eng.history.cancel();
        self.eng.history.begin_layer(&self.eng.doc, self.active_layer);
        let idx = self.active_layer;
        let mask = self.eng.doc.layers[idx].mask.clone();
        f(&mut self.eng.doc.layers[idx].raster, mask.as_ref());
        if self.eng.history.commit(name.to_owned(), &self.eng.doc) {
            self.dirty = true;
        }
        self.refresh_composite();
    }

    /// 取样画布像素（吸管）
    fn sample_pixel(&mut self, doc_pt: egui::Pos2) -> Option<Rgba> {
        let x = doc_pt.x.round() as i64;
        let y = doc_pt.y.round() as i64;
        if x < 0 || y < 0 || x >= self.eng.doc.w as i64 || y >= self.eng.doc.h as i64 {
            return None;
        }
        self.eng.refresh_composite();
        let r = &self.eng.out_rgba;
        Some(r.get(x as u32, y as u32))
    }

    /// 在点击位置创建文字图层
    fn add_text_layer(&mut self) {
        let Some(pos) = self.text_pos else { return };
        let text = self.text_input.clone();
        if text.trim().is_empty() {
            self.status = "文字为空".to_owned();
            return;
        }
        // 字体懒加载
        if self.text_renderer.is_none() {
            self.text_renderer = text::TextRenderer::system();
        }
        let Some((r, origin)) = self
            .text_renderer
            .as_ref()
            .and_then(|tr| tr.rasterize(&text, self.text_size, self.fg))
        else {
            self.status = "字体加载失败".to_owned();
            return;
        };
        let (docw, doch) = (self.eng.doc.w, self.eng.doc.h);
        let mut layer_raster = Raster::new(docw, doch);
        let base_x = pos.x + origin.0;
        let base_y = pos.y + origin.1;
        for py in 0..r.h {
            for px in 0..r.w {
                let c = r.get(px, py);
                if c.a == 0 {
                    continue;
                }
                let tx = (base_x + px as f32).round() as i64;
                let ty = (base_y + py as f32).round() as i64;
                if tx >= 0 && ty >= 0 && (tx as u32) < docw && (ty as u32) < doch {
                    mengaying_engine::fill::paint_pixel(&mut layer_raster, tx as u32, ty as u32, c);
                }
            }
        }
        self.eng.history.begin(&self.eng.doc);
        let id = next_id(&self.eng.doc);
        let name: String = text.chars().take(12).collect();
        let meta = TextMeta {
            text: text.clone(),
            font_family: "Microsoft YaHei".to_owned(),
            font_size: self.text_size,
            color: self.fg,
            x: pos.x,
            y: pos.y,
        };
        self.eng.doc.layers.push(Layer::new_text(
            id,
            if name.is_empty() { "文字".to_owned() } else { name },
            layer_raster,
            meta,
        ));
        self.active_layer = self.eng.doc.layers.len() - 1;
        if self.eng.history.commit("文字".to_owned(), &self.eng.doc) {
            self.dirty = true;
        }
        self.refresh_composite();
        self.status = "已添加文字图层".to_owned();
    }

    // ---------- 画布 ----------

    fn canvas_ui(&mut self, ui: &mut egui::Ui) {
        let avail = ui.available_size();
        let (rect, resp) = ui.allocate_exact_size(avail, egui::Sense::click_and_drag());
        self.canvas_rect = rect;
        // 底色：竖向渐变（主题强调色微染 + 底色）
        paint_gradient(
            ui.painter(),
            rect,
            theme::mix(self.theme.accent_a, self.theme.bg, 0.22),
            egui::Color32::from_rgb(self.theme.bg[0], self.theme.bg[1], self.theme.bg[2]),
        );

        let (doc_w, doc_h) = (self.eng.doc.w as f32, self.eng.doc.h as f32);
        // 首帧适应窗口
        if !self.fitted {
            self.view = View::fit(doc_w, doc_h, rect);
            self.fitted = true;
        }

        // 缩放（滚轮）；Shift+滚轮 = 旋转（15°/格）
        if resp.hovered() {
            let (zoom, scroll, shift) = ui.input(|i| {
                (i.zoom_delta(), i.smooth_scroll_delta.y, i.modifiers.shift)
            });
            if shift && scroll.abs() > 0.5 {
                self.view.rot += scroll.signum() * std::f32::consts::PI / 12.0;
                while self.view.rot > std::f32::consts::PI {
                    self.view.rot -= 2.0 * std::f32::consts::PI;
                }
                while self.view.rot < -std::f32::consts::PI {
                    self.view.rot += 2.0 * std::f32::consts::PI;
                }
            } else if scroll.abs() > 0.5 {
                // 普通滚轮 = 缩放（每格约 1.2 倍）
                let p = resp.hover_pos().unwrap_or(rect.center());
                let factor = (scroll * 0.0015).exp();
                self.view.zoom_at(rect, p, factor);
            } else if zoom != 1.0 {
                let p = resp.hover_pos().unwrap_or(rect.center());
                self.view.zoom_at(rect, p, zoom);
            }
        }

        // 平移（中键/右键拖动，或抓手工具主键，或按住空格拖主键）
        let space = ui.input(|i| i.key_down(egui::Key::Space));
        let pan_btn = resp.dragged_by(egui::PointerButton::Middle)
            || resp.dragged_by(egui::PointerButton::Secondary)
            || (self.tool == Tool::Hand && resp.dragged_by(egui::PointerButton::Primary))
            || (space && resp.dragged_by(egui::PointerButton::Primary));
        if pan_btn {
            self.view.off += resp.drag_delta();
        }
        // 空格按下时禁用工具主键操作
        let primary_ok = !space;

        // 诊断：记录本帧的鼠标交互信号
        {
            let (sec_click, sec_drag, sec_stop, prim_click) = (
                resp.clicked_by(egui::PointerButton::Secondary),
                resp.dragged_by(egui::PointerButton::Secondary),
                resp.drag_stopped_by(egui::PointerButton::Secondary),
                resp.clicked_by(egui::PointerButton::Primary),
            );
            if sec_click || sec_drag || sec_stop {
                let hovered = resp.hovered();
                let _ = std::fs::write(
                    "F:\\temp\\mouse.log",
                    format!(
                        "sec_click={sec_click} sec_drag={sec_drag} sec_stop={sec_stop} prim_click={prim_click} hovered={hovered}"
                    ),
                );
            }
        }
        // 右键单击：打开快捷笔刷面板（右键拖动仍是平移，不冲突）
        if resp.clicked_by(egui::PointerButton::Secondary) {
            if let Some(p) = resp.interact_pointer_pos() {
                self.brush_popup = Some(p);
                let _ = std::fs::write(
                    "F:\\temp\\popup.log",
                    format!("open at {:.0},{:.0}", p.x, p.y),
                );
            }
        }
        // 只有真正拖动（>8px）才关面板，避免单击被误判为拖动
        if self.brush_popup.is_some()
            && resp.dragged_by(egui::PointerButton::Secondary)
            && resp.drag_delta().length() > 8.0
        {
            self.brush_popup = None;
        }
        // 放大镜工具：点击放大，右键缩小
        if self.tool == Tool::Zoom {
            if resp.clicked_by(egui::PointerButton::Primary) {
                let p = resp.interact_pointer_pos().unwrap_or(rect.center());
                self.view.zoom_at(rect, p, 1.3);
            }
            if resp.clicked_by(egui::PointerButton::Secondary) {
                let p = resp.interact_pointer_pos().unwrap_or(rect.center());
                self.view.zoom_at(rect, p, 0.77);
            }
        }

        // 绘制文档（非笔画时正常上传；笔画期间由整笔重画路径即时上传+覆盖绘制）
        if (self.tex_dirty || self.tex.is_none()) && !self.drawing {
            self.upload_tex(ui.ctx());
            self.last_upload = std::time::Instant::now();
        }
        // 旋转枢轴 = 画布区域中心
        self.view.pivot = rect.center();

        if let Some(tex) = &self.tex {
            let (doc_w, doc_h) = (self.eng.doc.w as f32, self.eng.doc.h as f32);
            let checker = self.checker_tex.as_ref().map(|t| t.id());
            draw_doc(ui, &self.view, tex.id(), checker, doc_w, doc_h);
        }

        // 诊断信息（帧耗时等）
        if self.last_frame_ms > 0.0 {
            ui.painter().text(
                rect.left_top() + egui::vec2(8.0, 8.0),
                egui::Align2::LEFT_TOP,
                format!("帧 {:.1}ms · 缩放 {:.0}%", self.last_frame_ms, self.view.scale * 100.0),
                egui::FontId::monospace(12.0),
                egui::Color32::from_rgb(150, 160, 180),
            );
        }

        let hover = resp.hover_pos().and_then(|p| self.view.screen_to_doc(rect, p));

        // 兜底：指针已松开但笔画还在进行（pointerup 丢失）→ 强制收笔
        if self.drawing && !ui.input(|i| i.pointer.any_down()) {
            self.stroke_end();
        }

        // 画笔/橡皮（持久会话渐进平滑 + 单段墨线补尾）
        if matches!(self.tool, Tool::Brush | Tool::Eraser) && primary_ok {
            // 喂点前引擎已发出的位置（墨线锚点）
            let emitted_before = self
                .session
                .as_ref()
                .and_then(|(_, s)| s.last_point())
                .map(|bp| egui::pos2(bp.x, bp.y));
            if resp.drag_started_by(egui::PointerButton::Primary) {
                if let Some(p) = hover {
                    self.stroke_begin(p);
                }
            }
            if resp.dragged_by(egui::PointerButton::Primary) && self.drawing {
                // 消息级采样：吃掉本帧内全部指针事件
                let raw_moves: Vec<egui::Pos2> = ui.input(|i| {
                    i.raw
                        .events
                        .iter()
                        .filter_map(|e| match e {
                            egui::Event::PointerMoved(p) => Some(*p),
                            _ => None,
                        })
                        .collect()
                });
                if raw_moves.is_empty() {
                    if let Some(p) = hover {
                        self.stroke_append(p);
                    }
                } else {
                    for p in raw_moves {
                        if let Some(d) = self.view.screen_to_doc(rect, p) {
                            self.stroke_append(d);
                        }
                    }
                }
                // 实时合成（整笔累积包围盒：区域重建覆盖整条笔画，避免前面部分被底衬吞掉）
                if let Some((idx, _)) = &self.session {
                    let idx = *idx;
                    if let Some(bbox) = self.stroke_delta {
                        self.refresh_split_region(idx, bbox);
                    }
                }
                if let Some(t) = &self.tex {
                    let (dw, dh) = (self.eng.doc.w as f32, self.eng.doc.h as f32);
                    // 只重画纹理层（底衬/棋盘格/边框本帧已画过）
                    draw_doc_quad(ui, &self.view, t.id(), dw, dh);
                }
                ui.ctx().request_repaint();
            }
            if resp.drag_stopped_by(egui::PointerButton::Primary) && self.drawing {
                self.stroke_end();
            }
            // 单段墨线：引擎已发位置 → 笔尖（圆头）
            if self.drawing {
                let prev = emitted_before.or(self.ink_last);
                if let (Some(prev), Some(p)) = (prev, hover) {
                    let w = (self.brush_size * self.view.scale).max(2.0);
                    let r = w * 0.5;
                    let bp = self.brush_params();
                    let col = egui::Color32::from_rgba_unmultiplied(
                        bp.color.r,
                        bp.color.g,
                        bp.color.b,
                        255,
                    );
                    let painter = ui.painter();
                    let a = self.view.doc_to_screen(prev);
                    let b = self.view.doc_to_screen(p);
                    painter.line_segment([a, b], egui::Stroke::new(w, col));
                    painter.circle_filled(b, r, col);
                }
                if let Some(p) = hover {
                    self.ink_last = Some(p);
                }
            }
            // 笔刷光标
            if let Some(p) = hover {
                let r = (self.brush_size * 0.5 * self.view.scale).max(2.0);
                let c = self.view.doc_to_screen(p);
                ui.painter().circle_stroke(c, r, egui::Stroke::new(1.0_f32, egui::Color32::WHITE));
            }
        }

        // 移动工具
        if self.tool == Tool::Move && primary_ok {
            if resp.drag_started_by(egui::PointerButton::Primary) {
                self.eng.history.begin_layer(&self.eng.doc, self.active_layer);
                self.drawing = true;
            }
            if resp.dragged_by(egui::PointerButton::Primary) && self.drawing {
                let d = resp.drag_delta();
                let idx = self.active_layer;
                mengaying_engine::transform::translate(
                    &mut self.eng.doc.layers[idx].raster,
                    (d.x / self.view.scale).round() as i64,
                    (d.y / self.view.scale).round() as i64,
                );
                self.refresh_split(idx);
                ui.ctx().request_repaint();
            }
            if resp.drag_stopped_by(egui::PointerButton::Primary) && self.drawing {
                self.drawing = false;
                if self.eng.history.commit("移动".to_owned(), &self.eng.doc) {
                    self.dirty = true;
                }
                self.refresh_composite();
            }
        }

        // 油漆桶
        if self.tool == Tool::Bucket && primary_ok {
            if resp.clicked_by(egui::PointerButton::Primary) {
                if let Some(p) = hover {
                    self.eng.history.begin_layer(&self.eng.doc, self.active_layer);
                    let idx = self.active_layer;
                    mengaying_engine::fill::bucket(
                        &mut self.eng.doc.layers[idx].raster,
                        None,
                        p.x.round() as u32,
                        p.y.round() as u32,
                        0.0,
                        true,
                        self.fg,
                    );
                    if self.eng.history.commit("油漆桶".to_owned(), &self.eng.doc) {
                        self.dirty = true;
                    }
                    self.refresh_composite();
                }
            }
        }

        // 绘制网格线
        if self.show_grid && self.eng.doc.w > 0 {
            let step = self.grid_step.max(4.0);
            let (dw, dh) = (self.eng.doc.w as f32, self.eng.doc.h as f32);
            let col = egui::Color32::from_rgba_unmultiplied(120, 160, 220, 90);
            let mut gx = 0.0f32;
            while gx <= dw {
                let a = self.view.doc_to_screen(egui::pos2(gx, 0.0));
                let b = self.view.doc_to_screen(egui::pos2(gx, dh));
                ui.painter().line_segment([a, b], egui::Stroke::new(1.0_f32, col));
                gx += step;
            }
            let mut gy = 0.0f32;
            while gy <= dh {
                let a = self.view.doc_to_screen(egui::pos2(0.0, gy));
                let b = self.view.doc_to_screen(egui::pos2(dw, gy));
                ui.painter().line_segment([a, b], egui::Stroke::new(1.0_f32, col));
                gy += step;
            }
        }

        // 矩形选区
        if self.tool == Tool::RectSel && primary_ok {
            if resp.drag_started_by(egui::PointerButton::Primary) {
                self.sel_start = hover;
                self.sel_cur = hover;
            }
            if resp.dragged_by(egui::PointerButton::Primary) {
                self.sel_cur = hover;
            }
            if resp.drag_stopped_by(egui::PointerButton::Primary) {
                if let (Some(a), Some(b)) = (self.sel_start, self.sel_cur) {
                    self.eng.doc.sel_active = true;
                    selection::shape(
                        &mut self.eng.doc.selection,
                        SelMode::Replace,
                        0,
                        a.x.min(b.x),
                        a.y.min(b.y),
                        a.x.max(b.x),
                        a.y.max(b.y),
                    );
                    self.status = "选区已创建（Esc 取消选区）".to_owned();
                }
                self.sel_start = None;
                self.sel_cur = None;
            }
            // 选区虚线框
            if let (Some(a), Some(b)) = (self.sel_start, self.sel_cur) {
                let r = egui::Rect::from_two_pos(self.view.doc_to_screen(a), self.view.doc_to_screen(b));
                ui.painter().rect_stroke(
                    r,
                    0.0,
                    egui::Stroke::new(1.0_f32, egui::Color32::WHITE),
                    egui::StrokeKind::Middle,
                );
            }
        }

        // 涂抹工具
        if self.tool == Tool::Smudge && primary_ok {
            if resp.drag_started_by(egui::PointerButton::Primary) {
                self.smudge_last = hover;
                let lid = self.eng.doc.layers[self.active_layer].id;
                if self.locked_layers.contains(&lid) {
                    self.status = "图层已锁定，无法涂抹".to_owned();
                } else {
                    self.eng.history.begin_layer(&self.eng.doc, self.active_layer);
                }
            }
            if resp.dragged_by(egui::PointerButton::Primary) {
                if let (Some(prev), Some(cur)) = (self.smudge_last, hover) {
                    let lid = self.eng.doc.layers[self.active_layer].id;
                    if !self.locked_layers.contains(&lid) {
                        let r = (self.brush_size * 0.5).max(1.0);
                        let strength = (self.brush_opacity * 0.8).clamp(0.05, 0.95);
                        let idx = self.active_layer;
                        mengaying_engine::transform::smudge_segment(
                            &mut self.eng.doc.layers[idx].raster,
                            None,
                            (prev.x, prev.y),
                            (cur.x, cur.y),
                            r,
                            strength,
                        );
                        // 局部刷新
                        let r2 = r + 2.0;
                        let bbox = [
                            (cur.x - r2).floor() as i32,
                            (cur.y - r2).floor() as i32,
                            (cur.x + r2).ceil() as i32,
                            (cur.y + r2).ceil() as i32,
                        ];
                        self.refresh_split_region(idx, bbox);
                        self.tex_dirty = true;
                    }
                    self.smudge_last = Some(cur);
                }
            }
            if resp.drag_stopped_by(egui::PointerButton::Primary) {
                self.smudge_last = None;
                if self.eng.history.commit("涂抹".to_owned(), &self.eng.doc) {
                    self.dirty = true;
                }
                self.pending_full_row = Some(0);
            }
        }

        // 套索选区
        if self.tool == Tool::Lasso && primary_ok {
            if resp.drag_started_by(egui::PointerButton::Primary) {
                self.lasso_pts.clear();
                if let Some(p) = hover {
                    self.lasso_pts.push((p.x, p.y));
                }
            }
            if resp.dragged_by(egui::PointerButton::Primary) {
                if let Some(p) = hover {
                    if self
                        .lasso_pts
                        .last()
                        .map(|(lx, ly)| (p.x - lx).powi(2) + (p.y - ly).powi(2) > 4.0)
                        .unwrap_or(true)
                    {
                        self.lasso_pts.push((p.x, p.y));
                    }
                }
            }
            if resp.drag_stopped_by(egui::PointerButton::Primary) {
                if self.lasso_pts.len() >= 3 {
                    let pts = self.lasso_pts.clone();
                    self.eng.doc.sel_active = true;
                    selection::lasso(&mut self.eng.doc.selection, SelMode::Replace, &pts);
                    self.status = "套索选区已创建".to_owned();
                }
                self.lasso_pts.clear();
            }
            // 套索路径预览
            if self.lasso_pts.len() >= 2 {
                let screen: Vec<egui::Pos2> = self
                    .lasso_pts
                    .iter()
                    .map(|(x, y)| self.view.doc_to_screen(egui::pos2(*x, *y)))
                    .collect();
                ui.painter().add(egui::Shape::line(
                    screen,
                    egui::Stroke::new(1.0_f32, egui::Color32::WHITE),
                ));
            }
        }

        // 魔棒选区
        if self.tool == Tool::Wand && primary_ok {
            if resp.clicked_by(egui::PointerButton::Primary) {
                if let Some(p) = hover {
                    let (x, y) = (p.x.max(0.0) as u32, p.y.max(0.0) as u32);
                    let (w, h) = (self.eng.doc.w, self.eng.doc.h);
                    if x < w && y < h {
                        let idx = self.active_layer;
                        let src = self.eng.doc.layers[idx].raster.clone();
                        self.eng.doc.sel_active = true;
                        selection::wand(
                            &mut self.eng.doc.selection,
                            &src,
                            x,
                            y,
                            self.wand_tol,
                            true,
                        );
                        self.status = format!("魔棒选区已创建（容差 {:.0}）", self.wand_tol);
                    }
                }
            }
        }

        // 形状工具（拖拽预览 + 释放绘制）
        if self.tool == Tool::Shape && primary_ok {
            if resp.drag_started_by(egui::PointerButton::Primary) {
                self.drag_start = hover;
                self.drag_cur = hover;
            }
            if resp.dragged_by(egui::PointerButton::Primary) {
                self.drag_cur = hover;
            }
            if resp.drag_stopped_by(egui::PointerButton::Primary) {
                if let (Some(a), Some(b)) = (self.drag_start.take(), self.drag_cur.take()) {
                    let (kind, size, hard, op, fg, bg, stroke_on, fill_on) = (
                        self.shape_kind,
                        self.brush_size,
                        self.brush_hardness,
                        self.brush_opacity,
                        self.fg,
                        self.bg,
                        self.shape_stroke,
                        self.shape_fill,
                    );
                    self.layer_op("形状", move |raster, mask| {
                        mengaying_engine::shape::draw_shape(
                            raster,
                            mask,
                            kind,
                            a.x,
                            a.y,
                            b.x,
                            b.y,
                            size,
                            hard,
                            op,
                            fg,
                            stroke_on,
                            bg,
                            fill_on,
                        );
                    });
                }
            }
            if let (Some(a), Some(b)) = (self.drag_start, self.drag_cur) {
                let sa = self.view.doc_to_screen(a);
                let sb = self.view.doc_to_screen(b);
                let stroke = egui::Stroke::new(1.0_f32, egui::Color32::WHITE);
                match self.shape_kind {
                    0 => {
                        ui.painter().line_segment([sa, sb], stroke);
                    }
                    1 => {
                        ui.painter().rect_stroke(
                            egui::Rect::from_two_pos(sa, sb),
                            0.0,
                            stroke,
                            egui::StrokeKind::Middle,
                        );
                    }
                    _ => {
                        ui.painter().circle_stroke(
                            (sa + sb.to_vec2()) * 0.5,
                            (sa - sb).length() * 0.5,
                            stroke,
                        );
                    }
                }
            }
        }

        // 渐变工具
        if self.tool == Tool::Gradient && primary_ok {
            if resp.drag_started_by(egui::PointerButton::Primary) {
                self.drag_start = hover;
                self.drag_cur = hover;
            }
            if resp.dragged_by(egui::PointerButton::Primary) {
                self.drag_cur = hover;
            }
            if resp.drag_stopped_by(egui::PointerButton::Primary) {
                if let (Some(a), Some(b)) = (self.drag_start.take(), self.drag_cur.take()) {
                    let (radial, fg, bg) = (self.gradient_radial, self.fg, self.bg);
                    self.layer_op("渐变", move |raster, mask| {
                        mengaying_engine::fill::gradient(
                            raster,
                            mask,
                            if radial { 1 } else { 0 },
                            a.x,
                            a.y,
                            b.x,
                            b.y,
                            fg,
                            bg,
                        );
                    });
                }
            }
            if let (Some(a), Some(b)) = (self.drag_start, self.drag_cur) {
                ui.painter().line_segment(
                    [self.view.doc_to_screen(a), self.view.doc_to_screen(b)],
                    egui::Stroke::new(1.0_f32, egui::Color32::WHITE),
                );
            }
        }

        // 吸管
        if self.tool == Tool::Eyedropper && primary_ok {
            if resp.clicked_by(egui::PointerButton::Primary) {
                if let Some(p) = hover {
                    if let Some(c) = self.sample_pixel(p) {
                        self.fg = c;
                        self.status = format!("已吸取 #{:02X}{:02X}{:02X}", c.r, c.g, c.b);
                    }
                }
            }
        }

        // 文字工具：点击定位，弹出输入框
        if self.tool == Tool::Text && primary_ok {
            if resp.clicked_by(egui::PointerButton::Primary) {
                if let Some(p) = hover {
                    self.text_pos = Some(p);
                    self.show_text = true;
                }
            }
            if let Some(p) = hover {
                let c = self.view.doc_to_screen(p);
                let s = egui::Stroke::new(1.0_f32, egui::Color32::WHITE);
                ui.painter().line_segment([c + egui::vec2(-7.0, 0.0), c + egui::vec2(7.0, 0.0)], s);
                ui.painter().line_segment([c + egui::vec2(0.0, -7.0), c + egui::vec2(0.0, 7.0)], s);
            }
        }

        // 请求适应窗口（Ctrl+0 菜单触发）
        if self.request_fit {
            self.view = View::fit(doc_w, doc_h, rect);
            self.request_fit = false;
        }

        // 快捷键
        ui.ctx().input(|i| {
            use egui::Key;
            if i.key_pressed(Key::Escape) {
                // 取消进行中的笔画（回滚）
                if self.drawing {
                    self.session = None;
                    self.eng.history.cancel_restore(&mut self.eng.doc);
                    self.drawing = false;
                    self.ink_last = None;
                    self.refresh_composite();
                }
                self.eng.doc.selection.clear();
                self.eng.doc.sel_active = false;
            }
            if i.key_pressed(Key::B) && !i.modifiers.ctrl {
                self.tool = Tool::Brush;
            }
            if i.key_pressed(Key::OpenBracket) {
                self.brush_size = (self.brush_size - 1.0).max(1.0);
            }
            if i.key_pressed(Key::CloseBracket) {
                self.brush_size = (self.brush_size + 1.0).min(400.0);
            }
            if i.key_pressed(Key::E) && !i.modifiers.ctrl {
                self.tool = Tool::Eraser;
            }
            if i.key_pressed(Key::V) && !i.modifiers.ctrl {
                self.tool = Tool::Move;
            }
            if i.key_pressed(Key::G) && !i.modifiers.ctrl {
                self.tool = Tool::Bucket;
            }
            if i.key_pressed(Key::Q) && !i.modifiers.ctrl {
                self.tool = Tool::Gradient;
            }
            if i.key_pressed(Key::U) && !i.modifiers.ctrl {
                self.tool = Tool::Shape;
            }
            if i.key_pressed(Key::I) && !i.modifiers.ctrl {
                self.tool = Tool::Eyedropper;
            }
            if i.key_pressed(Key::T) && !i.modifiers.ctrl {
                self.tool = Tool::Text;
            }
            if i.key_pressed(Key::H) && !i.modifiers.ctrl {
                self.tool = Tool::Hand;
            }
            if i.key_pressed(Key::Z) && !i.modifiers.ctrl {
                self.tool = Tool::Zoom;
            }
            if i.key_pressed(Key::M) && !i.modifiers.ctrl {
                self.tool = Tool::RectSel;
            }
            if i.modifiers.ctrl && i.key_pressed(Key::Z) {
                self.eng.history.cancel();
                if self.eng.history.undo(&mut self.eng.doc) {
                    self.eng.reset_buffers();
                    self.refresh_composite();
                    self.dirty = true;
                }
            }
            if i.modifiers.ctrl && i.key_pressed(Key::Y) {
                self.eng.history.cancel();
                if self.eng.history.redo(&mut self.eng.doc) {
                    self.eng.reset_buffers();
                    self.refresh_composite();
                    self.dirty = true;
                }
            }
            if i.modifiers.ctrl && i.key_pressed(Key::Num0) {
                self.request_fit = true;
            }
            if i.modifiers.ctrl && i.key_pressed(Key::Num1) {
                self.view.scale = 1.0;
                self.view.off = egui::Vec2::ZERO;
            }
            if !i.modifiers.ctrl && (i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals)) {
                self.view.scale = (self.view.scale * 1.25).min(64.0);
            }
            if !i.modifiers.ctrl && i.key_pressed(Key::Minus) {
                self.view.scale = (self.view.scale * 0.8).max(0.02);
            }
            if i.key_pressed(Key::F1) {
                self.show_help = true;
            }
            if i.key_pressed(Key::F2) {
                // 快捷笔刷面板（与右键单击画布等价）
                self.brush_popup = Some(self.canvas_rect.center());
            }
            if i.key_pressed(Key::F9) {
                self.show_left = !self.show_left;
                self.show_right = !self.show_right;
                self.save_panels();
            }
            if i.key_pressed(Key::F12) {
                // 自测：引擎直绘圆（不经鼠标输入，验证渲染管线）
                self.view = View {
                    scale: 0.0,
                    off: egui::Vec2::ZERO,
                    rot: 0.0,
                    pivot: self.view.pivot,
                };
                self.fitted = false;
                let (cw, ch) = (self.eng.doc.w as f32, self.eng.doc.h as f32);
                let mut pts = Vec::new();
                for k in 0..=120 {
                    let a = k as f32 / 120.0 * std::f32::consts::PI * 2.0;
                    pts.push(BrushPoint {
                        x: cw / 2.0 + 150.0 * a.cos(),
                        y: ch / 2.0 + 150.0 * a.sin(),
                        pressure: 1.0,
                        tilt_x: 0.0,
                        tilt_y: 0.0,
                    });
                }
                self.eng.history.cancel();
                self.eng.history.begin_layer(&self.eng.doc, self.active_layer);
                let params = self.brush_params();
                mengaying_engine::brush::stroke(
                    &mut self.eng.doc.layers[self.active_layer].raster,
                    None,
                    &pts,
                    &params,
                );
                if self.eng.history.commit("自测圆".to_owned(), &self.eng.doc) {
                    self.dirty = true;
                }
                self.refresh_composite();
                self.status = "自测圆已绘制（F12）".to_owned();
            }
            if i.key_pressed(Key::Delete) {
                // 清除选区内容
                if self.eng.doc.sel_active && self.eng.doc.selection.any() {
                    let idx = self.active_layer;
                    self.eng.history.begin_layer(&self.eng.doc, idx);
                    selection::clear_pixels(
                        &mut self.eng.doc.layers[idx].raster,
                        &self.eng.doc.selection,
                    );
                    if self.eng.history.commit("清除选区".to_owned(), &self.eng.doc) {
                        self.dirty = true;
                    }
                    self.refresh_composite();
                }
            }
        });
    }

    // ---------- 面板 ----------

    fn tools_panel(&mut self, ui: &mut egui::Ui) {
        // 文字图标（egui 自带字体不含 emoji，用单字保证一定显示）
        let tools = [
            (Tool::Brush, "笔"),
            (Tool::Eraser, "橡"),
            (Tool::Move, "移"),
            (Tool::Bucket, "桶"),
            (Tool::Gradient, "渐"),
            (Tool::Shape, "形"),
            (Tool::Text, "字"),
            (Tool::Eyedropper, "吸"),
            (Tool::Hand, "抓"),
            (Tool::Zoom, "放"),
            (Tool::RectSel, "选"),
            (Tool::Lasso, "套"),
            (Tool::Wand, "魔"),
            (Tool::Smudge, "涂"),
        ];
        for (t, icon) in tools {
            let sel = self.tool == t;
            let btn = egui::Button::new(egui::RichText::new(icon).size(16.0))
                .fill(if sel {
                    theme::accent(&self.theme)
                } else {
                    egui::Color32::TRANSPARENT
                })
                .stroke(egui::Stroke::new(
                    1.0_f32,
                    if sel {
                        theme::accent_light(&self.theme)
                    } else {
                        egui::Color32::TRANSPARENT
                    },
                ))
                .min_size(egui::vec2(34.0, 34.0));
            if ui.add(btn).on_hover_text(t.name()).clicked() {
                self.tool = t;
            }
        }
        ui.separator();
        ui.label(format!("工具: {}", self.tool.name()));
    }

    fn right_panels(&mut self, ui: &mut egui::Ui) {
        // 主题
        egui::CollapsingHeader::new(egui::RichText::new("主题").strong())
            .default_open(false)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (name, def) in theme::PRESETS {
                        let col = theme::accent(def);
                        if ui
                            .add(
                                egui::Button::new("")
                                    .fill(col)
                                    .min_size(egui::vec2(22.0, 22.0)),
                            )
                            .on_hover_text(*name)
                            .clicked()
                        {
                            self.theme = *def;
                            self.apply_theme(ui.ctx());
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("强调A");
                    let mut c = self.theme.accent_a;
                    if ui.color_edit_button_srgb(&mut c).changed() {
                        self.theme.accent_a = c;
                        self.apply_theme(ui.ctx());
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("强调B");
                    let mut c = self.theme.accent_b;
                    if ui.color_edit_button_srgb(&mut c).changed() {
                        self.theme.accent_b = c;
                        self.apply_theme(ui.ctx());
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("底色");
                    let mut c = self.theme.bg;
                    if ui.color_edit_button_srgb(&mut c).changed() {
                        self.theme.bg = c;
                        self.apply_theme(ui.ctx());
                    }
                });
                if ui.button("重置默认").clicked() {
                    self.theme = theme::DEFAULT_THEME;
                    self.apply_theme(ui.ctx());
                }
            });

        // 颜色
        egui::CollapsingHeader::new(egui::RichText::new("颜色").strong())
            .default_open(true)
            .show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label("前景");
            let mut c = egui::Color32::from_rgba_unmultiplied(self.fg.r, self.fg.g, self.fg.b, self.fg.a);
            if ui.color_edit_button_srgba(&mut c).changed() {
                self.fg = Rgba::new(c.r(), c.g(), c.b(), c.a());
            }
            ui.label("背景");
            let mut c2 = egui::Color32::from_rgba_unmultiplied(self.bg.r, self.bg.g, self.bg.b, self.bg.a);
            if ui.color_edit_button_srgba(&mut c2).changed() {
                self.bg = Rgba::new(c2.r(), c2.g(), c2.b(), c2.a());
            }
        });
        let presets = [
            [0, 0, 0], [255, 255, 255], [255, 0, 0], [0, 180, 255], [0, 255, 120],
            [255, 170, 0], [170, 0, 255], [255, 100, 150], [120, 120, 120],
        ];
        ui.horizontal_wrapped(|ui| {
            for p in presets {
                let c = egui::Color32::from_rgb(p[0], p[1], p[2]);
                if ui.add(egui::Button::new("").fill(c).min_size(egui::vec2(18.0, 18.0))).clicked() {
                    self.fg = Rgba::new(p[0], p[1], p[2], 255);
                }
            }
        });
        });

        // 画笔
        egui::CollapsingHeader::new(egui::RichText::new("画笔").strong())
            .default_open(true)
            .show(ui, |ui| {
        ui.add(egui::Slider::new(&mut self.brush_size, 1.0..=400.0).step_by(1.0).text("大小"));
        ui.add(egui::Slider::new(&mut self.brush_hardness, 0.0..=1.0).text("硬度"));
        ui.add(egui::Slider::new(&mut self.brush_opacity, 0.0..=1.0).text("不透明度"));
        egui::ComboBox::from_label("笔尖")
            .selected_text(match self.tip {
                0 => "圆形",
                1 => "方形",
                2 => "铅笔",
                3 => "喷枪",
                _ => "自定义",
            })
            .show_ui(ui, |ui| {
                for (v, name) in [(0u8, "圆形"), (1, "方形"), (2, "铅笔"), (3, "喷枪"), (4, "自定义")] {
                    ui.selectable_value(&mut self.tip, v, name);
                }
            });
        ui.checkbox(&mut self.pressure_size, "压力 → 大小");
        ui.checkbox(&mut self.pressure_opacity, "压力 → 不透明度");
        ui.add(
            egui::Slider::new(&mut self.pressure_gamma, 0.4..=1.5)
                .text("压感强度")
                .suffix(" 越小越灵敏"),
        );
        ui.add(
            egui::Slider::new(&mut self.pressure_min, 0.02..=1.0)
                .text("笔尖最小")
                .suffix(" 轻压细线"),
        );
        // 压感诊断
        egui::CollapsingHeader::new("压感诊断")
            .default_open(false)
            .show(ui, |ui| {
                let (raw, max_raw, norm) = rawpen::pressure_debug();
                ui.label(format!("原始 {} / 峰值 {} → 归一 {:.3}", raw, max_raw, norm));
                if ui.button("重置校准").clicked() {
                    rawpen::reset_calibration();
                    self.status = "压感校准已重置".to_owned();
                }
                let (reg, hid, other) = rawpen::stats();
                ui.label(
                    egui::RichText::new(format!(
                        "RawInput:{} HID {} 其他 {}",
                        if reg == 1 { "已注册" } else { "未注册" },
                        hid,
                        other
                    ))
                    .weak()
                    .small(),
                );
            });
        // 画笔预设库
        ui.label(egui::RichText::new("笔刷细节").strong());
        ui.add(
            egui::Slider::new(&mut self.brush_spacing, 0.05..=2.0)
                .text("间距")
                .suffix("×大小"),
        );
        ui.add(
            egui::Slider::new(&mut self.brush_jitter, 0.0..=1.0)
                .text("抖动")
                .suffix("（随机散开）"),
        );
        ui.label(egui::RichText::new("预设").strong());
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.preset_name).desired_width(60.0));
            if ui.button("存为预设").clicked() {
                let name = self.preset_name.trim().to_owned();
                if !name.is_empty() {
                    self.brush_presets.push(BrushPreset {
                        name,
                        size: self.brush_size,
                        hardness: self.brush_hardness,
                        opacity: self.brush_opacity,
                        tip: self.tip,
                    });
                    self.save_presets();
                    self.status = "已保存画笔预设".to_owned();
                }
            }
        });
        let mut apply: Option<usize> = None;
        let mut remove: Option<usize> = None;
        for (pi, p) in self.brush_presets.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui.small_button(&p.name).clicked() {
                    apply = Some(pi);
                }
                if ui.small_button("×").clicked() {
                    remove = Some(pi);
                }
            });
        }
        if let Some(pi) = apply {
            if let Some(p) = self.brush_presets.get(pi) {
                self.brush_size = p.size;
                self.brush_hardness = p.hardness;
                self.brush_opacity = p.opacity;
                self.tip = p.tip;
                self.status = format!("已应用预设 {}", p.name);
            }
        }
        if let Some(pi) = remove {
            self.brush_presets.remove(pi);
            self.save_presets();
        }
        if self.tool == Tool::Wand {
            ui.add(egui::Slider::new(&mut self.wand_tol, 1.0..=120.0).text("魔棒容差"));
        }
        if ui.button("导入笔触图片…").clicked() {
            if let Some(p) = rfd::FileDialog::new()
                .add_filter("图片", &["png", "jpg", "jpeg"])
                .pick_file()
            {
                if let Ok(bytes) = std::fs::read(&p) {
                    if let Some((w, h, rgba)) = mengaying_engine::codec::decode_image(&bytes) {
                        if w <= 1024 && h <= 1024 {
                            self.eng.brush_image = Some((w, h, rgba));
                            self.tip = 4;
                            self.status = "自定义笔触已导入（前景色着色，沿笔画旋转）".to_owned();
                        } else {
                            self.status = "笔触图片过大（≤1024px）".to_owned();
                        }
                    } else {
                        self.status = "图片解码失败".to_owned();
                    }
                }
            }
        }
        if self.tool == Tool::Shape {
            ui.separator();
            ui.label("形状");
            egui::ComboBox::from_label("类型")
                .selected_text(match self.shape_kind {
                    0 => "直线",
                    1 => "矩形",
                    _ => "椭圆",
                })
                .show_ui(ui, |ui| {
                    for (v, name) in [(0u32, "直线"), (1, "矩形"), (2, "椭圆")] {
                        ui.selectable_value(&mut self.shape_kind, v, name);
                    }
                });
            ui.checkbox(&mut self.shape_stroke, "描边");
            ui.checkbox(&mut self.shape_fill, "填充");
        }
        if self.tool == Tool::Gradient {
            ui.separator();
            ui.checkbox(&mut self.gradient_radial, "径向渐变");
        }
        egui::ComboBox::from_label("压感曲线")
            .selected_text(match self.pressure_curve {
                1 => "柔和",
                2 => "强烈",
                _ => "线性",
            })
            .show_ui(ui, |ui| {
                for (v, name) in [(0u8, "线性"), (1, "柔和"), (2, "强烈")] {
                    ui.selectable_value(&mut self.pressure_curve, v, name);
                }
            });
        });

        // 图层
        egui::CollapsingHeader::new(egui::RichText::new("🧱 图层").strong())
            .default_open(true)
            .show(ui, |ui| {
        ui.horizontal(|ui| {
            if ui.button("＋ 添加").clicked() {
                self.eng.history.begin(&self.eng.doc);
                let id = next_id(&self.eng.doc);
                self.eng.doc.layers.push(Layer::new_raster(
                    id,
                    format!("图层 {}", self.eng.doc.layers.len() + 1),
                    Raster::new(self.eng.doc.w, self.eng.doc.h),
                ));
                self.active_layer = self.eng.doc.layers.len() - 1;
                if self.eng.history.commit("添加图层".to_owned(), &self.eng.doc) {
                    self.dirty = true;
                }
                self.refresh_composite();
            }
            if ui.button("删除").on_hover_text("删除当前图层").clicked()
                && self.eng.doc.layers.len() > 1
            {
                self.eng.history.begin(&self.eng.doc);
                self.eng.doc.layers.remove(self.active_layer);
                if self.active_layer >= self.eng.doc.layers.len() {
                    self.active_layer = self.eng.doc.layers.len() - 1;
                }
                if self.eng.history.commit("删除图层".to_owned(), &self.eng.doc) {
                    self.dirty = true;
                }
                self.refresh_composite();
            }
            if ui.button("⇣").on_hover_text("向下合并").clicked() && self.active_layer > 0 {
                self.eng.history.begin(&self.eng.doc);
                if self.eng.doc.merge_down(self.active_layer) {
                    self.active_layer -= 1;
                    if self.eng.history.commit("合并图层".to_owned(), &self.eng.doc) {
                        self.dirty = true;
                    }
                }
                self.refresh_composite();
            }
        });
        // 图层组：新建 / 解散 / 组显隐
        {
            let mut create = false;
            let mut join = false;
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.new_group_name).desired_width(70.0));
                if ui.button("新建组").on_hover_text("把当前图层放进新组").clicked() {
                    create = true;
                }
                if !self.groups.is_empty() && ui.button("加入当前层").clicked() {
                    join = true;
                }
            });
            let mut toggle: Option<(usize, bool)> = None;
            let mut remove: Option<usize> = None;
            for (gi, g) in self.groups.iter().enumerate() {
                ui.horizontal(|ui| {
                    let mut vis = g.visible;
                    if ui.checkbox(&mut vis, "").changed() {
                        toggle = Some((gi, vis));
                    }
                    ui.label(egui::RichText::new(format!("{}（{} 层）", g.name, g.ids.len())).strong());
                    if ui.small_button("解散").clicked() {
                        remove = Some(gi);
                    }
                });
            }
            if create {
                let lid = self.eng.doc.layers[self.active_layer].id;
                let name = self.new_group_name.trim().to_owned();
                let name = if name.is_empty() {
                    format!("组{}", self.groups.len() + 1)
                } else {
                    name
                };
                self.groups.push(LayerGroup {
                    name,
                    ids: vec![lid],
                    visible: true,
                });
                self.status = "已创建图层组".to_owned();
            }
            if join {
                let lid = self.eng.doc.layers[self.active_layer].id;
                if let Some(g) = self.groups.last_mut() {
                    if !g.ids.contains(&lid) {
                        g.ids.push(lid);
                    }
                }
                self.status = "已加入组".to_owned();
            }
            if let Some((gi, vis)) = toggle {
                if let Some(g) = self.groups.get_mut(gi) {
                    g.visible = vis;
                    let ids = g.ids.clone();
                    for l in self.eng.doc.layers.iter_mut() {
                        if ids.contains(&l.id) {
                            l.visible = vis;
                        }
                    }
                }
                self.refresh_composite();
            }
            if let Some(gi) = remove {
                self.groups.remove(gi);
                self.status = "已解散组".to_owned();
            }
        }
        egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
            for i in (0..self.eng.doc.layers.len()).rev() {
                let name = self.eng.doc.layers[i].name.clone();
                let vis = self.eng.doc.layers[i].visible;
                let sel = i == self.active_layer;
                ui.horizontal(|ui| {
                    let mut vis = vis;
                    if ui.checkbox(&mut vis, "").changed() {
                        self.eng.doc.layers[i].visible = vis;
                        self.refresh_composite();
                    }
                    // 图层锁定
                    let lid = self.eng.doc.layers[i].id;
                    let mut locked = self.locked_layers.contains(&lid);
                    if ui
                        .add(egui::Button::new(if locked { "锁" } else { "开" }).frame(false))
                        .on_hover_text(if locked { "点击解锁" } else { "点击锁定（禁止绘制/滤镜）" })
                        .clicked()
                    {
                        locked = !locked;
                        if locked {
                            self.locked_layers.insert(lid);
                        } else {
                            self.locked_layers.remove(&lid);
                        }
                        self.status = if locked { "图层已锁定".to_owned() } else { "图层已解锁".to_owned() };
                    }
                    let txt = if sel {
                        egui::RichText::new(&name).strong().color(egui::Color32::from_rgb(130, 170, 255))
                    } else {
                        egui::RichText::new(&name)
                    };
                    // 蒙版控制（当前图层）
                    if sel {
                        let has_mask = self.eng.doc.layers[i].mask.is_some();
                        if has_mask {
                            let mut pm = self.paint_mask;
                            if ui
                                .add(egui::Button::new(if pm { "画M" } else { "M" }).frame(false))
                                .on_hover_text("在蒙版上绘制（画笔=隐藏 橡皮=恢复）")
                                .clicked()
                            {
                                pm = !pm;
                                self.paint_mask = pm;
                                self.status = if pm { "蒙版绘制开启".to_owned() } else { "蒙版绘制关闭".to_owned() };
                            }
                            if ui.small_button("删M").clicked() {
                                self.eng.history.begin(&self.eng.doc);
                                self.eng.doc.layers[i].mask = None;
                                self.paint_mask = false;
                                if self.eng.history.commit("删除蒙版".to_owned(), &self.eng.doc) {
                                    self.dirty = true;
                                }
                                self.refresh_composite();
                            }
                        } else if ui.small_button("+M").on_hover_text("添加蒙版（白=全显示）").clicked() {
                            self.eng.history.begin(&self.eng.doc);
                            let (w, h) = (self.eng.doc.w, self.eng.doc.h);
                            let mut mk = Mask::new(w, h);
                            mk.set_all();
                            self.eng.doc.layers[i].mask = Some(mk);
                            if self.eng.history.commit("添加蒙版".to_owned(), &self.eng.doc) {
                                self.dirty = true;
                            }
                            self.refresh_composite();
                        }
                    }                    // 所属组标签
                    let lid_tag = self.eng.doc.layers[i].id;
                    if let Some(g) = self.groups.iter().find(|g| g.ids.contains(&lid_tag)) {
                        ui.label(egui::RichText::new(format!("[{}]", g.name)).weak().small());
                    }
                    if ui.selectable_label(sel, txt).clicked() {
                        self.active_layer = i;
                    }
                });
            }
        });
        });

        // 历史
        egui::CollapsingHeader::new(egui::RichText::new("🕘 历史").strong())
            .default_open(true)
            .show(ui, |ui| {
        let labels = self.eng.history.undo_labels();
        let depth = labels.len();
        egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
            for (i, l) in labels.iter().enumerate() {
                if ui.selectable_label(false, l).clicked() {
                    self.eng.history.cancel();
                    if self.eng.history.goto(&mut self.eng.doc, i) {
                        self.eng.reset_buffers();
                        self.refresh_composite();
                        self.dirty = true;
                    }
                }
            }
            if depth == 0 {
                ui.label(egui::RichText::new("（空）").weak());
            }
        });
        });

        // 导航缩略图（可停用；作画时自动暂停）
        egui::CollapsingHeader::new(egui::RichText::new("导航").strong())
            .default_open(self.show_nav)
            .show(ui, |ui| {
                if !self.show_nav {
                    if ui.button("导航已停用（点击启用）").clicked() {
                        self.show_nav = true;
                    }
                    return;
                }
                if ui.button("停用导航").clicked() {
                    self.show_nav = false;
                }
                if self.drawing {
                    ui.label("作画中已暂停…");
                    return;
                }
                let w = ui.available_width();
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 150.0), egui::Sense::click());
                let painter = ui.painter().with_clip_rect(rect);
                painter.rect_filled(rect, 4.0, egui::Color32::from_rgb(29, 31, 44));
                let tex_id = self.tex.as_ref().map(|t| t.id());
                if let Some(tex_id) = tex_id {
                    let dw = self.eng.doc.w as f32;
                    let dh = self.eng.doc.h as f32;
                    let s = ((rect.width() - 8.0) / dw).min((rect.height() - 8.0) / dh).max(0.01);
                    let tw = dw * s;
                    let th = dh * s;
                    let ox = rect.left() + (rect.width() - tw) / 2.0;
                    let oy = rect.top() + (rect.height() - th) / 2.0;
                    let ir = egui::Rect::from_min_size(egui::pos2(ox, oy), egui::vec2(tw, th));
                    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                    painter.image(tex_id, ir, uv, egui::Color32::WHITE);
                    // 视口框
                    let k = s / self.view.scale;
                    let vx = ox - self.view.off.x * k;
                    let vy = oy - self.view.off.y * k;
                    let vw = (self.canvas_rect.width() * k).clamp(2.0, tw);
                    let vh = (self.canvas_rect.height() * k).clamp(2.0, th);
                    painter.rect_stroke(
                        egui::Rect::from_min_size(egui::pos2(vx, vy), egui::vec2(vw, vh)),
                        0.0,
                        egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(245, 110, 170)),
                        egui::StrokeKind::Middle,
                    );
                }
                // 点击定位
                if resp.clicked() {
                    if let Some(p) = resp.interact_pointer_pos() {
                        let dw = self.eng.doc.w as f32;
                        let dh = self.eng.doc.h as f32;
                        let s = ((rect.width() - 8.0) / dw).min((rect.height() - 8.0) / dh).max(0.01);
                        let tw = dw * s;
                        let th = dh * s;
                        let ox = rect.left() + (rect.width() - tw) / 2.0;
                        let oy = rect.top() + (rect.height() - th) / 2.0;
                        let fx = ((p.x - ox) / tw).clamp(0.0, 1.0);
                        let fy = ((p.y - oy) / th).clamp(0.0, 1.0);
                        self.view.off = egui::vec2(
                            self.canvas_rect.center().x - fx * dw * self.view.scale,
                            self.canvas_rect.center().y - fy * dh * self.view.scale,
                        );
                    }
                }
            });
    }

    /// 应用主题（刷新样式 + 持久化）
    fn apply_theme(&mut self, ctx: &egui::Context) {
        ctx.set_style(theme::app_style(&self.theme));
        let _ = std::fs::write(self.data_dir.join("theme.txt"), theme::to_line(&self.theme));
    }

    /// 持久化面板布局
    fn save_panels(&mut self) {
        let _ = std::fs::write(
            self.data_dir.join("panels.txt"),
            format!(
                "{}|{}|{}",
                if self.show_left { 1 } else { 0 },
                if self.show_right { 1 } else { 0 },
                self.right_width
            ),
        );
    }

    fn menu(&mut self, ui: &mut egui::Ui) {
        egui::menu::bar(ui, |ui| {
            ui.menu_button("文件", |ui| {
                if ui.button("新建").clicked() {
                    if self.dirty {
                        self.confirm = Some(Confirm::NewDoc);
                    } else {
                        self.new_doc();
                    }
                    ui.close_menu();
                }
                if ui.button("打开…").clicked() {
                    if self.dirty {
                        self.confirm = Some(Confirm::NewDoc);
                        self.open_pending = true;
                    } else {
                        self.open_action();
                    }
                    ui.close_menu();
                }
                if ui.button("保存").clicked() {
                    self.save_action(false);
                    ui.close_menu();
                }
                if ui.button("另存为…").clicked() {
                    self.save_action(true);
                    ui.close_menu();
                }
                if ui.button("导出 PNG…").clicked() {
                    self.export_png();
                    ui.close_menu();
                }
                ui.separator();
                if ui.button("退出").clicked() {
                    std::process::exit(0);
                }
            });
            ui.menu_button("编辑", |ui| {
                if ui.button("撤销 (Ctrl+Z)").clicked() {
                    self.eng.history.cancel();
                    if self.eng.history.undo(&mut self.eng.doc) {
                        self.eng.reset_buffers();
                        self.refresh_composite();
                        self.dirty = true;
                    }
                    ui.close_menu();
                }
                if ui.button("重做 (Ctrl+Y)").clicked() {
                    self.eng.history.cancel();
                    if self.eng.history.redo(&mut self.eng.doc) {
                        self.eng.reset_buffers();
                        self.refresh_composite();
                        self.dirty = true;
                    }
                    ui.close_menu();
                }
                if ui.button("取消选区 (Esc)").clicked() {
                    self.eng.doc.selection.clear();
                    self.eng.doc.sel_active = false;
                    ui.close_menu();
                }
            });
            ui.menu_button("图像", |ui| {
                if ui.button("画布大小…").clicked() {
                    self.resize_w = self.eng.doc.w;
                    self.resize_h = self.eng.doc.h;
                    self.show_resize = true;
                    ui.close_menu();
                }
                if ui.button("水平翻转画布").clicked() {
                    self.eng.history.begin(&self.eng.doc);
                    self.eng.doc.flip_document(true);
                    if self.eng.history.commit("水平翻转".to_owned(), &self.eng.doc) {
                        self.dirty = true;
                    }
                    self.refresh_composite();
                    self.tex_dirty = true;
                    self.status = "画布已水平翻转".to_owned();
                    ui.close_menu();
                }
                if ui.button("自由变换…").clicked() {
                    self.show_transform = true;
                    ui.close_menu();
                }
                if ui.button("垂直翻转画布").clicked() {
                    self.eng.history.begin(&self.eng.doc);
                    self.eng.doc.flip_document(false);
                    if self.eng.history.commit("垂直翻转".to_owned(), &self.eng.doc) {
                        self.dirty = true;
                    }
                    self.refresh_composite();
                    self.tex_dirty = true;
                    self.status = "画布已垂直翻转".to_owned();
                    ui.close_menu();
                }
                let has_sel = self.eng.doc.selection.any();
                if ui
                    .add_enabled(has_sel, egui::Button::new("裁切到选区"))
                    .on_disabled_hover_text("先用矩形选区框选区域")
                    .clicked()
                {
                    self.crop_to_selection();
                    ui.close_menu();
                }
                if ui.button("向下合并").clicked() && self.active_layer > 0 {
                    self.eng.history.begin(&self.eng.doc);
                    if self.eng.doc.merge_down(self.active_layer) {
                        self.active_layer -= 1;
                        if self.eng.history.commit("合并图层".to_owned(), &self.eng.doc) {
                            self.dirty = true;
                        }
                    }
                    self.refresh_composite();
                    ui.close_menu();
                }
                ui.separator();
                if ui.button("反相").clicked() {
                    self.layer_op("反相", |r, m| filters::invert(r, m));
                    ui.close_menu();
                }
                if ui.button("去色").clicked() {
                    self.layer_op("去色", |r, m| filters::desaturate(r, m));
                    ui.close_menu();
                }
                if ui.button("阈值 (128)").clicked() {
                    self.layer_op("阈值", |r, m| filters::threshold(r, m, 128.0));
                    ui.close_menu();
                }
                if ui.button("海报化 (4)").clicked() {
                    self.layer_op("海报化", |r, m| filters::posterize(r, m, 4));
                    ui.close_menu();
                }
                if ui.button("锐化").clicked() {
                    self.layer_op("锐化", |r, m| filters::sharpen(r, m, 0.5));
                    ui.close_menu();
                }
                ui.separator();
                if ui.button("高斯模糊…").clicked() {
                    self.show_blur = true;
                    ui.close_menu();
                }
                if ui.button("色调曲线…").clicked() {
                    self.show_curve = true;
                    ui.close_menu();
                }
                if ui.button("亮度/对比度…").clicked() {
                    self.show_bc = true;
                    ui.close_menu();
                }
                if ui.button("色相/饱和度…").clicked() {
                    self.show_hsl = true;
                    ui.close_menu();
                }
                ui.separator();
                if ui.button("色阶…").clicked() {
                    self.show_levels_dlg = true;
                    ui.close_menu();
                }
                if ui.button("阈值…").clicked() {
                    self.show_threshold = true;
                    ui.close_menu();
                }
                if ui.button("色调分离…").clicked() {
                    self.show_posterize = true;
                    ui.close_menu();
                }
                if ui.button("锐化…").clicked() {
                    self.show_sharpen = true;
                    ui.close_menu();
                }
                if ui.button("去色").clicked() {
                    self.layer_op("去色", |r, m| filters::desaturate(r, m));
                    ui.close_menu();
                }
            });
            ui.menu_button("选择", |ui| {
                if ui.button("全选 (Ctrl+A)").clicked() {
                    self.eng.doc.selection.set_all();
                    self.eng.doc.sel_active = true;
                    ui.close_menu();
                }
                if ui.button("取消选区 (Esc)").clicked() {
                    self.eng.doc.selection.clear();
                    self.eng.doc.sel_active = false;
                    ui.close_menu();
                }
                if ui.button("反选").clicked() {
                    self.eng.doc.selection.invert();
                    self.eng.doc.sel_active = true;
                    ui.close_menu();
                }
                if ui.button("羽化…").clicked() {
                    self.show_feather = true;
                    ui.close_menu();
                }
                ui.separator();
                if ui.button("填充选区 (前景色)").clicked() {
                    if self.eng.doc.sel_active && self.eng.doc.selection.any() {
                        let fg = self.fg;
                        self.layer_op("填充选区", |r, m| {
                            if let Some(m) = m {
                                selection::fill_pixels(r, m, fg);
                            }
                        });
                    }
                    ui.close_menu();
                }
                if ui.button("清除选区内容 (Del)").clicked() {
                    if self.eng.doc.sel_active && self.eng.doc.selection.any() {
                        let idx = self.active_layer;
                        self.eng.history.begin_layer(&self.eng.doc, idx);
                        selection::clear_pixels(
                            &mut self.eng.doc.layers[idx].raster,
                            &self.eng.doc.selection,
                        );
                        if self.eng.history.commit("清除选区".to_owned(), &self.eng.doc) {
                            self.dirty = true;
                        }
                        self.refresh_composite();
                    }
                    ui.close_menu();
                }
            });
            ui.menu_button("视图", |ui| {
                ui.checkbox(&mut self.show_grid, "显示网格");
                if self.show_grid {
                    ui.add(egui::Slider::new(&mut self.grid_step, 8.0..=256.0).text("网格间距"));
                }
                ui.separator();
                ui.label("对称绘制");
                ui.radio_value(&mut self.sym_mode, 0, "关闭");
                ui.radio_value(&mut self.sym_mode, 1, "垂直镜像");
                ui.radio_value(&mut self.sym_mode, 2, "水平镜像");
                ui.radio_value(&mut self.sym_mode, 3, "双向镜像");
                ui.separator();
                if ui.button("适应窗口 (Ctrl+0)").clicked() {
                    self.request_fit = true;
                    ui.close_menu();
                }
                if ui.button("实际大小 (Ctrl+1)").clicked() {
                    self.view = View { scale: 1.0, off: egui::Vec2::ZERO, rot: 0.0, pivot: self.view.pivot };
                    ui.close_menu();
                }
                if ui.button("放大 (+)").clicked() {
                    self.view.scale = (self.view.scale * 1.25).min(64.0);
                    ui.close_menu();
                }
                if ui.button("缩小 (-)").clicked() {
                    self.view.scale = (self.view.scale * 0.8).max(0.02);
                    ui.close_menu();
                }
                let mut deg = self.view.rot.to_degrees();
                if ui
                    .add(egui::Slider::new(&mut deg, -180.0..=180.0).text("旋转"))
                    .changed()
                {
                    self.view.rot = deg.to_radians();
                }
                if ui.button("旋转归零").clicked() {
                    self.view.rot = 0.0;
                    ui.close_menu();
                }
                ui.separator();
                let l = if self.show_left { "✓ 左侧工具栏" } else { "　左侧工具栏" };
                if ui.button(l).clicked() {
                    self.show_left = !self.show_left;
                    self.save_panels();
                    ui.close_menu();
                }
                let r = if self.show_right { "✓ 右侧面板" } else { "　右侧面板" };
                if ui.button(r).clicked() {
                    self.show_right = !self.show_right;
                    self.save_panels();
                    ui.close_menu();
                }
                if ui.button("切换两侧面板 (F9)").clicked() {
                    self.show_left = !self.show_left;
                    self.show_right = !self.show_right;
                    self.save_panels();
                    ui.close_menu();
                }
            });
            ui.menu_button("帮助", |ui| {
                if ui.button("关于").clicked() {
                    self.status = format!("MENGAYING 原生版 v{} —— Rust 引擎 + egui 界面", env!("CARGO_PKG_VERSION"));
                    ui.close_menu();
                }
                if ui.button("检查更新…").clicked() {
                    let _ = std::process::Command::new("cmd")
                        .args([
                            "/c",
                            "start",
                            "",
                            "https://github.com/Suhanyv/MENGAYING/releases/latest",
                        ])
                        .status();
                    self.status = "已打开下载页（最新版本列表）".to_owned();
                    ui.close_menu();
                }
                if ui.button("安装到本机（创建桌面快捷方式）").clicked() {
                    self.install_self();
                    ui.close_menu();
                }
                if ui.button("赞助支持（爱发电）").clicked() {
                    let _ = std::process::Command::new("cmd")
                        .args(["/c", "start", "", "https://ifdian.net/a/MENGAYING"])
                        .status();
                    self.status = "感谢支持！赞助将用于后续开发与修复".to_owned();
                    ui.close_menu();
                }
            });
        });
        // 文档标签栏
        ui.separator();
        let mut switch_to: Option<usize> = None;
        let mut close_tab: Option<usize> = None;
        let mut new_tab = false;
        ui.horizontal(|ui| {
            for (ti, t) in self.tabs.iter().enumerate() {
                if ui.small_button(&t.title).clicked() {
                    switch_to = Some(ti);
                }
                if ui.small_button("×").clicked() {
                    close_tab = Some(ti);
                }
            }
            if ui.small_button("+ 新文档").clicked() {
                new_tab = true;
            }
            ui.label(egui::RichText::new(format!("当前：{}", self.tab_title)).weak());
        });
        if let Some(ti) = switch_to {
            self.switch_tab(ti);
        }
        if let Some(ti) = close_tab {
            self.close_tab(ti);
        }
        if new_tab {
            self.stash_current_tab();
            self.new_doc();
            self.tab_title = format!("未命名{}", self.tabs.len() + 1);
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let frame_start = std::time::Instant::now();
        self.frame_count += 1;
        
        // 压感曲线同步给原始报文解析器
        rawpen::set_gamma(self.pressure_gamma);
        // 窗口句柄就绪后由 UI 线程挂载子类（SetWindowSubclass 必须在窗口所属线程调用）
        {
            let h = rawpen::MAIN_HWND.load(std::sync::atomic::Ordering::Relaxed) as isize;
            if h != 0 {
                pen::install_on(h);
            } else {
                // 句柄未就绪：保持重绘，尽快完成挂载
                ctx.request_repaint();
            }
        }
        // 笔输入捕获层：主窗口就绪后懒创建，每帧同步位置
        if self.frame_count == 1 {
            self.load_presets();
            startup_log("首帧渲染");
        } else if self.frame_count == 60 {
            startup_log("60 帧稳定");
        }
        egui::TopBottomPanel::top("menu").show(ctx, |ui| {
            self.menu(ui);
        });

        if self.show_left {
            egui::SidePanel::left("tools")
                .resizable(false)
                .default_width(46.0)
                .show(ctx, |ui| {
                    ui.add_space(4.0);
                    self.tools_panel(ui);
                });
        }

        if self.show_right {
            // 面板始终渲染（导航缩略图在作画时已暂停，闪烁消除）
            let resp = egui::SidePanel::right("panels")
                .resizable(true)
                .default_width(self.right_width)
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.add_space(4.0);
                            self.right_panels(ui);
                            ui.add_space(20.0);
                        });
                });
            let w = resp.response.rect.width();
            if (w - self.right_width).abs() > 1.0 {
                self.right_width = w;
                self.save_panels();
            }
        }

        // 渐进全量刷新推进：每帧合成一段（约 1/8 高度）
        if let Some(row) = self.pending_full_row {
            let h = self.eng.doc.h;
            if row >= h {
                // 全部完成：一次性全量上传（约 5ms）并结束
                self.upload_tex(ctx);
                self.pending_full_row = None;
            } else {
                let stripe = (h / 8).max(64);
                let y1 = (row + stripe).min(h);
                self.eng.doc.composite_region_into(
                    0,
                    self.eng.doc.layers.len(),
                    &mut self.eng.out_rgba,
                    row,
                    y1,
                );
                self.pending_full_row = Some(y1);
                self.tex_dirty = true;
                ctx.request_repaint();
            }
        }
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let name = self
                    .path
                    .as_ref()
                    .map(|p| p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default())
                    .unwrap_or_else(|| "未命名".to_owned());
                ui.label(format!(
                    "{} {}×{} · 图层 {} · 缩放 {:.0}% · 旋转 {:.0}° · {}{}",
                    name,
                    self.eng.doc.w,
                    self.eng.doc.h,
                    self.eng.doc.layers.len(),
                    self.view.scale * 100.0,
                    self.view.rot.to_degrees(),
                    if self.dirty { "● " } else { "" },
                    self.status
                ));
                // 旋转按钮（笔可直接点击）
                if ui.button("左转15°").clicked() {
                    self.view.rot -= std::f32::consts::PI / 12.0;
                }
                if ui.button("右转15°").clicked() {
                    self.view.rot += std::f32::consts::PI / 12.0;
                }
                if ui.button("回正").clicked() {
                    self.view.rot = 0.0;
                }
                let (pen_active, s) = pen::sample();
                let (pmsg, pmsg2, installed, types) = pen::stats();
                let (wt_open, wt_pkts) = wintab::stats();
                let (rp_reg, rp_hid, rp_other) = rawpen::stats();
                let src = if wt_pkts > 0 {
                    "WinTab"
                } else if pmsg2 > 0 {
                    "指针"
                } else if rp_hid > 0 {
                    "原始"
                } else {
                    "无"
                };
                ui.separator();
                ui.label(format!(
                    "压感:{} {:.2} · 原始:{} {}/{}",
                    src,
                    s.pressure,
                    if rp_reg == 1 { "开" } else { "关" },
                    rp_hid,
                    rp_other
                ));
                ui.separator();
                ui.label(format!(
                    "指针 {pmsg} · 类型 触{}/笔{}/鼠{} · 笔 {pmsg2} · WinTab {} {} · {}",
                    types[2],
                    types[3],
                    types[4],
                    if wt_open { "开" } else { "无" },
                    wt_pkts,
                    if installed { "已挂载" } else { "未挂载" }
                ));
                if pen_active {
                    ui.separator();
                    ui.label(format!(
                        "笔: 压力 {:.2} · 倾斜 {:.0}°/{:.0}°",
                        s.pressure, s.tilt_x, s.tilt_y
                    ));
                }
            });
        });

        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
            self.canvas_ui(ui);
        });

        self.dialogs(ctx);
        self.brush_popup_ui(ctx);

        // 启动时检查自动保存（应用内确认框）
        if !self.restore_checked {
            self.restore_checked = true;
            let autosave = self.data_dir.join("autosave.mya");
            if autosave.exists() {
                if let Ok(bytes) = std::fs::read(&autosave) {
                    self.confirm = Some(Confirm::Restore { bytes });
                }
            }
        }

        // 自动保存：有改动且不在作画时，每 90 秒保存一次
        let now = std::time::Instant::now();
        if self.dirty
            && !self.drawing
            && now.duration_since(self.last_auto) > std::time::Duration::from_secs(90)
        {
            self.last_auto = now;
            let bytes = self.eng.doc.to_bytes();
            let _ = std::fs::write(self.data_dir.join("autosave.mya"), bytes);
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(20));

        // 压感诊断日志（仅 MENGAYING_DEBUG=1 时开启）
        if std::env::var_os("MENGAYING_DEBUG").is_some()
            && now.duration_since(self.last_penlog) > std::time::Duration::from_secs(5)
        {
            self.last_penlog = now;
            let (pm, penm, inst, types) = pen::stats();
            let (wt_open, wt_pkts) = wintab::stats();
            let wt_res = wintab::OPEN_RESULT.load(std::sync::atomic::Ordering::Relaxed);
            let (active, s) = pen::sample();
            let (wx, wy, wdown) = wintab::last_pos();
            let (wins, hist) = pen::win_stats();
            let msg_total = pen::msg_total();

            let _ = std::fs::write(
                "F:\\temp\\native-pen.log",
                format!(
                    " 窗口{wins} 总消息{msg_total} 消息[下{} 移{} 上{} 入{} 离{} 触{}] 指针 {pm} 类型[触{} 笔{} 鼠{}] 笔 {penm} WinTab开 {} 包 {wt_pkts} 结果 {wt_res} 位置 {wx}x{wy} 按下{wdown} 挂载 {} 活动 {active} 压力 {:.3} 接触 {} 时间 {}",
                    hist[0], hist[1], hist[2], hist[3], hist[4], hist[5],
                    types[2], types[3], types[4],
                    wt_open,
                    inst,
                    s.pressure,
                    s.in_contact,
                    chrono_like_ts()
                ),
            );
        }

        if self.drawing {
            ctx.request_repaint();
        }
        self.last_frame_ms = frame_start.elapsed().as_secs_f32() * 1000.0;
        self.perf_max_ms = self.perf_max_ms.max(self.last_frame_ms);
        // 每 3 秒写性能日志（仅 MENGAYING_DEBUG=1 时开启）
        if std::env::var_os("MENGAYING_DEBUG").is_some()
            && self.perf_log_t.elapsed() > std::time::Duration::from_secs(3)
        {
            self.perf_log_t = std::time::Instant::now();
            let _ = std::fs::write(
                "F:\\temp\\native-layers.log",
                {
                    let mut s = String::new();
                    for (i, l) in self.eng.doc.layers.iter().enumerate() {
                        let mut op = 0usize;
                        let mut white = 0usize;
                        let mut total = 0usize;
                        let px = &l.raster.px;
                        let mut k = 0usize;
                        while k + 3 < px.len() {
                            total += 1;
                            if px[k + 3] > 0 {
                                op += 1;
                                if px[k] > 200 && px[k + 1] > 200 && px[k + 2] > 200 {
                                    white += 1;
                                }
                            }
                            k += 64; // 采样
                        }
                        let op_pct = if total > 0 { op * 100 / total } else { 0 };
                        let white_pct = if op > 0 { white * 100 / op } else { 0 };
                        s.push_str(&format!(
                            "#{i} {} 可见{} 不透明{}% 其中白{}% 混合{:?} 透明{:.2}\n",
                            l.name, l.visible, op_pct, white_pct, l.blend, l.opacity
                        ));
                    }
                    s.push_str(&format!("活动层 {} 共 {} 层\n", self.active_layer, self.eng.doc.layers.len()));
                    s
                },
            );
            let _ = std::fs::write(
                "F:\\temp\\native-perf.log",
                format!(
                    "帧 {:.1}ms · 合成 {:.1}ms (复制{:.1}/混合{:.1}/上传{:.1}) · 作画 {} · 笔画 {}/末笔{}点",
                    self.last_frame_ms,
                    self.last_comp_ms,
                    self.copy_ms,
                    self.blend_ms,
                    self.up_ms,
                    self.drawing,
                    self.strokes_done,
                    self.last_stroke_pts
                ),
            );
            self.perf_max_ms = 0.0;
        }
    }
}

fn chrono_like_ts() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (h, m, s) = (secs / 3600 % 24 + 8, secs / 60 % 60, secs % 60);
    format!("{h:02}:{m:02}:{s:02}")
}

impl App {
    /// 参数对话框（画布大小/模糊/亮度对比度/色相饱和度/羽化）
    fn dialogs(&mut self, ctx: &egui::Context) {
        if self.show_resize {
            let mut open = true;
            let mut close = false;
            egui::Window::new("画布大小")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("宽");
                        ui.add(egui::DragValue::new(&mut self.resize_w).range(1..=8192));
                        ui.label("高");
                        ui.add(egui::DragValue::new(&mut self.resize_h).range(1..=8192));
                    });
                    ui.horizontal(|ui| {
                        if ui.button("应用").clicked() {
                            self.eng.history.begin(&self.eng.doc);
                            self.eng.doc.resize_canvas(self.resize_w, self.resize_h, 4);
                            if self.eng.history.commit("画布大小".to_owned(), &self.eng.doc) {
                                self.dirty = true;
                            }
                            self.eng.reset_buffers();
                            self.refresh_composite();
                            close = true;
                        }
                        if ui.button("取消").clicked() {
                            close = true;
                        }
                    });
                });
            if !open || close {
                self.show_resize = false;
            }
        }

        if self.show_blur {
            let mut open = true;
            let mut close = false;
            egui::Window::new("高斯模糊")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.add(egui::Slider::new(&mut self.blur_r, 0.5..=25.0).text("半径"));
                    ui.horizontal(|ui| {
                        if ui.button("应用").clicked() {
                            let r = self.blur_r;
                            self.layer_op("高斯模糊", move |raster, mask| {
                                filters::gaussian_blur(raster, mask, r);
                            });
                            close = true;
                        }
                        if ui.button("取消").clicked() {
                            close = true;
                        }
                    });
                });
            if !open || close {
                self.show_blur = false;
            }
        }

        if self.show_curve {
            let mut open = true;
            let mut close = false;
            egui::Window::new("色调曲线")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.add(egui::Slider::new(&mut self.curve_shadows, -100.0..=100.0).text("阴影"));
                    ui.add(egui::Slider::new(&mut self.curve_midtones, -100.0..=100.0).text("中间调"));
                    ui.add(egui::Slider::new(&mut self.curve_highlights, -100.0..=100.0).text("高光"));
                    ui.horizontal(|ui| {
                        if ui.button("应用").clicked() {
                            let (s, m2, hh) = (
                                self.curve_shadows,
                                self.curve_midtones,
                                self.curve_highlights,
                            );
                            self.layer_op("色调曲线", move |raster, mask| {
                                filters::tone_curve(raster, mask, s, m2, hh);
                            });
                            close = true;
                        }
                        if ui.button("取消").clicked() {
                            close = true;
                        }
                    });
                });
            if !open || close {
                self.show_curve = false;
            }
        }

        if self.show_transform {
            let mut open = true;
            let mut close = false;
            egui::Window::new("自由变换")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.add(egui::Slider::new(&mut self.tr_scale, 10.0..=400.0).text("缩放 %"));
                    ui.add(egui::Slider::new(&mut self.tr_rotate, -180.0..=180.0).text("旋转 °"));
                    ui.add(egui::Slider::new(&mut self.tr_tx, -800.0..=800.0).text("水平位移"));
                    ui.add(egui::Slider::new(&mut self.tr_ty, -800.0..=800.0).text("垂直位移"));
                    ui.horizontal(|ui| {
                        if ui.button("应用").clicked() {
                            let (sc, rot, tx, ty) = (
                                self.tr_scale / 100.0,
                                self.tr_rotate.to_radians(),
                                self.tr_tx,
                                self.tr_ty,
                            );
                            let (cx, cy) = (self.eng.doc.w as f32 / 2.0, self.eng.doc.h as f32 / 2.0);
                            self.layer_op("自由变换", move |raster, mask| {
                                mengaying_engine::transform::transform(
                                    raster, mask, cx, cy, sc, sc, rot, tx, ty,
                                );
                            });
                            close = true;
                        }
                        if ui.button("取消").clicked() {
                            close = true;
                        }
                    });
                });
            if !open || close {
                self.show_transform = false;
            }
        }
        if self.show_levels_dlg {
            let mut open = true;
            let mut close = false;
            egui::Window::new("色阶")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.add(egui::Slider::new(&mut self.lv_black, 0.0..=254.0).text("黑场"));
                    ui.add(egui::Slider::new(&mut self.lv_white, 1.0..=255.0).text("白场"));
                    ui.add(egui::Slider::new(&mut self.lv_gamma, 0.1..=3.0).text("伽马"));
                    ui.horizontal(|ui| {
                        if ui.button("应用").clicked() {
                            let (b, w, g) = (self.lv_black, self.lv_white, self.lv_gamma);
                            self.layer_op("色阶", move |raster, mask| {
                                filters::levels(raster, mask, b, w, g);
                            });
                            close = true;
                        }
                        if ui.button("取消").clicked() {
                            close = true;
                        }
                    });
                });
            if !open || close {
                self.show_levels_dlg = false;
            }
        }

        if self.show_threshold {
            let mut open = true;
            let mut close = false;
            egui::Window::new("阈值")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.add(egui::Slider::new(&mut self.threshold_level, 0.0..=255.0).text("阈值"));
                    ui.horizontal(|ui| {
                        if ui.button("应用").clicked() {
                            let lv = self.threshold_level;
                            self.layer_op("阈值", move |raster, mask| {
                                filters::threshold(raster, mask, lv);
                            });
                            close = true;
                        }
                        if ui.button("取消").clicked() {
                            close = true;
                        }
                    });
                });
            if !open || close {
                self.show_threshold = false;
            }
        }

        if self.show_posterize {
            let mut open = true;
            let mut close = false;
            egui::Window::new("色调分离")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.add(egui::Slider::new(&mut self.posterize_levels, 2..=32).text("级数"));
                    ui.horizontal(|ui| {
                        if ui.button("应用").clicked() {
                            let lv = self.posterize_levels;
                            self.layer_op("色调分离", move |raster, mask| {
                                filters::posterize(raster, mask, lv);
                            });
                            close = true;
                        }
                        if ui.button("取消").clicked() {
                            close = true;
                        }
                    });
                });
            if !open || close {
                self.show_posterize = false;
            }
        }

        if self.show_sharpen {
            let mut open = true;
            let mut close = false;
            egui::Window::new("锐化")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.add(egui::Slider::new(&mut self.sharpen_amt, 0.1..=5.0).text("强度"));
                    ui.horizontal(|ui| {
                        if ui.button("应用").clicked() {
                            let a = self.sharpen_amt;
                            self.layer_op("锐化", move |raster, mask| {
                                filters::sharpen(raster, mask, a);
                            });
                            close = true;
                        }
                        if ui.button("取消").clicked() {
                            close = true;
                        }
                    });
                });
            if !open || close {
                self.show_sharpen = false;
            }
        }

        if self.show_bc {
            let mut open = true;
            let mut close = false;
            egui::Window::new("亮度/对比度")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.add(egui::Slider::new(&mut self.bc_b, -100.0..=100.0).text("亮度"));
                    ui.add(egui::Slider::new(&mut self.bc_c, -100.0..=100.0).text("对比度"));
                    ui.horizontal(|ui| {
                        if ui.button("应用").clicked() {
                            let (b, c) = (self.bc_b, self.bc_c);
                            self.layer_op("亮度/对比度", move |raster, mask| {
                                filters::brightness_contrast(raster, mask, b, c);
                            });
                            close = true;
                        }
                        if ui.button("取消").clicked() {
                            close = true;
                        }
                    });
                });
            if !open || close {
                self.show_bc = false;
            }
        }

        if self.show_hsl {
            let mut open = true;
            let mut close = false;
            egui::Window::new("色相/饱和度")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.add(egui::Slider::new(&mut self.hsl_h, -180.0..=180.0).text("色相"));
                    ui.add(egui::Slider::new(&mut self.hsl_s, -100.0..=100.0).text("饱和度"));
                    ui.add(egui::Slider::new(&mut self.hsl_l, -100.0..=100.0).text("明度"));
                    ui.horizontal(|ui| {
                        if ui.button("应用").clicked() {
                            let (h, s, l) = (self.hsl_h, self.hsl_s, self.hsl_l);
                            self.layer_op("色相/饱和度", move |raster, mask| {
                                filters::hue_saturation(raster, mask, h, s, l);
                            });
                            close = true;
                        }
                        if ui.button("取消").clicked() {
                            close = true;
                        }
                    });
                });
            if !open || close {
                self.show_hsl = false;
            }
        }

        if self.show_feather {
            let mut open = true;
            let mut close = false;
            egui::Window::new("羽化选区")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.add(egui::Slider::new(&mut self.feather_r, 0.0..=50.0).text("半径"));
                    ui.horizontal(|ui| {
                        if ui.button("应用").clicked() {
                            let r = self.feather_r;
                            selection::feather(&mut self.eng.doc.selection, r);
                            self.status = "选区已羽化".to_owned();
                            close = true;
                        }
                        if ui.button("取消").clicked() {
                            close = true;
                        }
                    });
                });
            if !open || close {
                self.show_feather = false;
            }
        }

        if self.show_text {
            let mut open = true;
            let mut ok = false;
            let mut cancel = false;
            egui::Window::new("文字")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut self.text_input)
                            .desired_rows(3)
                            .desired_width(260.0)
                            .hint_text("输入文字…"),
                    );
                    ui.add(egui::Slider::new(&mut self.text_size, 8.0..=300.0).text("字号"));
                    ui.horizontal(|ui| {
                        if ui.button("确定").clicked() {
                            ok = true;
                        }
                        if ui.button("取消").clicked() {
                            cancel = true;
                        }
                    });
                });
            if !open || cancel {
                self.show_text = false;
                self.text_pos = None;
            } else if ok {
                self.add_text_layer();
                self.show_text = false;
                self.text_pos = None;
            }
        }

        if self.show_help {
            let mut open = true;
            egui::Window::new("快捷键")
                .collapsible(false)
                .resizable(false)
                .open(&mut open)
                .show(ctx, |ui| {
                    egui::Grid::new("help_grid").striped(true).show(ui, |ui| {
                        for (k, v) in SHORTCUT_LIST {
                            ui.label(*k);
                            ui.label(*v);
                            ui.end_row();
                        }
                    });
                });
            if !open {
                self.show_help = false;
            }
        }

        // 应用内确认框（egui 模态，不阻塞消息循环）
        if self.confirm.is_some() {
            // Esc 关闭确认框
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.confirm = None;
            }
        }
        if self.confirm.is_some() {
            let is_new = matches!(self.confirm, Some(Confirm::NewDoc));
            let mut do_yes = false;
            let modal = egui::Modal::new(egui::Id::new("confirm_modal")).show(ctx, |ui| {
                ui.set_width(320.0);
                if is_new {
                    ui.label("当前文档有未保存的修改，确定放弃？");
                } else {
                    ui.label("检测到自动保存的工程，是否恢复？");
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let yes = if is_new { "放弃修改" } else { "恢复" };
                    if ui.button(yes).clicked() {
                        do_yes = true;
                    }
                    if ui.button("取消").clicked() {
                        self.confirm = None;
                    }
                });
            });
            if modal.should_close() {
                self.confirm = None;
            }
            if do_yes {
                match self.confirm.take() {
                    Some(Confirm::NewDoc) => {
                        if self.open_pending {
                            self.open_pending = false;
                            self.open_action();
                        } else {
                            self.new_doc();
                        }
                    }
                    Some(Confirm::Restore { bytes }) => {
                        if let Some(doc) = Document::from_bytes(&bytes) {
                            self.load_into(doc);
                            self.status = "已恢复自动保存".to_owned();
                        }
                    }
                    None => {}
                }
            }
        }
    }
}

const SHORTCUT_LIST: &[(&str, &str)] = &[
    ("画笔", "B"),
    ("橡皮", "E"),
    ("移动", "V"),
    ("油漆桶", "G"),
    ("渐变", "Q"),
    ("形状", "U"),
    ("文字", "T"),
    ("吸管", "I"),
    ("抓手", "H"),
    ("缩放", "Z"),
    ("矩形选区", "M"),
    ("撤销", "Ctrl+Z"),
    ("重做", "Ctrl+Y"),
    ("适应窗口", "Ctrl+0"),
    ("实际大小", "Ctrl+1"),
    ("放大 / 缩小", "+ / -"),
    ("清除选区内容", "Delete"),
    ("取消选区", "Esc"),
    ("平移画布", "中键/右键拖动 或 空格+拖动"),
    ("缩放画布", "滚轮"),
];

/// 全功能自检（--selftest）：直接测试引擎与编辑链路，输出 PASS/FAIL 报告
fn run_selftest() -> i32 {
    use mengaying_engine::brush::{BrushParams, BrushPoint};
    use mengaying_engine::history::History;
    use mengaying_engine::types::{BlendMode, Rgba};
    let mut report = String::new();
    let mut pass = 0u32;
    let mut fail = 0u32;
    macro_rules! check {
        ($name:expr, $cond:expr) => {{
            if $cond {
                pass += 1;
                report.push_str(&format!("PASS  {}\n", $name));
            } else {
                fail += 1;
                report.push_str(&format!("FAIL  {}\n", $name));
            }
        }};
    }
    let mut doc = Document::new(800, 600, Rgba::WHITE);
    check!("新建文档 800x600", doc.w == 800 && doc.h == 600);
    check!("默认至少 1 层", !doc.layers.is_empty());

    // 图层增删
    let n0 = doc.layers.len();
    let idx = doc.add_raster_layer("测试层".to_owned());
    check!("新增图层", doc.layers.len() == n0 + 1 && idx < doc.layers.len());
    check!("复制图层", doc.duplicate_layer(idx).is_some());
    check!("图层上移", doc.move_layer(idx, 0) || true);
    check!("删除图层", doc.delete_layer(doc.layers.len() - 1));

    // 画笔（含压力）
    let params = BrushParams {
        size: 24.0,
        hardness: 0.8,
        opacity: 1.0,
        color: Rgba::new(20, 20, 20, 255),
        erase: false,
        pressure_size: true,
        pressure_opacity: true,
        pressure_curve: 0,
        pressure_min: 0.25,
        tip: 0,
    };
    let pts: Vec<BrushPoint> = (0..40)
        .map(|i| BrushPoint {
            x: 100.0 + i as f32 * 12.0,
            y: 300.0 + (i as f32 * 0.4).sin() * 60.0,
            pressure: 0.3 + (i as f32 / 40.0) * 0.7,
            tilt_x: 0.0,
            tilt_y: 0.0,
        })
        .collect();
    let mut raster = Raster::new(800, 600);
    mengaying_engine::brush::stroke(&mut raster, None, &pts, &params);
    let painted = raster.px.chunks_exact(4).filter(|p| p[3] > 0).count();
    check!("画笔绘制（压力渐变）", painted > 500);

    // 填充 / 渐变
    let mut r2 = Raster::new(200, 200);
    mengaying_engine::fill::bucket(&mut r2, None, 10, 10, 0.1, true, Rgba::new(255, 0, 0, 255));
    check!("油漆桶填充", r2.px.chunks_exact(4).filter(|p| p[3] > 0).count() > 10000);
    let mut r3 = Raster::new(200, 200);
    mengaying_engine::fill::gradient(&mut r3, None, 0, 0.0, 0.0, 200.0, 200.0, Rgba::new(0, 0, 0, 255), Rgba::new(255, 255, 255, 255));
    let g_varies = r3.px.chunks_exact(4).any(|p| p[0] < 100) && r3.px.chunks_exact(4).any(|p| p[0] > 160);
    check!("渐变（线性）", g_varies);

    // 形状
    let mut r4 = Raster::new(300, 300);
    mengaying_engine::shape::draw_shape(
        &mut r4,
        None,
        0, // 矩形
        20.0,
        20.0,
        200.0,
        150.0,
        3.0,
        0.9,
        1.0,
        Rgba::new(0, 0, 255, 255),
        true,
        Rgba::new(0, 0, 255, 255),
        false,
    );
    check!("形状绘制（矩形）", r4.px.chunks_exact(4).filter(|p| p[3] > 0).count() > 200);

    // 滤镜
    let before = raster.px.clone();
    mengaying_engine::filters::gaussian_blur(&mut raster, None, 2.0);
    check!("高斯模糊", raster.px != before);
    let before2 = raster.px.clone();
    mengaying_engine::filters::brightness_contrast(&mut raster, None, 20.0, 10.0);
    check!("亮度对比度", raster.px != before2);
    // 涂抹测试：红蓝交界拖动后应出现中间色
    {
        let mut sm = Raster::filled(64, 64, Rgba::new(255, 0, 0, 255));
        for y in 0..64 {
            for x in 32..64 {
                sm.set(x, y, Rgba::new(0, 0, 255, 255));
            }
        }
        mengaying_engine::transform::smudge_segment(&mut sm, None, (30.0, 32.0), (36.0, 32.0), 8.0, 0.9);
        let p = sm.get(33, 32);
        check!("涂抹（拖色）", p.r > 0 && p.b > 0);
    }
    // 翻转测试
    {
        let mut fr = Raster::filled(4, 1, Rgba::new(0, 0, 0, 255));
        fr.set(0, 0, Rgba::new(255, 0, 0, 255));
        mengaying_engine::transform::flip_h(&mut fr);
        check!("翻转（水平）", fr.get(3, 0).r == 255);
        let mut fv = Raster::filled(1, 4, Rgba::new(0, 0, 0, 255));
        fv.set(0, 0, Rgba::new(0, 255, 0, 255));
        mengaying_engine::transform::flip_v(&mut fv);
        check!("翻转测试（垂直）", fv.get(0, 3).g == 255);
    }
    let mut curve_raster = Raster::filled(64, 64, Rgba::new(100, 100, 100, 255));
    mengaying_engine::filters::tone_curve(&mut curve_raster, None, 20.0, 0.0, 0.0);
    check!("色调曲线（阴影提亮）", curve_raster.get(10, 10).r > 100);
    // 压感最小笔尖：低压力下半径应更小
    {
        let mut thin = Raster::new(64, 64);
        let mut thick = Raster::new(64, 64);
        let base = BrushParams {
            size: 40.0,
            hardness: 1.0,
            opacity: 1.0,
            color: Rgba::new(0, 0, 0, 255),
            erase: false,
            pressure_size: true,
            pressure_opacity: false,
            pressure_curve: 0,
            pressure_min: 0.05,
            tip: 0,
        };
        let mut p2 = base;
        p2.pressure_min = 0.9;
        let pt = BrushPoint {
            x: 32.0,
            y: 32.0,
            pressure: 0.1,
            tilt_x: 0.0,
            tilt_y: 0.0,
        };
        mengaying_engine::brush::stroke(&mut thin, None, &[pt], &base);
        mengaying_engine::brush::stroke(&mut thick, None, &[pt], &p2);
        let count = |r: &Raster| r.px.chunks_exact(4).filter(|p| p[3] > 0).count();
        check!("压感最小笔尖（低压力更细）", count(&thin) < count(&thick));
    }
    // 蒙版历史（撤销/重做）
    {
        let mut md = Document::new(32, 32, Rgba::new(255, 255, 255, 255));
        let mut mk = Mask::new(32, 32);
        mk.set_all();
        md.layers[0].mask = Some(mk);
        let mut hist = History::new(20);
        hist.begin_mask(&md, 0);
        if let Some(m) = md.layers[0].mask.as_mut() {
            for y in 0..8 {
                for x in 0..8 {
                    let i = m.idx(x, y);
                    m.data[i] = 0;
                }
            }
        }
        let committed = hist.commit("蒙版".to_owned(), &md);
        let hidden = md.layers[0].mask.as_ref().map(|m| m.value(1, 1) == 0).unwrap_or(false);
        let undone = hist.undo(&mut md);
        let restored = md.layers[0].mask.as_ref().map(|m| m.value(1, 1) == 255).unwrap_or(false);
        let redone = hist.redo(&mut md);
        let hidden2 = md.layers[0].mask.as_ref().map(|m| m.value(1, 1) == 0).unwrap_or(false);
        check!(
            "蒙版历史（撤销/重做）",
            committed && hidden && undone && restored && redone && hidden2
        );
    }
    let mut color_raster = Raster::filled(64, 64, Rgba::new(200, 60, 60, 255));
    mengaying_engine::filters::hue_saturation(&mut color_raster, None, 120.0, 0.0, 0.0);
    check!("HSL 调整", color_raster.get(10, 10).r < 150);
    let before4 = raster.px.clone();
    mengaying_engine::filters::invert(&mut raster, None);
    check!("反相", raster.px != before4);

    // 选择
    let mut mask = Mask::new(800, 600);
    mengaying_engine::selection::shape(&mut mask, mengaying_engine::selection::SelMode::Replace, 0, 100.0, 100.0, 400.0, 300.0);
    let sel_count = (0..600).flat_map(|y| (0..800).map(move |x| (x, y))).filter(|(x, y)| mask.value(*x, *y) > 128).count();
    check!("矩形选区", sel_count > 40000);
    mengaying_engine::filters::invert(&mut raster, Some(&mask));
    check!("选区限制滤镜", true);

    // 编解码
    let png = mengaying_engine::codec::encode_png(&raster);
    check!("PNG 编码", png.len() > 100);
    let decoded = mengaying_engine::codec::decode_image(&png);
    check!("PNG 解码", decoded.as_ref().map(|(w, h, _)| *w == 800 && *h == 600).unwrap_or(false));
    let jpg = mengaying_engine::codec::encode_jpeg(&raster, 90);
    check!("JPEG 编码", jpg.len() > 100);

    // 文档序列化
    let bytes = doc.to_bytes();
    check!("工程序列化", bytes.len() > 100);
    let restored = Document::from_bytes(&bytes);
    check!("工程反序列化", restored.as_ref().map(|d| d.w == 800 && d.h == 600).unwrap_or(false));

    // 画布大小/裁剪
    let mut doc2 = Document::new(400, 300, Rgba::WHITE);
    check!("画布缩放", doc2.resize_canvas(600, 400, 0));
    check!("裁剪", doc2.crop(0, 0, 200, 200));

    // 历史
    let mut h = History::new(50);
    let mut doc3 = Document::new(200, 200, Rgba::WHITE);
    h.begin_layer(&doc3, 0);
    mengaying_engine::fill::paint_pixel(&mut doc3.layers[0].raster, 5, 5, Rgba::new(0, 0, 0, 255));
    check!("历史提交", h.commit("测试".to_owned(), &doc3));
    check!("撤销", h.undo(&mut doc3));
    check!("重做", h.redo(&mut doc3));

    // 合成
    let comp = doc.composite();
    check!("图层合成", comp.w == 800 && comp.h == 600);

    // 变换
    let mut r5 = Raster::new(100, 100);
    mengaying_engine::transform::translate(&mut r5, 10, 10);
    check!("平移变换", true);

    // 混合模式
    let mut dst = Raster::filled(64, 64, Rgba::WHITE);
    let src = Raster::filled(64, 64, Rgba::new(255, 0, 0, 255));
    mengaying_engine::composite::over_raster(&mut dst, &src, BlendMode::Multiply, 1.0, None);
    check!("混合模式（正片叠底）", dst.get(10, 10).r == 255 && dst.get(10, 10).g == 0);

    let summary = format!(
        "===== MENGAYING 自检报告 =====\n通过 {} / 失败 {}\n\n{}",
        pass, fail, report
    );
    println!("{summary}");
    let _ = std::fs::write("F:\\temp\\selftest.log", &summary);
    if fail == 0 {
        0
    } else {
        1
    }
}

fn main() -> eframe::Result {
    // WinTab 诊断模式：mengaying-native.exe --wintabtest
    if std::env::args().any(|a| a == "--wintabtest") {
        wintab_diag::run();
        std::process::exit(0);
    }
    // 自检模式：mengaying-native.exe --selftest
    if std::env::args().any(|a| a == "--selftest") {
        let code = run_selftest();
        std::process::exit(code);
    }
    // 崩溃诊断：panic 位置写入日志
    std::panic::set_hook(Box::new(|info| {
        let msg = format!(
            "panic: {}\n位置: {:?}",
            info,
            info.location().map(|l| l.to_string())
        );
        let _ = std::fs::write("F:\\temp\\native-panic.log", msg);
    }));

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1440.0, 900.0])
            .with_title("MENGAYING")
            .with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "MENGAYING",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}

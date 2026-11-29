// MENGAYING 应用总控：UI 编排、输入路由、菜单动作、渲染循环

import {
  Engine,
  WasmExports,
  createEngine,
  createEngineFromImage,
  packColor,
  hexToRgb,
  MERGED,
  FAIL,
  type BrushParams,
  type TextMetaJS,
} from "./engine/bridge";
import { Viewport, type Vec2 } from "./core/viewport";
import { GLView } from "./core/gl";
import { Overlay } from "./core/overlay";
import { type Tool, type AppLike } from "./tools/tool";
import { BrushTool, EraserTool } from "./tools/brush";
import { RectSelectTool, EllipseSelectTool, LassoTool } from "./tools/select";
import { WandTool } from "./tools/wand";
import { TextTool } from "./tools/text";
import { EyedropperTool } from "./tools/eyedropper";
import { HandTool, ZoomTool } from "./tools/hand";
import { MoveTool } from "./tools/move";
import { BucketTool } from "./tools/bucket";
import { GradientTool } from "./tools/gradient";
import { CropTool } from "./tools/crop";
import { ShapeTool } from "./tools/shape";
import { MenuBar, type MenuDef, type MenuEntry } from "./ui/menubar";
import { showModal, confirm, type Field } from "./ui/modal";
import { showContextMenu, type CtxRow } from "./ui/contextmenu";
import { LayersPanel, BrushPanel, ColorPanel, HistoryPanel } from "./ui/panels";
import { NavigatorPanel } from "./ui/navigator";
import { ThemePanel } from "./ui/themepanel";
import { applyTheme, DEFAULT_THEME, type ThemeDef } from "./theme";
import {
  SHORTCUT_ACTIONS,
  formatBinding,
  matchBinding,
  bindingEquals,
  type Binding,
} from "./shortcuts";
import { ApiPanel } from "./api/panel";
import { t, setLang, type Lang } from "./i18n";
import { isTauri, b64ToBytes, bytesToB64, clipboardWriteImage, clipboardReadImage } from "./util";

/** 工具标签去掉快捷键后缀（历史记录显示用） */
function tl(key: string): string {
  return t(key).replace(/\s*\([^)]*\)\s*$/, "");
}

const TOOL_CTORS = [
  BrushTool,
  EraserTool,
  EyedropperTool,
  RectSelectTool,
  EllipseSelectTool,
  LassoTool,
  WandTool,
  TextTool,
  MoveTool,
  BucketTool,
  GradientTool,
  CropTool,
  ShapeTool,
  HandTool,
  ZoomTool,
] as const;

const TOOL_GLYPHS: Record<string, string> = {
  brush: "B",
  eraser: "E",
  eyedropper: "I",
  rectSel: "M",
  ellipseSel: "O",
  lasso: "L",
  wand: "W",
  text: "T",
  move: "V",
  bucket: "G",
  gradient: "Q",
  crop: "C",
  shape: "U",
  hand: "H",
  zoom: "Z",
};

const SHORTCUT_TOOLS_PLACEHOLDER = null;
void SHORTCUT_TOOLS_PLACEHOLDER;

export class App implements AppLike {
  engine: Engine;
  readonly viewport: Viewport;
  readonly overlay: Overlay;
  state = {
    fg: "#1e90ff",
    bg: "#ffffff",
    brushSize: 12,
    brushHardness: 0.8,
    brushOpacity: 1,
    wandTolerance: 24,
    activeLayer: 0,
    projectPath: null as string | null,
    maskEditing: false,
    recentPaths: [] as string[],
    shapeKind: 1 as 0 | 1 | 2,
    brushPressureSize: true,
    brushPressureOpacity: true,
    brushPressureCurve: 0 as 0 | 1 | 2,
    brushTip: 0 as 0 | 1 | 2 | 3 | 4,
    theme: { ...DEFAULT_THEME } as ThemeDef,
    panels: ["nav", "theme", "color", "brush", "layers", "history", "api"] as string[],
    panelCollapsed: {} as Record<string, boolean>,
    rightWidth: 272,
    shortcuts: {} as Record<string, Binding>,
  };

  private transformState: {
    tx: number;
    ty: number;
    sx: number;
    sy: number;
    rot: number;
    box: { x: number; y: number; w: number; h: number };
    center: { x: number; y: number };
  } | null = null;
  private transformMode: "move" | "scale" | "rotate" | null = null;
  private transformLast: Vec2 = { x: 0, y: 0 };
  private transformStartDist = 0;
  private transformStartAngle = 0;
  private transformCorner: Vec2 = { x: 0, y: 0 };
  private transformGhost: HTMLCanvasElement | null = null;
  private penErase = false;
  private spaceHeld = false;
  private pointers = new Map<number, { x: number; y: number }>();
  private lastPinchDist = 0;
  private interactionPointerId = -1;

  private gl: GLView;
  private tools = new Map<string, Tool>();
  private activeTool: Tool;
  private compositeBuf: Uint8Array = new Uint8Array(0);
  private compositeW = 0;
  private compositeH = 0;
  private docW = 1920;
  private docH = 1080;
  private lastMouseDoc: Vec2 = { x: 0, y: 0 };
  private raf = 0;
  private t0 = performance.now();
  private dpr = Math.min(window.devicePixelRatio || 1, 2);
  private panState: { last: Vec2 } | null = null;
  private editingTextLayer: number | null = null;
  private textEditorEl: HTMLElement | null = null;
  private compositeDirty = false;
  private firstLayout = true;
  private dirty = false;
  private autosaveTimer = 0;
  private dataDir = "";
  private layerGen = 0;
  private thumbCache = new Map<string, { w: number; h: number; data: Uint8Array }>();

  // DOM
  private menubarSlot!: HTMLElement;
  private toolrail!: HTMLElement;
  private right!: HTMLElement;
  private canvasWrap!: HTMLDivElement;
  private glCanvas!: HTMLCanvasElement;
  private overlayCanvas!: HTMLCanvasElement;
  private statusZoom!: HTMLSpanElement;
  private statusPos!: HTMLSpanElement;
  private statusSize!: HTMLSpanElement;
  private statusMem!: HTMLSpanElement;
  private statusSel!: HTMLSpanElement;
  private statusMask!: HTMLSpanElement;
  private statusTool!: HTMLSpanElement;
  private statusLayer!: HTMLSpanElement;
  private layersPanel!: LayersPanel;
  private brushPanel!: BrushPanel;
  private colorPanel!: ColorPanel;
  private historyPanel!: HistoryPanel;
  private navPanel!: NavigatorPanel;
  private themePanel!: ThemePanel;
  private navThumb: HTMLCanvasElement | null = null;

  constructor(private root: HTMLElement, private ex: WasmExports) {
    this.engine = createEngine(ex, 1920, 1080, 0)!;
    this.viewport = new Viewport(1920, 1080);
    this.buildSkeleton();
    this.overlay = new Overlay(this.overlayCanvas);
    this.gl = new GLView(this.glCanvas);

    for (const C of TOOL_CTORS) {
      const tool = new C(this);
      this.tools.set(tool.id, tool);
    }
    this.activeTool = this.tools.get("brush")!;
    this.activeTool.onActivate();

    this.buildChrome();
    this.bindInput();
    this.resize();
    this.refresh();
    this.startFrame();
    this.startAutosave();
    void this.loadRecent();
    void this.loadTheme();
    void this.loadPanels();
    void this.loadCustomBrush();
    void this.loadShortcuts();
    void this.restoreAutosavePrompt();
    this.installErrorLogger();
  }

  /** 前端异常记录到数据目录 error.log（排查用） */
  private installErrorLogger(): void {
    const log = async (msg: string) => {
      try {
        if (!isTauri()) return;
        const { invoke } = await import("@tauri-apps/api/core");
        const line = `[${new Date().toISOString()}] ${msg}\n`;
        const enc = new TextEncoder().encode(line);
        const b64 = bytesToB64(enc);
        const dir = this.dataDir || "F:\\MENGAYINGData";
        await invoke("append_file", { path: dir + "\\error.log", dataBase64: b64 });
        void b64;
      } catch {
        // 静默
      }
    };
    window.addEventListener("error", (e) => void log(`error: ${e.message} @ ${e.filename}:${e.lineno}`));
    window.addEventListener("unhandledrejection", (e) => {
      const r = e.reason;
      void log(`unhandledrejection: ${r instanceof Error ? r.stack ?? r.message : String(r)}`);
    });
  }

  // ================= 骨架 =================

  private buildSkeleton(): void {
    this.root.innerHTML = "";
    this.root.className = "app";

    this.menubarSlot = document.createElement("div");
    this.menubarSlot.className = "menubar-slot";

    const main = document.createElement("div");
    main.className = "main";

    this.toolrail = document.createElement("div");
    this.toolrail.className = "toolrail";

    const center = document.createElement("div");
    center.className = "center";
    this.canvasWrap = document.createElement("div");
    this.canvasWrap.className = "canvas-wrap";
    this.glCanvas = document.createElement("canvas");
    this.glCanvas.className = "gl-canvas";
    this.overlayCanvas = document.createElement("canvas");
    this.overlayCanvas.className = "overlay-canvas";
    this.canvasWrap.append(this.glCanvas, this.overlayCanvas);
    center.appendChild(this.canvasWrap);

    const statusbar = document.createElement("div");
    statusbar.className = "statusbar";
    this.statusTool = document.createElement("span");
    this.statusTool.className = "status-tool";
    this.statusLayer = document.createElement("span");
    this.statusLayer.className = "status-layer";
    const sp1 = document.createElement("span");
    sp1.append(document.createTextNode(t("status.size") + ": "));
    this.statusSize = document.createElement("span");
    sp1.appendChild(this.statusSize);
    const sp2 = document.createElement("span");
    sp2.append(document.createTextNode(t("status.pos") + ": "));
    this.statusPos = document.createElement("span");
    sp2.appendChild(this.statusPos);
    const sp3 = document.createElement("span");
    sp3.append(document.createTextNode(t("status.zoom") + ": "));
    this.statusZoom = document.createElement("span");
    sp3.appendChild(this.statusZoom);
    const sp4 = document.createElement("span");
    this.statusSel = document.createElement("span");
    this.statusSel.className = "status-sel";
    this.statusSel.textContent = "";
    sp4.appendChild(this.statusSel);
    const sp5 = document.createElement("span");
    this.statusMask = document.createElement("span");
    this.statusMask.className = "status-sel";
    this.statusMask.textContent = "";
    sp5.appendChild(this.statusMask);
    this.statusMem = document.createElement("span");
    this.statusMem.className = "status-mem";
    sp5.appendChild(this.statusMem);
    statusbar.append(this.statusTool, this.statusLayer, sp1, sp2, sp3, sp4, sp5);
    center.appendChild(statusbar);

    this.right = document.createElement("div");
    this.right.className = "right";
    this.applyRightWidth();
    // 右栏宽度拖拽
    const resizer = document.createElement("div");
    resizer.className = "right-resizer";
    let resizing = false;
    resizer.addEventListener("pointerdown", (e) => {
      resizing = true;
      resizer.setPointerCapture(e.pointerId);
    });
    resizer.addEventListener("pointermove", (e) => {
      if (!resizing) return;
      const rect = this.right.getBoundingClientRect();
      const w = Math.round(rect.right - e.clientX);
      this.state.rightWidth = Math.min(420, Math.max(180, w));
      this.applyRightWidth();
    });
    resizer.addEventListener("pointerup", () => {
      resizing = false;
      void this.savePanelSettings();
    });
    this.right.appendChild(resizer);
    // 面板拖拽排序（整栏级监听，只处理面板手柄发起的拖动）
    this.right.addEventListener("dragover", (e) => {
      e.preventDefault();
      const dragged = this.right.querySelector<HTMLElement>(".panel-dragging");
      if (!dragged) return;
      const boxes = Array.from(this.right.querySelectorAll<HTMLElement>(".panel-box"));
      const target = boxes.find((b) => {
        const r = b.getBoundingClientRect();
        return e.clientY < r.top + r.height / 2;
      });
      if (target && target !== dragged) {
        this.right.insertBefore(dragged, target);
      }
    });
    this.right.addEventListener("drop", (e) => {
      e.preventDefault();
      const boxes = Array.from(this.right.querySelectorAll<HTMLElement>(".panel-box"));
      const order = boxes.map((b) => b.dataset.panelId ?? "").filter(Boolean);
      if (order.length === this.state.panels.length) {
        this.state.panels = order;
        void this.savePanelSettings();
      }
    });

    main.append(this.toolrail, center, this.right);
    this.root.append(this.menubarSlot, main);

    const ro = new ResizeObserver(() => this.resize());
    ro.observe(this.canvasWrap);
  }

  /** 可重建的 UI（菜单/工具条/面板，语言切换时重建） */
  private buildChrome(): void {
    this.buildMenuBar();

    this.toolrail.innerHTML = "";
    for (const [id] of this.tools) {
      const b = document.createElement("button");
      b.className = "tool-btn" + (id === this.activeTool.id ? " active" : "");
      b.textContent = TOOL_GLYPHS[id] ?? "?";
      b.title = t(`tool.${id}`);
      b.addEventListener("click", () => this.setTool(id));
      this.toolrail.appendChild(b);
    }

    this.right.innerHTML = "";
    const defs: Record<string, (box: HTMLElement) => void> = {
      nav: (b) => {
        this.navPanel = new NavigatorPanel(b, this);
      },
      theme: (b) => {
        this.themePanel = new ThemePanel(b, this);
      },
      color: (b) => {
        this.colorPanel = new ColorPanel(b, this);
      },
      brush: (b) => {
        this.brushPanel = new BrushPanel(b, this);
      },
      layers: (b) => {
        this.layersPanel = new LayersPanel(b, this);
      },
      history: (b) => {
        this.historyPanel = new HistoryPanel(b, this);
      },
      api: (b) => {
        void new ApiPanel(b, this);
      },
    };
    for (const id of this.state.panels) {
      const box = document.createElement("div");
      box.className = "panel-box";
      box.dataset.panelId = id;
      this.right.appendChild(box);
      const mk = defs[id];
      if (mk) {
        mk(box);
        this.decoratePanel(box, id);
      }
    }

    this.overlayCanvas.style.cursor = this.activeTool.cursor;
    this.statusTool.textContent = tl(`tool.${this.activeTool.id}`);
    this.refreshMaskStatus();
  }

  private buildMenuBar(): void {
    this.menubarSlot.innerHTML = "";
    new MenuBar(this.menubarSlot, this.buildMenus());
  }

  /** 面板装饰：折叠按钮 + 拖拽手柄 + 主体包裹 */
  private decoratePanel(box: HTMLElement, id: string): void {
    const head = box.querySelector<HTMLElement>(".panel-head");
    if (!head) return;
    const collapse = document.createElement("button");
    collapse.className = "panel-collapse";
    collapse.addEventListener("click", () => {
      this.state.panelCollapsed[id] = !this.state.panelCollapsed[id];
      this.applyPanelCollapse(box, id);
      void this.savePanelSettings();
    });
    head.prepend(collapse);
    const grip = document.createElement("span");
    grip.className = "panel-grip";
    grip.textContent = "⋮⋮";
    grip.draggable = true;
    grip.addEventListener("dragstart", (e) => {
      box.classList.add("panel-dragging");
      e.dataTransfer?.setData("text/plain", id);
      if (e.dataTransfer) e.dataTransfer.effectAllowed = "move";
    });
    grip.addEventListener("dragend", () => box.classList.remove("panel-dragging"));
    head.appendChild(grip);
    const body = document.createElement("div");
    body.className = "panel-body";
    while (box.children.length > 1) {
      body.appendChild(box.children[1]);
    }
    box.appendChild(body);
    this.applyPanelCollapse(box, id);
  }

  private applyPanelCollapse(box: HTMLElement, id: string): void {
    const collapsed = Boolean(this.state.panelCollapsed[id]);
    const body = box.querySelector<HTMLElement>(".panel-body");
    const btn = box.querySelector<HTMLElement>(".panel-collapse");
    if (body) body.style.display = collapsed ? "none" : "";
    if (btn) btn.textContent = collapsed ? "▸" : "▾";
  }

  togglePanel(id: string): void {
    const i = this.state.panels.indexOf(id);
    if (i >= 0) {
      if (this.state.panels.length <= 1) return;
      this.state.panels = this.state.panels.filter((p) => p !== id);
    } else {
      this.state.panels = [...this.state.panels, id];
    }
    void this.savePanelSettings();
    this.buildChrome();
    this.refreshPanels();
  }

  private applyRightWidth(): void {
    this.right.style.width = this.state.rightWidth + "px";
  }

  private async savePanelSettings(): Promise<void> {
    const s = await this.readAppSettings();
    s.panels = this.state.panels;
    s.panelCollapsed = this.state.panelCollapsed;
    s.rightWidth = this.state.rightWidth;
    await this.writeAppSettings(s);
  }

  private async loadPanels(): Promise<void> {
    const s = await this.readAppSettings();
    if (Array.isArray(s.panels) && s.panels.length > 0) {
      this.state.panels = s.panels as string[];
    }
    if (s.panelCollapsed && typeof s.panelCollapsed === "object") {
      this.state.panelCollapsed = s.panelCollapsed as Record<string, boolean>;
    }
    if (typeof s.rightWidth === "number" && s.rightWidth >= 180 && s.rightWidth <= 420) {
      this.state.rightWidth = s.rightWidth;
    }
    this.applyRightWidth();
    this.buildChrome();
    this.refreshPanels();
  }

  private buildRecentEntries(): (MenuEntry | "sep")[] {
    const paths = this.state.recentPaths;
    if (paths.length === 0) return [];
    const items: (MenuEntry | "sep")[] = [{ key: "recentTitle", label: t("file.recent") }];
    for (const p of paths.slice(0, 8)) {
      items.push({ key: "recent:" + p, label: p, action: () => void this.openPathAction(p) });
    }
    return items;
  }

  // ================= 渲染循环 =================

  private startFrame(): void {
    const loop = (now: number) => {
      const time = (now - this.t0) / 1000;
      // 高频更新的合成结果按帧节流上传
      if (this.compositeDirty) {
        this.compositeDirty = false;
        this.compositeBuf = this.engine.composite();
        this.gl.upload(this.compositeBuf, this.docW, this.docH);
      }
      const rect = this.viewport.docRect();
      this.gl.draw({
        x: rect.x * this.dpr,
        y: rect.y * this.dpr,
        w: rect.w * this.dpr,
        h: rect.h * this.dpr,
      });
      this.overlay.clear();
      this.overlay.drawAnts(rect, time);
      if (this.transformState) {
        this.drawTransformPreview(this.overlay.ctx);
      } else {
        this.activeTool.drawPreview(this.overlay.ctx);
      }
      this.navPanel?.render();
      this.statusZoom.textContent = Math.round(this.viewport.scale * 100) + "%";
      this.statusPos.textContent = `${Math.round(this.lastMouseDoc.x)}, ${Math.round(this.lastMouseDoc.y)}`;
      this.raf = requestAnimationFrame(loop);
    };
    this.raf = requestAnimationFrame(loop);
  }

  private resize(): void {
    const r = this.canvasWrap.getBoundingClientRect();
    if (r.width === 0 || r.height === 0) return;
    this.overlay.resize(r.width, r.height, this.dpr);
    this.gl.resize(r.width * this.dpr, r.height * this.dpr);
    this.glCanvas.style.width = r.width + "px";
    this.glCanvas.style.height = r.height + "px";
    this.viewport.resizeCanvas(r.width, r.height);
    if (this.firstLayout) {
      this.firstLayout = false;
      this.viewport.fit();
    }
    this.viewport.clampPan();
  }

  // ================= 刷新 =================

  /** 全量刷新：复合 + 上传 + 选区 + 面板 */
  refresh(): void {
    this.compositeBuf = this.engine.composite();
    this.compositeW = this.docW;
    this.compositeH = this.docH;
    this.gl.upload(this.compositeBuf, this.docW, this.docH);
    this.buildNavThumb();
    this.refreshSelection();
    this.refreshPanels();
    this.checkMemory();
  }

  private memWarned = false;
  /** WASM 内存预警（32 位渲染器上限约 2GB） */
  private checkMemory(): void {
    try {
      const used = this.ex.memory?.buffer.byteLength ?? 0;
      if (used > 1.4e9 && !this.memWarned) {
        this.memWarned = true;
        this.toast(t("msg.memWarn"));
        void this.autosave();
      } else if (used < 1.0e9) {
        this.memWarned = false;
      }
    } catch {
      // 静默
    }
  }

  /** 导航器缩略图（复用画布与 ImageData，节流更新） */
  private navCanvas: HTMLCanvasElement | null = null;
  private navCtx: CanvasRenderingContext2D | null = null;
  private navImg: ImageData | null = null;
  private navLast = 0;

  private buildNavThumb(): void {
    try {
      if (!this.compositeBuf.length) return;
      const w = this.docW;
      const h = this.docH;
      if (!this.navCanvas) {
        this.navCanvas = document.createElement("canvas");
        this.navCanvas.width = w;
        this.navCanvas.height = h;
        this.navCtx = this.navCanvas.getContext("2d")!;
        this.navImg = this.navCtx.getImageData(0, 0, w, h);
        this.navThumb = this.navCanvas;
        this.navPanel?.setThumb(this.navCanvas);
      } else if (this.navCanvas.width !== w || this.navCanvas.height !== h) {
        this.navCanvas.width = w;
        this.navCanvas.height = h;
        this.navImg = this.navCtx!.getImageData(0, 0, w, h);
      }
      // 节流：笔画频繁时最多每 400ms 更新一次
      const now = performance.now();
      if (now - this.navLast < 400) return;
      this.navLast = now;
      this.navImg!.data.set(this.compositeBuf);
      this.navCtx!.putImageData(this.navImg!, 0, 0);
      this.navThumb = this.navCanvas;
    } catch {
      // 忽略
    }
  }

  /** 标记合成脏（拖动等高频场景，帧循环节流上传） */
  requestRender(): void {
    this.compositeDirty = true;
  }

  refreshPanels(): void {
    this.layersPanel?.render();
    this.historyPanel?.render();
    this.brushPanel?.render();
  }

  refreshLayers(): void {
    this.layersPanel?.render();
    this.statusLayer.textContent = `◈ ${this.engine.layerName(this.state.activeLayer) || "#" + this.state.activeLayer}`;
  }

  refreshHistory(): void {
    this.historyPanel?.render();
  }

  refreshBrushUI(): void {
    this.brushPanel?.render();
  }

  refreshSelection(): void {
    if (this.engine.selActive()) {
      this.overlay.setSelectionMask(this.engine.selMask(), this.docW, this.docH);
      this.statusSel.textContent = "▣ " + t("status.sel");
      this.statusSel.classList.add("on");
    } else {
      this.overlay.clearSelection();
      this.statusSel.textContent = "";
      this.statusSel.classList.remove("on");
    }
  }

  // ================= 提交包装 =================

  commit(label: string, fn: () => void): void {
    this.engine.historyCancel();
    this.engine.historyBegin();
    fn();
    const changed = this.engine.historyCommit(label);
    if (changed) {
      this.dirty = true;
      this.markChanged();
      this.layerGen++;
      this.updateTitle();
    }
    this.refresh();
  }

  /** 单图层增量提交（画笔/滤镜/属性等只影响当前图层的操作） */
  commitLayer(label: string, fn: () => void): void {
    this.engine.historyCancel();
    this.engine.historyBeginLayer(this.state.activeLayer);
    fn();
    const changed = this.engine.historyCommit(label);
    if (changed) {
      this.dirty = true;
      this.markChanged();
      this.layerGen++;
      this.updateTitle();
    }
    this.refresh();
  }

  // ================= AppLike 实现 =================

  brushParams(): BrushParams {
    const [r, g, b] = hexToRgb(this.state.fg);
    const isErase = this.penErase || this.activeTool.id === "eraser";
    // PS 行为：在背景层上擦除 = 涂背景色
    if (isErase && this.state.activeLayer === 0) {
      const [br, bg, bb] = hexToRgb(this.state.bg);
      return {
        size: this.state.brushSize,
        hardness: this.state.brushHardness,
        opacity: this.state.brushOpacity,
        color: packColor(br, bg, bb),
        erase: false,
        pressureSize: this.state.brushPressureSize,
        pressureOpacity: this.state.brushPressureOpacity,
        pressureCurve: this.state.brushPressureCurve,
        tip: this.state.brushTip,
      };
    }
    return {
      size: this.state.brushSize,
      hardness: this.state.brushHardness,
      opacity: this.state.brushOpacity,
      color: packColor(r, g, b),
      erase: isErase,
      pressureSize: this.state.brushPressureSize,
      pressureOpacity: this.state.brushPressureOpacity,
      pressureCurve: this.state.brushPressureCurve,
      tip: this.state.brushTip,
    };
  }

  beginStroke(): void {
    this.engine.historyCancel();
    this.engine.historyBeginLayer(this.state.activeLayer);
  }

  previewStroke(
    pts: { x: number; y: number; pressure: number; tiltX?: number; tiltY?: number }[],
    first: boolean,
  ): void {
    // 蒙版编辑状态与图层实际蒙版不同步时（如撤销后）自动回退到普通画笔
    if (this.state.maskEditing && !this.engine.layerHasMask(this.state.activeLayer)) {
      this.state.maskEditing = false;
      this.refreshMaskStatus();
    }
    if (this.state.maskEditing) {
      if (first) {
        this.engine.maskBegin(this.state.activeLayer, pts, this.brushParams());
      } else {
        this.engine.maskAppend(pts);
      }
    } else if (first) {
      this.engine.brushBegin(this.state.activeLayer, pts, this.brushParams());
    } else {
      this.engine.brushAppend(pts);
    }
    this.requestRender();
  }

  endStroke(label?: string): void {
    if (this.state.maskEditing) {
      this.engine.maskEnd();
    } else {
      this.engine.brushEnd();
    }
    const lb = tl(label ?? (this.state.maskEditing ? "mask.edit" : "tool.brush"));
    const changed = this.engine.historyCommit(lb);
    if (changed) {
      this.dirty = true;
      this.markChanged();
      this.layerGen++;
      this.updateTitle();
    }
    this.refresh();
  }

  cancelStroke(): void {
    if (this.state.maskEditing) {
      this.engine.maskCancel();
    } else {
      this.engine.brushCancel();
    }
    this.engine.historyCancel();
    this.refresh();
  }

  engine_getLayerRgba(): Uint8Array {
    return this.engine.getLayerRgba(this.state.activeLayer);
  }

  engine_shiftLayer(snapshot: Uint8Array, dx: number, dy: number): void {
    this.engine.shiftLayerFrom(this.state.activeLayer, snapshot, dx, dy);
  }

  engine_setLayerRgba(bytes: Uint8Array): void {
    this.engine.setLayerRgba(this.state.activeLayer, bytes);
    this.requestRender();
  }

  engine_ensureCompSplit(): void {
    this.engine.ensureCompSplit(this.state.activeLayer);
  }

  engine_translateDelta(dx: number, dy: number): void {
    this.engine.translateDelta(this.state.activeLayer, dx, dy);
  }

  bucketFillAt(x: number, y: number, contiguous: boolean): void {
    const [r, g, b] = hexToRgb(this.state.fg);
    this.commitLayer(t("tool.bucket"), () =>
      this.engine.bucketFill(this.state.activeLayer, x, y, this.state.wandTolerance, contiguous, packColor(r, g, b)),
    );
  }

  gradientApply(a: Vec2, b: Vec2, radial: boolean): void {
    const [r0, g0, b0] = hexToRgb(this.state.fg);
    const [r1, g1, b1] = hexToRgb(this.state.bg);
    this.commitLayer(t("tool.gradient"), () =>
      this.engine.gradient(
        this.state.activeLayer,
        radial ? 1 : 0,
        a.x,
        a.y,
        b.x,
        b.y,
        packColor(r0, g0, b0),
        packColor(r1, g1, b1),
      ),
    );
  }

  cropTo(a: Vec2, b: Vec2): void {
    const x = Math.max(0, Math.floor(Math.min(a.x, b.x)));
    const y = Math.max(0, Math.floor(Math.min(a.y, b.y)));
    const x2 = Math.min(this.docW, Math.ceil(Math.max(a.x, b.x)));
    const y2 = Math.min(this.docH, Math.ceil(Math.max(a.y, b.y)));
    const w = x2 - x;
    const h = y2 - y;
    if (w < 1 || h < 1) return;
    this.commit(t("tool.crop"), () => {
      this.engine.crop(x, y, w, h);
      const s = this.engine.docSize();
      this.docW = s.w;
      this.docH = s.h;
      this.viewport.setDocSize(s.w, s.h);
      this.statusSize.textContent = `${s.w} × ${s.h}`;
    });
  }

  shapeKind(): 0 | 1 | 2 {
    return this.state.shapeKind;
  }

  shapeApply(kind: 0 | 1 | 2, a: Vec2, b: Vec2, fill: boolean): void {
    const [r, g, bb] = hexToRgb(this.state.fg);
    this.commitLayer(tl("tool.shape"), () =>
      this.engine.shape(
        this.state.activeLayer,
        kind,
        a.x,
        a.y,
        b.x,
        b.y,
        this.state.brushSize,
        this.state.brushHardness,
        this.state.brushOpacity,
        packColor(r, g, bb),
        !fill,
        packColor(r, g, bb),
        fill,
      ),
    );
  }

  applySelShape(kind: 0 | 1, a: Vec2, b: Vec2, mode: number): void {
    this.engine.selShape(kind, a.x, a.y, b.x, b.y, mode);
    this.refreshSelection();
  }

  applySelLasso(pts: Vec2[], mode: number): void {
    this.engine.selLasso(pts, mode);
    this.refreshSelection();
  }

  applySelWand(x: number, y: number, nonContiguous: boolean, sampleMerged: boolean, _mode: number): void {
    this.engine.selWand(this.state.activeLayer, x, y, this.state.wandTolerance, !nonContiguous, sampleMerged);
    this.refreshSelection();
  }

  sampleColorAt(x: number, y: number): [number, number, number] | null {
    const xi = Math.floor(x);
    const yi = Math.floor(y);
    if (xi < 0 || yi < 0 || xi >= this.compositeW || yi >= this.compositeH) return null;
    const i = (yi * this.compositeW + xi) * 4;
    return [this.compositeBuf[i], this.compositeBuf[i + 1], this.compositeBuf[i + 2]];
  }

  selModeFromEvent(e: PointerEvent | KeyboardEvent): number {
    if (e.shiftKey && e.altKey) return 3;
    if (e.altKey) return 2;
    if (e.shiftKey) return 1;
    return 0;
  }

  // ================= 工具 =================

  setTool(id: string): void {
    const tool = this.tools.get(id);
    if (!tool || tool === this.activeTool) return;
    this.activeTool.onDeactivate();
    this.activeTool = tool;
    this.activeTool.onActivate();
    this.overlayCanvas.style.cursor = tool.cursor;
    this.statusTool.textContent = tl(`tool.${id}`);
    this.toolrail.querySelectorAll(".tool-btn").forEach((b) => {
      const el = b as HTMLElement;
      el.classList.toggle("active", el.textContent === (TOOL_GLYPHS[id] ?? "?") && el.title === t(`tool.${id}`));
    });
  }

  // ================= 文本 =================

  private rasterizeText(
    text: string,
    fontFamily: string,
    fontSize: number,
    colorHex: string,
  ): { data: Uint8Array; w: number; h: number } {
    const c = document.createElement("canvas");
    const ctx = c.getContext("2d")!;
    const font = `${fontSize}px ${fontFamily}`;
    ctx.font = font;
    const m = ctx.measureText(text);
    const pad = 3;
    const w = Math.max(4, Math.ceil(m.width) + pad * 2 + 2);
    const h = Math.max(4, Math.ceil(fontSize * 1.5) + 2);
    c.width = w;
    c.height = h;
    ctx.font = font;
    ctx.textBaseline = "top";
    ctx.fillStyle = colorHex;
    ctx.fillText(text, pad, pad);
    return { data: new Uint8Array(ctx.getImageData(0, 0, w, h).data.buffer), w, h };
  }

  private makeDocBuffer(x: number, y: number, src: Uint8Array, w: number, h: number): Uint8Array {
    const buf = new Uint8Array(this.docW * this.docH * 4);
    const x0 = Math.max(0, Math.round(x));
    const y0 = Math.max(0, Math.round(y));
    const cw = Math.max(0, Math.min(w, this.docW - x0));
    const ch = Math.max(0, Math.min(h, this.docH - y0));
    for (let j = 0; j < ch; j++) {
      for (let i = 0; i < cw; i++) {
        const si = (j * w + i) * 4;
        const di = ((y0 + j) * this.docW + (x0 + i)) * 4;
        buf[di] = src[si];
        buf[di + 1] = src[si + 1];
        buf[di + 2] = src[si + 2];
        buf[di + 3] = src[si + 3];
      }
    }
    return buf;
  }

  openTextEditor(x: number, y: number, editExisting = false): void {
    const eng = this.engine;
    const existing =
      editExisting && eng.layerIsText(this.state.activeLayer)
        ? eng.layerTextMeta(this.state.activeLayer)
        : null;
    const editingIdx = existing ? this.state.activeLayer : null;

    const sp = this.viewport.docToScreen(x, y);
    // 先关闭已有的文本编辑器（避免叠加）
    this.textEditorEl?.remove();
    this.textEditorEl = null;

    const ed = document.createElement("div");
    ed.className = "text-editor";

    const ta = document.createElement("textarea");
    ta.rows = 1;
    ta.placeholder = t("text.placeholder");
    if (existing) ta.value = existing.text;

    const sizeInput = document.createElement("input");
    sizeInput.type = "number";
    sizeInput.min = "6";
    sizeInput.max = "512";
    sizeInput.value = String(existing?.fontSize ?? 32);
    sizeInput.title = t("text.edit");

    const colorInput = document.createElement("input");
    colorInput.type = "color";
    colorInput.value = existing?.color ?? this.state.fg;

    const fontInput = document.createElement("input");
    fontInput.type = "text";
    fontInput.value = existing?.fontFamily ?? "Microsoft YaHei, sans-serif";
    fontInput.title = t("text.font");

    const ok = document.createElement("button");
    ok.textContent = t("dialog.ok");
    ok.className = "primary";
    const cancel = document.createElement("button");
    cancel.textContent = t("dialog.cancel");

    ed.append(ta, sizeInput, colorInput, fontInput, ok, cancel);
    ed.style.left = Math.max(4, sp.x) + "px";
    ed.style.top = Math.max(4, sp.y) + "px";
    this.canvasWrap.appendChild(ed);
    this.textEditorEl = ed;
    this.editingTextLayer = editingIdx;

    const cleanup = () => {
      ed.remove();
      if (this.textEditorEl === ed) this.textEditorEl = null;
      this.editingTextLayer = null;
    };

    const commitText = () => {
      const text = ta.value;
      const fontSize = Math.max(6, Number(sizeInput.value) || 32);
      const color = colorInput.value;
      const family = fontInput.value.trim() || "Microsoft YaHei, sans-serif";
      const editing = this.editingTextLayer;
      if (text.trim()) {
        const r = this.rasterizeText(text, family, fontSize, color);
        const meta: TextMetaJS = {
          kind: "text",
          text,
          fontFamily: family,
          fontSize,
          color,
          x: editing !== null && existing ? existing.x : x,
          y: editing !== null && existing ? existing.y : y,
        };
        this.commit(t("tool.text"), () => {
          if (editing !== null) {
            eng.updateTextLayer(editing, {
              ...meta,
              pixels: this.makeDocBuffer(meta.x, meta.y, r.data, r.w, r.h),
              w: this.docW,
              h: this.docH,
            });
          } else {
            const idx = eng.addTextLayer({
              ...meta,
              pixels: this.makeDocBuffer(meta.x, meta.y, r.data, r.w, r.h),
              w: this.docW,
              h: this.docH,
            });
            if (idx !== FAIL) this.state.activeLayer = idx;
          }
        });
      }
      cleanup();
    };

    ok.addEventListener("click", commitText);
    cancel.addEventListener("click", cleanup);
    ta.addEventListener("keydown", (e) => {
      e.stopPropagation();
      if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) commitText();
      if (e.key === "Escape") cleanup();
    });
    ta.focus();
  }

  /** 带缓存的图层缩略图（文档版本号失效） */
  getLayerThumbnail(idx: number): { w: number; h: number; data: Uint8Array } {
    const key = `${this.layerGen}:${idx}`;
    const hit = this.thumbCache.get(key);
    if (hit) return hit;
    const t = this.engine.layerThumbnail(idx, 88);
    if (this.thumbCache.size > 800) this.thumbCache.clear();
    this.thumbCache.set(key, t);
    return t;
  }

  // ================= 蒙版 =================

  refreshMaskStatus(): void {
    if (this.state.maskEditing) {
      this.statusMask.textContent = "▦ " + t("mask.editing");
      this.statusMask.classList.add("on");
    } else {
      this.statusMask.textContent = "";
      this.statusMask.classList.remove("on");
    }
  }

  toggleMaskAction(): void {
    const idx = this.state.activeLayer;
    if (this.engine.layerHasMask(idx)) {
      this.state.maskEditing = !this.state.maskEditing;
    } else {
      this.commitLayer(t("mask.add"), () => this.engine.layerAddMask(idx));
      this.state.maskEditing = true;
    }
    this.refreshMaskStatus();
    this.refreshLayers();
  }

  removeMaskAction(): void {
    const idx = this.state.activeLayer;
    if (!this.engine.layerHasMask(idx)) return;
    this.state.maskEditing = false;
    this.commitLayer(t("mask.remove"), () => this.engine.layerRemoveMask(idx));
    this.refreshMaskStatus();
  }

  applyMaskAction(): void {
    const idx = this.state.activeLayer;
    if (!this.engine.layerHasMask(idx)) return;
    this.state.maskEditing = false;
    this.commitLayer(t("mask.apply"), () => this.engine.layerApplyMask(idx));
    this.refreshMaskStatus();
  }

  setActiveLayer(i: number): void {
    this.state.activeLayer = i;
    if (this.state.maskEditing && !this.engine.layerHasMask(i)) {
      this.state.maskEditing = false;
      this.refreshMaskStatus();
    }
    this.refreshLayers();
  }

  commitMoveLayer(from: number, to: number): void {
    if (from === to) return;
    this.commit(t("layers.move"), () => {
      if (!this.engine.moveLayer(from, to)) return;
      const a = this.state.activeLayer;
      if (a === from) {
        this.state.activeLayer = to;
      } else if (from < a && a <= to) {
        this.state.activeLayer = a - 1;
      } else if (to <= a && a < from) {
        this.state.activeLayer = a + 1;
      }
    });
  }

  // ================= 最近文件 / 自动保存 =================

  private async readAppSettings(): Promise<Record<string, unknown>> {
    try {
      if (isTauri()) {
        const { invoke } = await import("@tauri-apps/api/core");
        const json = (await invoke("settings_get")) as string;
        return JSON.parse(json || "{}") as Record<string, unknown>;
      }
      return JSON.parse(localStorage.getItem("mengaying.settings") || "{}") as Record<string, unknown>;
    } catch {
      return {};
    }
  }

  private async writeAppSettings(s: Record<string, unknown>): Promise<void> {
    const json = JSON.stringify(s);
    if (isTauri()) {
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke("settings_set", { json });
    } else {
      localStorage.setItem("mengaying.settings", json);
    }
  }

  private async loadRecent(): Promise<void> {
    const s = await this.readAppSettings();
    const recent = Array.isArray(s.recent) ? (s.recent as string[]) : [];
    this.state.recentPaths = recent;
    this.buildMenuBar();
  }

  // ================= 主题 =================

  private async loadTheme(): Promise<void> {
    const s = await this.readAppSettings();
    const th = s.theme as Partial<ThemeDef> | undefined;
    if (th && th.accentA && th.accentB && th.bg) {
      this.state.theme = { accentA: th.accentA, accentB: th.accentB, bg: th.bg };
    }
    applyTheme(this.state.theme);
    this.themePanel?.render();
  }

  saveTheme(def: ThemeDef): void {
    this.state.theme = { ...def };
    applyTheme(def);
    this.themePanel?.render();
    void (async () => {
      const s = await this.readAppSettings();
      s.theme = { accentA: def.accentA, accentB: def.accentB, bg: def.bg };
      await this.writeAppSettings(s);
    })();
  }

  resetTheme(): void {
    this.saveTheme({ ...DEFAULT_THEME });
  }

  // ================= 快捷键 =================

  private async loadShortcuts(): Promise<void> {
    const s = await this.readAppSettings();
    if (s.shortcuts && typeof s.shortcuts === "object") {
      const map = s.shortcuts as Record<string, Binding>;
      for (const [id, b] of Object.entries(map)) {
        if (b && typeof b.key === "string") {
          this.state.shortcuts[id] = {
            ctrl: Boolean(b.ctrl),
            alt: Boolean(b.alt),
            shift: Boolean(b.shift),
            key: b.key,
          };
        }
      }
    }
  }

  private async saveShortcuts(): Promise<void> {
    const s = await this.readAppSettings();
    s.shortcuts = this.state.shortcuts;
    await this.writeAppSettings(s);
  }

  /** 自定义快捷键对话框 */
  showShortcutSettings(): void {
    const mask = document.createElement("div");
    mask.className = "modal-mask";
    const box = document.createElement("div");
    box.className = "modal help-modal";
    const h = document.createElement("h3");
    h.className = "modal-title";
    h.textContent = t("help.customShortcuts");
    const grid = document.createElement("div");
    grid.className = "help-grid sc-grid";
    let capturing: string | null = null;

    const renderRows = () => {
      grid.innerHTML = "";
      for (const act of SHORTCUT_ACTIONS) {
        const lab = document.createElement("span");
        lab.textContent = tl(act.labelKey);
        const btn = document.createElement("button");
        btn.className = "sc-key";
        const cur = this.state.shortcuts[act.id] ?? act.default;
        btn.textContent = capturing === act.id ? t("sc.pressKey") : formatBinding(cur);
        btn.classList.toggle("capturing", capturing === act.id);
        if (capturing === act.id) {
          // 已进入捕捉模式
        } else {
          btn.addEventListener("click", () => {
            capturing = act.id;
            renderRows();
          });
        }
        grid.append(lab, btn);
      }
    };
    renderRows();

    const onKey = (e: KeyboardEvent) => {
      if (!capturing) return;
      const key = e.key.toLowerCase();
      if (key === "escape") {
        capturing = null;
        renderRows();
        return;
      }
      if (key === "control" || key === "shift" || key === "alt" || key === "meta") return;
      e.preventDefault();
      e.stopPropagation();
      const b: Binding = {
        ctrl: e.ctrlKey || e.metaKey,
        alt: e.altKey,
        shift: e.shiftKey,
        key,
      };
      // 冲突检测
      for (const other of SHORTCUT_ACTIONS) {
        if (other.id === capturing) continue;
        const ob = this.state.shortcuts[other.id] ?? other.default;
        if (bindingEquals(ob, b)) {
          this.toast(t("sc.conflict", { x: tl(other.labelKey) }));
          delete this.state.shortcuts[other.id];
        }
      }
      this.state.shortcuts[capturing] = b;
      void this.saveShortcuts();
      capturing = null;
      renderRows();
    };

    const close = () => {
      mask.remove();
      document.removeEventListener("keydown", onKey);
      document.removeEventListener("mousedown", onDown);
    };
    const onDown = (e: MouseEvent) => {
      if (e.target === mask) close();
    };

    const btns = document.createElement("div");
    btns.className = "modal-buttons";
    const reset = document.createElement("button");
    reset.textContent = t("sc.reset");
    reset.addEventListener("click", () => {
      this.state.shortcuts = {};
      void this.saveShortcuts();
      renderRows();
    });
    const done = document.createElement("button");
    done.className = "primary";
    done.textContent = t("dialog.ok");
    done.addEventListener("click", close);
    btns.append(reset, done);

    box.append(h, grid, btns);
    mask.appendChild(box);
    mask.addEventListener("mousedown", onDown);
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey);
    document.body.appendChild(mask);
  }

  private async pushRecent(path: string): Promise<void> {
    if (!path || path.startsWith("browser:")) return;
    const list = [path, ...this.state.recentPaths.filter((p) => p !== path)].slice(0, 10);
    this.state.recentPaths = list;
    const s = await this.readAppSettings();
    s.recent = list;
    await this.writeAppSettings(s);
    this.buildMenuBar();
  }

  async openPathAction(path: string): Promise<void> {
    try {
      if (!isTauri()) return;
      const { invoke } = await import("@tauri-apps/api/core");
      const b64 = (await invoke("read_file_bytes", { path })) as string;
      const bytes = b64ToBytes(b64);
      if (path.toLowerCase().endsWith(".mya")) {
        if (!this.engine.loadProject(bytes)) {
          this.toast(t("msg.failed", { err: "MYA" }));
          return;
        }
        this.state.projectPath = path;
        this.syncDocAfterLoad();
      } else {
        const ne = createEngineFromImage(this.ex, bytes);
        if (!ne) {
          this.toast(t("msg.unsupported"));
          return;
        }
        this.swapEngine(ne);
      }
      void this.pushRecent(path);
      this.toast(t("msg.opened", { path }));
    } catch (err) {
      this.toast(t("msg.failed", { err: String(err) }));
    }
  }

  private syncDocAfterLoad(): void {
    const { w, h } = this.engine.docSize();
    this.docW = w;
    this.docH = h;
    this.viewport.setDocSize(w, h);
    this.overlay.clearSelection();
    this.state.activeLayer = Math.max(0, this.engine.layerCount() - 1);
    this.state.maskEditing = false;
    this.refreshMaskStatus();
    this.layerGen++;
    this.viewport.fit();
    this.refresh();
    this.updateTitle();
    this.statusSize.textContent = `${w} × ${h}`;
  }

  private startAutosave(): void {
    window.clearInterval(this.autosaveTimer);
    this.autosaveTimer = window.setInterval(() => void this.autosave(), 30000);
  }

  private lastChangeTs = 0;
  private lastAutoTs = 0;
  private markChanged(): void {
    this.lastChangeTs = Date.now();
  }

  private async autosavePath(): Promise<string> {
    if (!this.dataDir) {
      try {
        const { invoke } = await import("@tauri-apps/api/core");
        this.dataDir = (await invoke("get_data_dir")) as string;
      } catch {
        this.dataDir = "F:\\MENGAYINGData";
      }
    }
    return this.dataDir + "\\autosave.mya";
  }

  private async autosave(): Promise<void> {
    if (!isTauri() || !this.dirty) return;
    const now = Date.now();
    // 停笔至少 20 秒且距上次保存至少 90 秒才保存（避免作画中途卡顿）
    if (now - this.lastChangeTs < 20000 || now - this.lastAutoTs < 90000) return;
    this.lastAutoTs = now;
    try {
      const bytes = this.engine.projectBytes();
      const { invoke } = await import("@tauri-apps/api/core");
      try {
        // 二进制直传（无 base64 阻塞）；失败回退 base64
        await invoke("write_file_raw", { path: await this.autosavePath(), data: bytes });
      } catch {
        await invoke("write_file_bytes", {
          path: await this.autosavePath(),
          dataBase64: bytesToB64(bytes),
        });
      }
    } catch {
      // 静默
    }
  }

  private async restoreAutosavePrompt(): Promise<void> {
    if (!isTauri()) return;
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      const path = await this.autosavePath();
      const exists = (await invoke("file_exists", { path })) as boolean;
      if (!exists) return;
      confirm(t("autosave.title"), t("autosave.found"), () => void this.restoreAutosave());
    } catch {
      // 静默
    }
  }

  private async restoreAutosave(): Promise<void> {
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      const b64 = (await invoke("read_file_bytes", { path: await this.autosavePath() })) as string;
      if (this.engine.loadProject(b64ToBytes(b64))) {
        this.syncDocAfterLoad();
        this.toast(t("autosave.restored"));
      }
    } catch {
      // 静默
    }
  }

  // ================= 图层动作 =================

  addLayerAction(): void {
    this.commit(t("layers.add"), () => {
      const idx = this.engine.addLayer();
      this.state.activeLayer = idx;
    });
  }

  duplicateLayerAction(): void {
    this.commit(t("layers.duplicate"), () => {
      const idx = this.engine.duplicateLayer(this.state.activeLayer);
      if (idx !== FAIL) this.state.activeLayer = idx;
    });
  }

  deleteLayerAction(): void {
    this.commit(t("layers.delete"), () => {
      if (this.engine.deleteLayer(this.state.activeLayer)) {
        this.state.activeLayer = Math.max(0, Math.min(this.state.activeLayer, this.engine.layerCount() - 1));
      }
    });
  }

  moveLayerAction(dir: 1 | -1): void {
    const i = this.state.activeLayer;
    const to = i + dir;
    if (to < 0 || to >= this.engine.layerCount()) return;
    this.commit(t(dir === 1 ? "layers.up" : "layers.down"), () => {
      if (this.engine.moveLayer(i, to)) this.state.activeLayer = to;
    });
  }

  mergeDownAction(): void {
    const i = this.state.activeLayer;
    if (i <= 0) return;
    this.commit(t("layers.mergeDown"), () => {
      if (this.engine.mergeDown(i)) this.state.activeLayer = i - 1;
    });
  }

  flattenAction(): void {
    this.commit(t("layers.flatten"), () => {
      this.engine.flatten();
      this.state.activeLayer = 0;
    });
  }

  // ================= 菜单 =================

  private buildMenus(): MenuDef[] {
    return [
      {
        id: "file",
        label: t("menu.file"),
        entries: [
          { key: "new", label: t("file.new"), shortcut: "Ctrl+N", action: () => this.newDocumentDialog() },
          { key: "open", label: t("file.open"), shortcut: "Ctrl+O", action: () => void this.openImageAction() },
          { key: "openProject", label: t("file.openProject"), action: () => void this.openProjectAction() },
          ...this.buildRecentEntries(),
          "sep",
          { key: "save", label: t("file.saveProject"), shortcut: "Ctrl+S", action: () => void this.saveProjectAction(false) },
          { key: "saveAs", label: t("file.saveProjectAs"), shortcut: "Ctrl+Shift+S", action: () => void this.saveProjectAction(true) },
          "sep",
          { key: "import", label: t("file.import"), action: () => void this.importImageAction() },
          { key: "exportPng", label: t("file.exportPng"), shortcut: "Ctrl+E", action: () => void this.exportAction("png") },
          { key: "exportJpg", label: t("file.exportJpg"), action: () => void this.exportAction("jpg") },
        ],
      },
      {
        id: "edit",
        label: t("menu.edit"),
        entries: [
          { key: "undo", label: t("edit.undo"), shortcut: "Ctrl+Z", action: () => this.undo() },
          { key: "redo", label: t("edit.redo"), shortcut: "Ctrl+Y", action: () => this.redo() },
          "sep",
          { key: "cut", label: t("edit.cut"), shortcut: "Ctrl+X", action: () => void this.cutAction() },
          { key: "copy", label: t("edit.copy"), shortcut: "Ctrl+C", action: () => void this.copyAction() },
          { key: "paste", label: t("edit.paste"), shortcut: "Ctrl+V", action: () => void this.pasteAction() },
          "sep",
          { key: "freeTransform", label: t("edit.freeTransform"), shortcut: "Ctrl+T", action: () => this.startTransform() },
          "sep",
          { key: "clearSel", label: t("edit.clearSel"), shortcut: "Del", action: () => this.clearSelectionContent() },
          { key: "fillSel", label: t("edit.fillSel"), action: () => this.fillSelectionDialog() },
        ],
      },
      {
        id: "image",
        label: t("menu.image"),
        entries: [
          { key: "bc", label: t("image.bc"), action: () => this.bcDialog() },
          { key: "hsl", label: t("image.hsl"), action: () => this.hslDialog() },
          { key: "levels", label: t("image.levels"), action: () => this.levelsDialog() },
          { key: "curves", label: t("image.curves"), action: () => this.curvesDialog() },
          "sep",
          { key: "blur", label: t("image.blur"), action: () => this.blurDialog() },
          { key: "sharpen", label: t("image.sharpen"), action: () => this.sharpenDialog() },
          "sep",
          { key: "invert", label: t("image.invert"), action: () => this.invertAction() },
          { key: "desaturate", label: t("image.desaturate"), action: () => this.desaturateAction() },
          { key: "threshold", label: t("image.threshold"), action: () => this.thresholdDialog() },
          { key: "posterize", label: t("image.posterize"), action: () => this.posterizeDialog() },
          "sep",
          { key: "canvasSize", label: t("image.canvasSize"), action: () => this.canvasSizeDialog() },
        ],
      },
      {
        id: "select",
        label: t("menu.select"),
        entries: [
          { key: "all", label: t("select.all"), shortcut: "Ctrl+A", action: () => this.selectAll() },
          { key: "none", label: t("select.none"), shortcut: "Ctrl+D", action: () => this.selectNone() },
          { key: "invert", label: t("select.invert"), shortcut: "Ctrl+Shift+I", action: () => this.selectInvert() },
          "sep",
          { key: "feather", label: t("select.feather"), action: () => this.featherDialog() },
        ],
      },
      {
        id: "view",
        label: t("menu.view"),
        entries: [
          { key: "in", label: t("view.zoomIn"), shortcut: "+", action: () => this.zoomCenter(1.25) },
          { key: "out", label: t("view.zoomOut"), shortcut: "-", action: () => this.zoomCenter(0.8) },
          { key: "actual", label: t("view.actual"), action: () => this.zoomActual() },
          { key: "fit", label: t("view.fit"), shortcut: "Ctrl+0", action: () => this.viewport.fit() },
          "sep",
          {
            key: "pnl-nav",
            label: t("nav.title"),
            checked: this.state.panels.includes("nav"),
            action: () => this.togglePanel("nav"),
          },
          {
            key: "pnl-theme",
            label: t("theme.title"),
            checked: this.state.panels.includes("theme"),
            action: () => this.togglePanel("theme"),
          },
          {
            key: "pnl-color",
            label: t("panel.color"),
            checked: this.state.panels.includes("color"),
            action: () => this.togglePanel("color"),
          },
          {
            key: "pnl-brush",
            label: t("panel.brush"),
            checked: this.state.panels.includes("brush"),
            action: () => this.togglePanel("brush"),
          },
          {
            key: "pnl-layers",
            label: t("panel.layers"),
            checked: this.state.panels.includes("layers"),
            action: () => this.togglePanel("layers"),
          },
          {
            key: "pnl-history",
            label: t("panel.history"),
            checked: this.state.panels.includes("history"),
            action: () => this.togglePanel("history"),
          },
          {
            key: "pnl-api",
            label: t("panel.api"),
            checked: this.state.panels.includes("api"),
            action: () => this.togglePanel("api"),
          },
        ],
      },
      {
        id: "language",
        label: t("menu.language"),
        entries: [
          { key: "zh", label: t("lang.zh"), action: () => this.setLanguage("zh") },
          { key: "en", label: t("lang.en"), action: () => this.setLanguage("en") },
        ],
      },
      {
        id: "help",
        label: t("menu.help"),
        entries: [
          { key: "shortcuts", label: t("help.shortcuts"), shortcut: "F1", action: () => this.showShortcutHelp() },
          { key: "customShortcuts", label: t("help.customShortcuts"), action: () => this.showShortcutSettings() },
          "sep",
          { key: "about", label: t("help.about"), action: () => this.about() },
        ],
      },
    ];
  }

  setLanguage(l: Lang): void {
    setLang(l);
    this.buildChrome();
    this.refreshPanels();
  }

  about(): void {
    confirm(t("help.about"), t("about.text"), () => {});
  }

  // ================= 历史 =================

  undo(): void {
    this.engine.historyCancel();
    if (this.engine.historyUndo()) {
      this.layerGen++;
      this.dirty = true;
      this.markChanged();
      this.updateTitle();
      this.ensureMaskState();
      this.refresh();
    }
  }

  redo(): void {
    this.engine.historyCancel();
    if (this.engine.historyRedo()) {
      this.layerGen++;
      this.dirty = true;
      this.markChanged();
      this.updateTitle();
      this.ensureMaskState();
      this.refresh();
    }
  }

  private ensureMaskState(): void {
    if (this.state.maskEditing && !this.engine.layerHasMask(this.state.activeLayer)) {
      this.state.maskEditing = false;
      this.refreshMaskStatus();
    }
  }

  // ================= 自由变换 =================

  startTransform(): void {
    if (this.transformState || this.engine.layerCount() === 0) return;
    this.transformState = {
      tx: 0,
      ty: 0,
      sx: 1,
      sy: 1,
      rot: 0,
      box: { x: 0, y: 0, w: this.docW, h: this.docH },
      center: { x: this.docW / 2, y: this.docH / 2 },
    };
    this.transformMode = null;
    // 像素幽灵预览
    try {
      const px = this.engine.getLayerRgba(this.state.activeLayer);
      const c = document.createElement("canvas");
      c.width = this.docW;
      c.height = this.docH;
      const ictx = c.getContext("2d")!;
      ictx.putImageData(new ImageData(new Uint8ClampedArray(px), this.docW, this.docH), 0, 0);
      this.transformGhost = c;
    } catch {
      this.transformGhost = null;
    }
    this.toast(t("transform.hint"));
  }

  private transformBox(): { cx: number; cy: number; w: number; h: number; rot: number } {
    const s = this.transformState!;
    const c = s.center;
    const cx = c.x + s.tx;
    const cy = c.y + s.ty;
    return { cx, cy, w: s.box.w * s.sx, h: s.box.h * s.sy, rot: s.rot };
  }

  /** 变换后的 4 个角（文档坐标） */
  private transformCorners(): { p: Vec2[]; c: { x: number; y: number } } {
    const { cx, cy, w, h, rot } = this.transformBox();
    const cos = Math.cos(rot);
    const sin = Math.sin(rot);
    const hw = w / 2;
    const hh = h / 2;
    const p = [
      { x: -hw, y: -hh },
      { x: hw, y: -hh },
      { x: hw, y: hh },
      { x: -hw, y: hh },
    ].map((v) => ({ x: cx + v.x * cos - v.y * sin, y: cy + v.x * sin + v.y * cos }));
    return { p, c: { x: cx, y: cy } };
  }

  private handleTransformDown(doc: Vec2, e: PointerEvent): void {
    const s = this.transformState!;
    const { p, c } = this.transformCorners();
    const R = 10 / this.viewport.scale;
    // 角手柄 → 缩放
    for (let i = 0; i < 4; i++) {
      if (Math.hypot(doc.x - p[i].x, doc.y - p[i].y) <= R) {
        this.transformMode = "scale";
        this.transformCorner = p[i];
        this.transformLast = doc;
        this.transformStartDist = Math.hypot(doc.x - c.x, doc.y - c.y);
        this.transformStartAngle = Math.atan2(doc.y - c.y, doc.x - c.x);
        return;
      }
    }
    // 边中点手柄 → 旋转
    const edges = [
      { x: (p[0].x + p[1].x) / 2, y: (p[0].y + p[1].y) / 2 },
      { x: (p[1].x + p[2].x) / 2, y: (p[1].y + p[2].y) / 2 },
      { x: (p[2].x + p[3].x) / 2, y: (p[2].y + p[3].y) / 2 },
      { x: (p[3].x + p[0].x) / 2, y: (p[3].y + p[0].y) / 2 },
    ];
    for (const m of edges) {
      if (Math.hypot(doc.x - m.x, doc.y - m.y) <= R) {
        this.transformMode = "rotate";
        this.transformLast = doc;
        this.transformStartAngle = Math.atan2(doc.y - c.y, doc.x - c.x) - s.rot;
        return;
      }
    }
    // 内部 → 平移
    this.transformMode = "move";
    this.transformLast = doc;
    void e;
  }

  private handleTransformMove(doc: Vec2, shift: boolean): void {
    const s = this.transformState!;
    if (!this.transformMode) return;
    if (this.transformMode === "move") {
      s.tx += doc.x - this.transformLast.x;
      s.ty += doc.y - this.transformLast.y;
      this.transformLast = doc;
    } else if (this.transformMode === "scale") {
      const c = { x: s.center.x + s.tx, y: s.center.y + s.ty };
      const ox = Math.abs(doc.x - c.x);
      const oy = Math.abs(doc.y - c.y);
      if (ox < 1e-3 && oy < 1e-3) return;
      if (shift) {
        // Shift：按距离比锁定等比
        const d = Math.hypot(ox, oy);
        const k = d / Math.max(1e-3, this.transformStartDist);
        const ns = Math.min(100, Math.max(0.01, s.sx * k));
        s.sx = ns;
        s.sy = ns;
      } else {
        // 自由：按轴分解非等比缩放
        const hw = Math.max(1e-3, s.box.w / 2);
        const hh = Math.max(1e-3, s.box.h / 2);
        s.sx = Math.min(100, Math.max(0.01, ox / hw));
        s.sy = Math.min(100, Math.max(0.01, oy / hh));
      }
    } else if (this.transformMode === "rotate") {
      const c = { x: s.center.x + s.tx, y: s.center.y + s.ty };
      const ang = Math.atan2(doc.y - c.y, doc.x - c.x) - this.transformStartAngle;
      s.rot = shift ? Math.round(ang / (Math.PI / 12)) * (Math.PI / 12) : ang;
    }
  }

  private handleTransformUp(): void {
    this.transformMode = null;
  }

  private commitTransform(): void {
    const s = this.transformState!;
    const selActive = this.engine.selActive();
    this.commitLayer(t("edit.freeTransform"), () => {
      if (selActive) {
        this.engine.transformSelection(
          this.state.activeLayer,
          s.center.x,
          s.center.y,
          s.sx,
          s.sy,
          s.rot,
          s.tx,
          s.ty,
        );
      } else {
        this.engine.transformLayer(
          this.state.activeLayer,
          s.center.x,
          s.center.y,
          s.sx,
          s.sy,
          s.rot,
          s.tx,
          s.ty,
        );
      }
    });
    this.transformState = null;
    this.transformMode = null;
    this.transformGhost = null;
  }

  private cancelTransform(): void {
    this.transformState = null;
    this.transformMode = null;
    this.transformGhost = null;
  }

  private drawTransformPreview(g: CanvasRenderingContext2D): void {
    const { p, c } = this.transformCorners();
    const vp = this.viewport;
    const sp = p.map((v) => vp.docToScreen(v.x, v.y));
    const sc = vp.docToScreen(c.x, c.y);
    // 像素幽灵：当前图层内容按变换参数实时预览
    if (this.transformGhost) {
      const s = this.transformState!;
      const { w, h, rot } = this.transformBox();
      g.save();
      g.globalAlpha = 0.55;
      g.translate(sc.x, sc.y);
      g.rotate(rot);
      g.scale((w * vp.scale) / this.transformGhost.width, (h * vp.scale) / this.transformGhost.height);
      g.drawImage(
        this.transformGhost,
        -this.transformGhost.width / 2,
        -this.transformGhost.height / 2,
      );
      g.restore();
      void s;
    }
    g.strokeStyle = "#3b82f6";
    g.lineWidth = 1.5;
    g.beginPath();
    g.moveTo(sp[0].x, sp[0].y);
    for (let i = 1; i < 4; i++) g.lineTo(sp[i].x, sp[i].y);
    g.closePath();
    g.stroke();
    // 手柄
    const handle = (x: number, y: number) => {
      g.fillStyle = "#ffffff";
      g.strokeStyle = "#3b82f6";
      g.lineWidth = 1;
      g.beginPath();
      g.rect(x - 4, y - 4, 8, 8);
      g.fill();
      g.stroke();
    };
    for (const v of sp) handle(v.x, v.y);
    const edges = [
      { x: (sp[0].x + sp[1].x) / 2, y: (sp[0].y + sp[1].y) / 2 },
      { x: (sp[1].x + sp[2].x) / 2, y: (sp[1].y + sp[2].y) / 2 },
      { x: (sp[2].x + sp[3].x) / 2, y: (sp[2].y + sp[3].y) / 2 },
      { x: (sp[3].x + sp[0].x) / 2, y: (sp[3].y + sp[0].y) / 2 },
    ];
    for (const m of edges) {
      g.beginPath();
      g.arc(m.x, m.y, 3, 0, Math.PI * 2);
      g.fillStyle = "#ffffff";
      g.fill();
      g.strokeStyle = "#3b82f6";
      g.stroke();
    }
    g.beginPath();
    g.arc(sc.x, sc.y, 3, 0, Math.PI * 2);
    g.fillStyle = "#3b82f6";
    g.fill();
  }

  // ================= 剪贴板 =================

  async copyAction(): Promise<void> {
    this.engine.clipCopy(this.state.activeLayer);
    if (isTauri()) {
      try {
        // 复制当前图层内容（非整幅合并图）
        const png = this.engine.encodePng(this.state.activeLayer);
        if (png.length) await clipboardWriteImage(png);
      } catch {
        // 系统剪贴板失败时内部剪贴板仍可用
      }
    }
    this.toast(t("clip.copied"));
  }

  async cutAction(): Promise<void> {
    await this.copyAction();
    if (this.engine.selActive()) {
      this.commit(t("edit.cut"), () => this.engine.selClear(this.state.activeLayer));
    } else {
      this.commit(t("edit.cut"), () => this.engine.clearLayer(this.state.activeLayer));
    }
  }

  async pasteAction(): Promise<void> {
    // 优先系统剪贴板（居中放置）
    const img = await clipboardReadImage();
    if (img && img.w > 0 && img.h > 0) {
      const px = Math.round((this.docW - img.w) / 2);
      const py = Math.round((this.docH - img.h) / 2);
      const buf = this.makeDocBuffer(px, py, img.rgba, img.w, img.h);
      this.commit(t("edit.paste"), () => {
        const idx = this.engine.addLayer(t("edit.paste"));
        this.engine.setLayerRgba(idx, buf);
        this.state.activeLayer = idx;
      });
      return;
    }
    // 回退到内部剪贴板
    if (this.engine.clipHas()) {
      this.commit(t("edit.paste"), () => {
        const idx = this.engine.clipPaste(t("edit.paste"));
        if (idx !== FAIL) this.state.activeLayer = idx;
      });
      return;
    }
    this.toast(t("clip.empty"));
  }

  selectAll(): void {
    this.engine.selSetAll();
    this.refreshSelection();
  }

  selectNone(): void {
    this.engine.selSetNone();
    this.refreshSelection();
  }

  selectInvert(): void {
    this.engine.selInvert();
    this.refreshSelection();
  }

  featherDialog(): void {
    if (!this.engine.selActive()) return;
    showModal({
      title: t("select.feather"),
      fields: [{ key: "r", label: t("dialog.featherRadius"), type: "number", value: 5, min: 0.5, max: 50, step: 0.5 }],
      onSubmit: (v) => {
        this.engine.selFeather(Number(v.r));
        this.refreshSelection();
      },
    });
  }

  showShortcutHelp(): void {
    const mask = document.createElement("div");
    mask.className = "modal-mask";
    const box = document.createElement("div");
    box.className = "modal help-modal";
    const h = document.createElement("h3");
    h.className = "modal-title";
    h.textContent = t("help.shortcuts");
    const grid = document.createElement("div");
    grid.className = "help-grid";
    for (const act of SHORTCUT_ACTIONS) {
      const lab = document.createElement("span");
      lab.textContent = tl(act.labelKey);
      const k = document.createElement("span");
      k.className = "help-key";
      k.textContent = formatBinding(this.state.shortcuts[act.id] ?? act.default);
      grid.append(lab, k);
    }
    const hint = document.createElement("p");
    hint.className = "modal-text";
    hint.textContent = t("sc.hint");
    box.append(h, grid, hint);
    mask.appendChild(box);
    const close = () => mask.remove();
    mask.addEventListener("mousedown", (e) => {
      if (e.target === mask) close();
    });
    document.body.appendChild(mask);
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" || e.key === "F1") {
        close();
        document.removeEventListener("keydown", onKey);
      }
    };
    document.addEventListener("keydown", onKey);
  }

  clearSelectionContent(): void {
    if (!this.engine.selActive()) return;
    this.commitLayer(t("edit.clearSel"), () => this.engine.selClear(this.state.activeLayer));
  }

  fillSelectionDialog(): void {
    if (!this.engine.selActive()) return;
    showModal({
      title: t("edit.fillSel"),
      fields: [{ key: "color", label: t("dialog.fillColor"), type: "color", value: this.state.fg }],
      onSubmit: (v) => {
        const [r, g, b] = hexToRgb(String(v.color));
        this.commitLayer(t("edit.fillSel"), () => this.engine.selFill(this.state.activeLayer, packColor(r, g, b)));
      },
    });
  }

  // ================= 滤镜 =================

  /** 滤镜对话框（实时预览：改动即应用，确定提交，取消恢复） */
  private filterDialog(
    titleKey: string,
    fields: Field[],
    apply: (v: Record<string, string | number | boolean>) => void,
  ): void {
    this.engine.historyBeginLayer(this.state.activeLayer);
    showModal({
      title: t(titleKey),
      fields,
      onChange: (v) => {
        apply(v);
        this.requestRender();
      },
      onSubmit: (v) => {
        apply(v);
        const changed = this.engine.historyCommit(t(titleKey));
        if (changed) {
          this.dirty = true;
          this.layerGen++;
          this.updateTitle();
        }
        this.refresh();
      },
      onCancel: () => {
        this.engine.historyCancelRestore();
        this.refresh();
      },
    });
  }

  bcDialog(): void {
    this.filterDialog(
      "image.bc",
      [
        { key: "b", label: t("dialog.bcBrightness"), type: "range", value: 0, min: -100, max: 100 },
        { key: "c", label: t("dialog.bcContrast"), type: "range", value: 0, min: -100, max: 100 },
      ],
      (v) => this.engine.filterBC(this.state.activeLayer, Number(v.b), Number(v.c)),
    );
  }

  hslDialog(): void {
    this.filterDialog(
      "image.hsl",
      [
        { key: "hue", label: t("dialog.hue"), type: "range", value: 0, min: -180, max: 180 },
        { key: "sat", label: t("dialog.saturation"), type: "range", value: 0, min: -100, max: 100 },
        { key: "light", label: t("dialog.lightness"), type: "range", value: 0, min: -100, max: 100 },
      ],
      (v) => this.engine.filterHSL(this.state.activeLayer, Number(v.hue), Number(v.sat), Number(v.light)),
    );
  }

  blurDialog(): void {
    this.filterDialog(
      "image.blur",
      [{ key: "r", label: t("dialog.radius"), type: "number", value: 5, min: 0.5, max: 25, step: 0.5 }],
      (v) => this.engine.filterBlur(this.state.activeLayer, Number(v.r)),
    );
  }

  invertAction(): void {
    this.commitLayer(t("image.invert"), () => this.engine.filterInvert(this.state.activeLayer));
  }

  desaturateAction(): void {
    this.commitLayer(t("image.desaturate"), () => this.engine.filterDesaturate(this.state.activeLayer));
  }

  thresholdDialog(): void {
    this.filterDialog(
      "image.threshold",
      [{ key: "level", label: t("dialog.threshold"), type: "range", value: 128, min: 0, max: 255 }],
      (v) => this.engine.filterThreshold(this.state.activeLayer, Number(v.level)),
    );
  }

  posterizeDialog(): void {
    this.filterDialog(
      "image.posterize",
      [{ key: "levels", label: t("dialog.posterize"), type: "number", value: 4, min: 2, max: 32 }],
      (v) => this.engine.filterPosterize(this.state.activeLayer, Number(v.levels)),
    );
  }

  levelsDialog(): void {
    this.filterDialog(
      "image.levels",
      [
        { key: "black", label: t("dialog.blackPoint"), type: "range", value: 0, min: 0, max: 254 },
        { key: "white", label: t("dialog.whitePoint"), type: "range", value: 255, min: 1, max: 255 },
        { key: "gamma", label: t("dialog.gamma"), type: "range", value: 1, min: 0.1, max: 5, step: 0.05 },
      ],
      (v) => this.engine.filterLevels(this.state.activeLayer, Number(v.black), Number(v.white), Number(v.gamma)),
    );
  }

  curvesDialog(): void {
    this.filterDialog(
      "image.curves",
      [
        { key: "x1", label: t("dialog.curvePoint1"), type: "range", value: 0.25, min: 0, max: 1, step: 0.01 },
        { key: "y1", label: t("dialog.curvePoint1Out"), type: "range", value: 0.25, min: 0, max: 1, step: 0.01 },
        { key: "x2", label: t("dialog.curvePoint2"), type: "range", value: 0.75, min: 0, max: 1, step: 0.01 },
        { key: "y2", label: t("dialog.curvePoint2Out"), type: "range", value: 0.75, min: 0, max: 1, step: 0.01 },
      ],
      (v) =>
        this.engine.filterCurves(this.state.activeLayer, Number(v.x1), Number(v.y1), Number(v.x2), Number(v.y2)),
    );
  }

  sharpenDialog(): void {
    this.filterDialog(
      "image.sharpen",
      [{ key: "amount", label: t("dialog.amount"), type: "range", value: 0.5, min: 0, max: 1, step: 0.01 }],
      (v) => this.engine.filterSharpen(this.state.activeLayer, Number(v.amount)),
    );
  }

  canvasSizeDialog(): void {
    showModal({
      title: t("image.canvasSize"),
      fields: [
        { key: "w", label: t("dialog.width"), type: "number", value: this.docW, min: 1, max: 8192 },
        { key: "h", label: t("dialog.height"), type: "number", value: this.docH, min: 1, max: 8192 },
        {
          key: "anchor",
          label: t("dialog.anchor"),
          type: "select",
          value: "4",
          options: [0, 1, 2, 3, 4, 5, 6, 7, 8].map((i) => ({ value: String(i), label: t(`anchor.${i}`) })),
        },
      ],
      onSubmit: (v) => {
        const w = Math.min(8192, Math.max(1, Number(v.w) || this.docW));
        const h = Math.min(8192, Math.max(1, Number(v.h) || this.docH));
        this.commit(t("image.canvasSize"), () => {
          this.engine.resizeCanvas(w, h, Number(v.anchor) || 4);
          const s = this.engine.docSize();
          this.docW = s.w;
          this.docH = s.h;
          this.viewport.setDocSize(s.w, s.h);
          this.statusSize.textContent = `${s.w} × ${s.h}`;
        });
      },
    });
  }

  // ================= 视图 =================

  zoomCenter(factor: number): void {
    this.viewport.zoomAt(this.viewport.canvasW / 2, this.viewport.canvasH / 2, factor);
    this.viewport.clampPan();
  }

  zoomActual(): void {
    this.viewport.scale = 1;
    this.viewport.center();
    this.viewport.clampPan();
  }

  // ================= 文件 =================

  newDocumentDialog(): void {
    showModal({
      title: t("dialog.newTitle"),
      fields: [
        { key: "w", label: t("dialog.width"), type: "number", value: 1920, min: 1, max: 8192 },
        { key: "h", label: t("dialog.height"), type: "number", value: 1080, min: 1, max: 8192 },
        {
          key: "bg",
          label: t("dialog.bg"),
          type: "select",
          value: "transparent",
          options: [
            { value: "transparent", label: t("dialog.bgTransparent") },
            { value: "white", label: t("dialog.bgWhite") },
            { value: "black", label: t("dialog.bgBlack") },
          ],
        },
      ],
      onSubmit: (v) => {
        const w = Math.min(8192, Math.max(1, Number(v.w) || 1920));
        const h = Math.min(8192, Math.max(1, Number(v.h) || 1080));
        const bg =
          String(v.bg) === "white"
            ? packColor(255, 255, 255, 255)
            : String(v.bg) === "black"
              ? packColor(0, 0, 0, 255)
              : 0;
        this.swapEngine(createEngine(this.ex, w, h, bg));
      },
    });
  }

  private swapEngine(ne: Engine | null): void {
    if (!ne) return;
    this.engine.destroy();
    this.engine = ne;
    const { w, h } = ne.docSize();
    this.docW = w;
    this.docH = h;
    this.viewport.setDocSize(w, h);
    this.overlay.clearSelection();
    this.state.activeLayer = Math.max(0, ne.layerCount() - 1);
    this.state.maskEditing = false;
    this.refreshMaskStatus();
    this.state.projectPath = null;
    this.layerGen++;
    this.viewport.fit();
    this.refresh();
    this.updateTitle();
    this.statusSize.textContent = `${w} × ${h}`;
  }

  private async pickOpenImage(): Promise<Uint8Array | null> {
    if (isTauri()) {
      const { open } = await import("@tauri-apps/plugin-dialog");
      const path = await open({
        title: t("file.open"),
        filters: [{ name: t("dialog.imageFilter"), extensions: ["png", "jpg", "jpeg", "bmp", "webp"] }],
      });
      if (!path || Array.isArray(path)) return null;
      const { invoke } = await import("@tauri-apps/api/core");
      const b64 = (await invoke("read_file_bytes", { path })) as string;
      return b64ToBytes(b64);
    }
    return new Promise((resolve) => {
      const inp = document.createElement("input");
      inp.type = "file";
      inp.accept = "image/*";
      inp.onchange = async () => {
        const f = inp.files?.[0];
        resolve(f ? new Uint8Array(await f.arrayBuffer()) : null);
      };
      inp.click();
    });
  }

  private async pickOpenProject(): Promise<Uint8Array | null> {
    if (isTauri()) {
      const { open } = await import("@tauri-apps/plugin-dialog");
      const path = await open({
        title: t("file.openProject"),
        filters: [{ name: t("dialog.projectFilter"), extensions: ["mya"] }],
      });
      if (!path || Array.isArray(path)) return null;
      const { invoke } = await import("@tauri-apps/api/core");
      const b64 = (await invoke("read_file_bytes", { path })) as string;
      const bytes = b64ToBytes(b64);
      this.state.projectPath = path;
      return bytes;
    }
    return new Promise((resolve) => {
      const inp = document.createElement("input");
      inp.type = "file";
      inp.accept = ".mya";
      inp.onchange = async () => {
        const f = inp.files?.[0];
        resolve(f ? new Uint8Array(await f.arrayBuffer()) : null);
      };
      inp.click();
    });
  }

  private async pickSave(ext: "mya" | "png" | "jpg", defaultName: string): Promise<string | null> {
    if (isTauri()) {
      const { save } = await import("@tauri-apps/plugin-dialog");
      const path = await save({
        defaultPath: defaultName,
        filters: [
          ext === "mya"
            ? { name: t("dialog.projectFilter"), extensions: ["mya"] }
            : ext === "png"
              ? { name: "PNG", extensions: ["png"] }
              : { name: "JPEG", extensions: ["jpg", "jpeg"] },
        ],
      });
      return path ?? null;
    }
    return "browser:" + defaultName;
  }

  private async writeBytes(path: string, bytes: Uint8Array): Promise<void> {
    if (isTauri()) {
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke("write_file_bytes", { path, dataBase64: bytesToB64(bytes) });
    } else {
      const blob = new Blob([bytes.buffer as ArrayBuffer]);
      const a = document.createElement("a");
      a.href = URL.createObjectURL(blob);
      a.download = path.replace(/^browser:/, "");
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 5000);
    }
  }

  async openImageAction(): Promise<void> {
    try {
      const bytes = await this.pickOpenImage();
      if (!bytes) return;
      const ne = createEngineFromImage(this.ex, bytes);
      if (!ne) {
        this.toast(t("msg.unsupported"));
        return;
      }
      this.swapEngine(ne);
      this.toast(t("msg.opened", { path: "image" }));
    } catch (err) {
      this.toast(t("msg.failed", { err: String(err) }));
    }
  }

  async openProjectAction(): Promise<void> {
    try {
      const bytes = await this.pickOpenProject();
      if (!bytes) return;
      if (!this.engine.loadProject(bytes)) {
        this.toast(t("msg.failed", { err: "MYA" }));
        return;
      }
      this.syncDocAfterLoad();
      if (this.state.projectPath) void this.pushRecent(this.state.projectPath);
      this.toast(t("msg.opened", { path: this.state.projectPath ?? "" }));
    } catch (err) {
      this.toast(t("msg.failed", { err: String(err) }));
    }
  }

  async saveProjectAction(as: boolean): Promise<void> {
    try {
      const bytes = this.engine.projectBytes();
      let path = as ? null : this.state.projectPath;
      if (!path) {
        path = await this.pickSave("mya", "MENGAYING-工程.mya");
        if (!path) return;
      }
      await this.writeBytes(path, bytes);
      if (!path.startsWith("browser:")) {
        this.state.projectPath = path;
        this.dirty = false;
        void this.pushRecent(path);
        void this.deleteAutosave();
      }
      this.updateTitle();
      this.toast(t("msg.saved", { path }));
    } catch (err) {
      this.toast(t("msg.failed", { err: String(err) }));
    }
  }

  private async deleteAutosave(): Promise<void> {
    if (!isTauri()) return;
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke("delete_file", { path: await this.autosavePath() });
    } catch {
      // 静默
    }
  }

  async exportAction(kind: "png" | "jpg"): Promise<void> {
    try {
      const bytes =
        kind === "png" ? this.engine.encodePng(MERGED) : this.engine.encodeJpeg(MERGED, 92);
      if (!bytes.length) {
        this.toast(t("msg.failed", { err: "encode" }));
        return;
      }
      const path = await this.pickSave(kind, kind === "png" ? "MENGAYING.png" : "MENGAYING.jpg");
      if (!path) return;
      await this.writeBytes(path, bytes);
      this.toast(t("msg.exportOk", { path }));
    } catch (err) {
      this.toast(t("msg.failed", { err: String(err) }));
    }
  }

  async importImageAction(): Promise<void> {
    try {
      const bytes = await this.pickOpenImage();
      if (!bytes) return;
      const tmp = createEngineFromImage(this.ex, bytes);
      if (!tmp) {
        this.toast(t("msg.unsupported"));
        return;
      }
      const { w, h } = tmp.docSize();
      const src = tmp.getLayerRgba(0);
      tmp.destroy();
      const buf = this.makeDocBuffer(0, 0, src, w, h);
      this.commit(t("file.import"), () => {
        const idx = this.engine.addLayer(t("file.import"));
        this.engine.setLayerRgba(idx, buf);
        this.state.activeLayer = idx;
      });
    } catch (err) {
      this.toast(t("msg.failed", { err: String(err) }));
    }
  }

  /** 导入自定义笔触（PNG 图像印章） */
  async importBrushTip(): Promise<void> {
    try {
      const bytes = await this.pickOpenImage();
      if (!bytes) return;
      const tmp = createEngineFromImage(this.ex, bytes);
      if (!tmp) {
        this.toast(t("msg.unsupported"));
        return;
      }
      const { w, h } = tmp.docSize();
      if (w > 1024 || h > 1024) {
        tmp.destroy();
        this.toast(t("msg.failed", { err: "1024px" }));
        return;
      }
      const rgba = tmp.getLayerRgba(0);
      tmp.destroy();
      if (this.engine.setBrushImage(rgba, w, h)) {
        this.state.brushTip = 4;
        this.refreshBrushUI();
        this.toast(t("brush.importedTip"));
        // 持久化到数据目录，下次启动自动加载
        if (isTauri()) {
          const { invoke } = await import("@tauri-apps/api/core");
          const dir = this.dataDir || "F:\\MENGAYINGData";
          await invoke("write_file_bytes", {
            path: dir + "\\custom-brush.png",
            dataBase64: bytesToB64(bytes),
          });
        }
      }
    } catch (err) {
      this.toast(t("msg.failed", { err: String(err) }));
    }
  }

  /** 启动时加载已保存的自定义笔触 */
  async loadCustomBrush(): Promise<void> {
    if (!isTauri()) return;
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      const dir = this.dataDir || "F:\\MENGAYINGData";
      const path = dir + "\\custom-brush.png";
      const exists = (await invoke("file_exists", { path })) as boolean;
      if (!exists) return;
      const b64 = (await invoke("read_file_bytes", { path })) as string;
      const bytes = b64ToBytes(b64);
      const tmp = createEngineFromImage(this.ex, bytes);
      if (!tmp) return;
      const { w, h } = tmp.docSize();
      if (w <= 1024 && h <= 1024) {
        const rgba = tmp.getLayerRgba(0);
        if (this.engine.setBrushImage(rgba, w, h)) {
          this.state.brushTip = 4;
        }
      }
      tmp.destroy();
      this.refreshBrushUI();
    } catch {
      // 静默
    }
  }

  toast(msg: string): void {
    const d = document.createElement("div");
    d.className = "toast";
    d.textContent = msg;
    document.body.appendChild(d);
    setTimeout(() => d.remove(), 2800);
  }

  /** 窗口标题：MENGAYING — 工程名 [*未保存] */
  private updateTitle(): void {
    const name =
      this.state.projectPath?.split(/[\\/]/).pop() ||
      (this.state.projectPath ? "未命名" : "未命名");
    const title = `MENGAYING — ${name}${this.dirty ? " *" : ""}`;
    document.title = title;
    if (isTauri()) {
      void import("@tauri-apps/api/window")
        .then(({ getCurrentWindow }) => {
          void getCurrentWindow().setTitle(title);
        })
        .catch(() => {});
    }
  }

  /** 画布右键快捷参数菜单 */
  private showCanvasContextMenu(x: number, y: number): void {
    const s = this.state;
    const rows: (CtxRow | "sep")[] = [
      {
        kind: "slider",
        label: t("brush.size"),
        min: 1,
        max: 500,
        step: 1,
        value: s.brushSize,
        fmt: (v) => String(Math.round(v)),
        onInput: (v) => {
          s.brushSize = v;
          this.refreshBrushUI();
        },
      },
      {
        kind: "slider",
        label: t("brush.hardness"),
        min: 0,
        max: 100,
        step: 1,
        value: Math.round(s.brushHardness * 100),
        fmt: (v) => Math.round(v) + "%",
        onInput: (v) => {
          s.brushHardness = v / 100;
          this.refreshBrushUI();
        },
      },
      {
        kind: "slider",
        label: t("brush.opacity"),
        min: 0,
        max: 100,
        step: 1,
        value: Math.round(s.brushOpacity * 100),
        fmt: (v) => Math.round(v) + "%",
        onInput: (v) => {
          s.brushOpacity = v / 100;
          this.refreshBrushUI();
        },
      },
      {
        kind: "color",
        label: t("color.fg"),
        value: s.fg,
        onChange: (hex) => {
          s.fg = hex;
          this.refreshBrushUI();
        },
      },
      {
        kind: "slider",
        label: t("dialog.wandTolerance"),
        min: 0,
        max: 100,
        step: 1,
        value: s.wandTolerance,
        fmt: (v) => String(Math.round(v)),
        onInput: (v) => {
          s.wandTolerance = v;
        },
      },
    ];
    if (this.engine.layerHasMask(this.state.activeLayer)) {
      rows.push({
        kind: "action",
        label: t(this.state.maskEditing ? "mask.editing" : "mask.edit"),
        onClick: () => this.toggleMaskAction(),
      });
    }
    rows.push(
      "sep",
      { kind: "action", label: t("edit.undo"), shortcut: "Ctrl+Z", disabled: !this.engine.historyCanUndo(), onClick: () => this.undo() },
      { kind: "action", label: t("edit.redo"), shortcut: "Ctrl+Y", disabled: !this.engine.historyCanRedo(), onClick: () => this.redo() },
      "sep",
      { kind: "action", label: t("edit.cut"), shortcut: "Ctrl+X", onClick: () => void this.cutAction() },
      { kind: "action", label: t("edit.copy"), shortcut: "Ctrl+C", onClick: () => void this.copyAction() },
      { kind: "action", label: t("edit.paste"), shortcut: "Ctrl+V", onClick: () => void this.pasteAction() },
      "sep",
      { kind: "action", label: t("select.all"), onClick: () => this.selectAll() },
      { kind: "action", label: t("select.none"), onClick: () => this.selectNone() },
      { kind: "action", label: t("select.invert"), onClick: () => this.selectInvert() },
    );
    showContextMenu(x, y, rows);
  }

  // ================= 输入 =================

  private posFromEvent(e: PointerEvent | WheelEvent): { doc: Vec2; screen: Vec2 } {
    const r = this.overlayCanvas.getBoundingClientRect();
    const sx = e.clientX - r.left;
    const sy = e.clientY - r.top;
    return { screen: { x: sx, y: sy }, doc: this.viewport.screenToDoc(sx, sy) };
  }

  private bindInput(): void {
    this.overlayCanvas.addEventListener("pointerdown", (e) => {
      this.overlayCanvas.setPointerCapture(e.pointerId);
      if (e.pointerType !== "mouse") e.preventDefault();
      const p = this.posFromEvent(e);
      this.lastMouseDoc = p.doc;
      this.penErase = e.button === 5;
      // 双指缩放追踪
      this.pointers.set(e.pointerId, { x: p.screen.x, y: p.screen.y });
      if (this.pointers.size === 2) {
        const [a, b] = [...this.pointers.values()];
        this.lastPinchDist = Math.hypot(a.x - b.x, a.y - b.y);
        return;
      }
      // 空格 = 临时抓手
      if (this.spaceHeld && e.button === 0) {
        this.panState = { last: p.screen };
        e.preventDefault();
        return;
      }
      // 画笔/橡皮时 Alt = 临时吸管
      if (
        e.altKey &&
        e.button === 0 &&
        (this.activeTool.id === "brush" || this.activeTool.id === "eraser")
      ) {
        const c = this.sampleColorAt(p.doc.x, p.doc.y);
        if (c) {
          this.state.fg =
            "#" + c.map((v) => Math.round(v).toString(16).padStart(2, "0")).join("");
          this.refreshBrushUI();
        }
        return;
      }
      if (this.transformState) {
        this.handleTransformDown(p.doc, e);
        return;
      }
      if (e.button === 1) {
        this.panState = { last: p.screen };
        this.interactionPointerId = e.pointerId;
        e.preventDefault();
        return;
      }
      this.interactionPointerId = e.pointerId;
      this.activeTool.onPointerDown(e, p.doc, p.screen);
    });
    this.overlayCanvas.addEventListener("pointermove", (e) => {
      const coalesced =
        typeof e.getCoalescedEvents === "function" && e.getCoalescedEvents().length > 0
          ? e.getCoalescedEvents()
          : [e];
      for (const ce of coalesced) {
        const p = this.posFromEvent(ce);
        this.lastMouseDoc = p.doc;
        // 双指缩放
        if (this.pointers.has(ce.pointerId) && this.pointers.size === 2) {
          this.pointers.set(ce.pointerId, { x: p.screen.x, y: p.screen.y });
          const [a, b] = [...this.pointers.values()];
          const d = Math.hypot(a.x - b.x, a.y - b.y);
          if (this.lastPinchDist > 0 && d > 0) {
            const mx = (a.x + b.x) / 2;
            const my = (a.y + b.y) / 2;
            this.viewport.zoomAt(mx, my, d / this.lastPinchDist);
            this.viewport.clampPan();
          }
          this.lastPinchDist = d;
          continue;
        }
        if (this.transformState) {
          this.handleTransformMove(p.doc, ce.shiftKey);
          continue;
        }
        if (this.panState) {
          this.viewport.panBy(p.screen.x - this.panState.last.x, p.screen.y - this.panState.last.y);
          this.viewport.clampPan();
          this.panState.last = p.screen;
          continue;
        }
        this.activeTool.onPointerMove(ce, p.doc, p.screen);
      }
    });
    const endPointer = (e: PointerEvent) => {
      const p = this.posFromEvent(e);
      this.penErase = false;
      // 双指追踪：任何指针抬起都更新，但只有"发起交互的指针"结束工具操作
      if (this.pointers.has(e.pointerId)) {
        this.pointers.delete(e.pointerId);
        if (this.pointers.size < 2) this.lastPinchDist = 0;
      }
      if (e.pointerId !== this.interactionPointerId) {
        return;
      }
      this.interactionPointerId = -1;
      if (this.transformState) {
        this.handleTransformUp();
        return;
      }
      if (this.panState) {
        this.panState = null;
        return;
      }
      this.activeTool.onPointerUp(e, p.doc, p.screen);
    };
    this.overlayCanvas.addEventListener("pointerup", endPointer);
    this.overlayCanvas.addEventListener("pointercancel", endPointer);
    this.overlayCanvas.addEventListener("dblclick", (e) => {
      const p = this.posFromEvent(e as unknown as PointerEvent);
      this.activeTool.onDblClick(e, p.doc, p.screen);
    });
    this.overlayCanvas.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      const p = this.posFromEvent(e);
      this.showCanvasContextMenu(p.screen.x, p.screen.y);
    });
    this.overlayCanvas.addEventListener("wheel", (e) => {
      e.preventDefault();
      const p = this.posFromEvent(e);
      if (e.ctrlKey) {
        this.viewport.zoomAt(p.screen.x, p.screen.y, e.deltaY < 0 ? 1.1 : 0.9);
      } else if (e.shiftKey) {
        this.viewport.panBy(-e.deltaY, 0);
      } else {
        this.viewport.panBy(-e.deltaX, -e.deltaY);
      }
      this.viewport.clampPan();
    }, { passive: false });

    window.addEventListener("keydown", (e) => {
      const el = e.target as HTMLElement;
      if (el && (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.tagName === "SELECT")) {
        return;
      }
      if (this.activeTool.onKeyDown(e)) return;
      // 空格 = 临时抓手（固定，不参与自定义）
      if (e.code === "Space" && !e.ctrlKey && !e.altKey) {
        if (!this.spaceHeld) {
          this.spaceHeld = true;
          this.overlayCanvas.style.cursor = "grab";
        }
        e.preventDefault();
        return;
      }
      if (this.transformState) {
        const k = e.key.toLowerCase();
        if (k === "enter") {
          e.preventDefault();
          this.commitTransform();
        } else if (k === "escape") {
          this.cancelTransform();
        }
        return;
      }
      // 帮助备用键：?
      if (!e.ctrlKey && !e.altKey && !e.metaKey && e.key === "?") {
        e.preventDefault();
        this.showShortcutHelp();
        return;
      }
      // 自定义快捷键匹配（按声明顺序）
      for (const act of SHORTCUT_ACTIONS) {
        const b = this.state.shortcuts[act.id] ?? act.default;
        if (matchBinding(b, e)) {
          e.preventDefault();
          this.handleShortcutAction(act.id);
          return;
        }
      }
    });
    window.addEventListener("keyup", (e) => {
      if (e.code === "Space") {
        this.spaceHeld = false;
        if (!this.transformState) {
          this.overlayCanvas.style.cursor = this.activeTool.cursor;
        }
      }
    });
  }

  /** 执行快捷键动作 */
  private handleShortcutAction(id: string): void {
    switch (id) {
      case "undo":
        this.undo();
        return;
      case "redo":
        this.redo();
        return;
      case "cut":
        void this.cutAction();
        return;
      case "copy":
        void this.copyAction();
        return;
      case "paste":
        void this.pasteAction();
        return;
      case "freeTransform":
        this.startTransform();
        return;
      case "selectAll":
        this.selectAll();
        return;
      case "selectNone":
        this.selectNone();
        return;
      case "selectInvert":
        this.selectInvert();
        return;
      case "clearSel":
        this.clearSelectionContent();
        return;
      case "newDoc":
        this.newDocumentDialog();
        return;
      case "open":
        void this.openImageAction();
        return;
      case "save":
        void this.saveProjectAction(false);
        return;
      case "saveAs":
        void this.saveProjectAction(true);
        return;
      case "exportPng":
        void this.exportAction("png");
        return;
      case "fit":
        this.viewport.fit();
        return;
      case "actual":
        this.zoomActual();
        return;
      case "zoomIn":
        this.zoomCenter(1.25);
        return;
      case "zoomOut":
        this.zoomCenter(0.8);
        return;
      case "brushSizeUp":
        this.state.brushSize = Math.min(500, this.state.brushSize + 2);
        this.refreshBrushUI();
        return;
      case "brushSizeDown":
        this.state.brushSize = Math.max(1, this.state.brushSize - 2);
        this.refreshBrushUI();
        return;
      case "help":
        this.showShortcutHelp();
        return;
      default:
        if (id.startsWith("tool.")) {
          const toolId = id.slice(5);
          if (toolId === "shape" && this.activeTool.id === "shape") {
            // 再次按 U：切换形状类型
            const order: (0 | 1 | 2)[] = [1, 2, 0];
            const cur = order.indexOf(this.state.shapeKind);
            this.state.shapeKind = order[(cur + 1) % order.length];
            const names = ["shape.line", "shape.rect", "shape.ellipse"];
            this.toast(tl("tool.shape") + "： " + t(names[this.state.shapeKind]));
            return;
          }
          this.setTool(toolId);
        }
    }
  }
}

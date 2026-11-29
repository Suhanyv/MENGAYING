// 右侧面板：图层 / 画笔设置 / 颜色 / 历史记录

import type { App } from "../app";
import { t } from "../i18n";
import { hexToRgb, rgbToHex } from "../engine/bridge";
import { showContextMenu } from "./contextmenu";

function h(tag: string, cls: string, text?: string): HTMLElement {
  const el = document.createElement(tag);
  el.className = cls;
  if (text !== undefined) el.textContent = text;
  return el;
}

function drawThumb(cv: HTMLCanvasElement, th: { w: number; h: number; data: Uint8Array }): void {
  const ctx = cv.getContext("2d")!;
  ctx.clearRect(0, 0, cv.width, cv.height);
  if (!th.data.length || !th.w || !th.h) return;
  // 棋盘格背景
  const cell = 8;
  for (let y = 0; y < cv.height; y += cell) {
    for (let x = 0; x < cv.width; x += cell) {
      ctx.fillStyle = ((x + y) / cell) % 2 === 0 ? "#33343b" : "#2b2c32";
      ctx.fillRect(x, y, cell, cell);
    }
  }
  const scale = Math.min(cv.width / th.w, cv.height / th.h);
  const w = Math.max(1, th.w * scale);
  const h = Math.max(1, th.h * scale);
  const off = document.createElement("canvas");
  off.width = th.w;
  off.height = th.h;
  off.getContext("2d")!.putImageData(new ImageData(new Uint8ClampedArray(th.data), th.w, th.h), 0, 0);
  ctx.imageSmoothingQuality = "high";
  ctx.drawImage(off, (cv.width - w) / 2, (cv.height - h) / 2, w, h);
}

// ================= 图层面板 =================

export class LayersPanel {
  private list!: HTMLDivElement;

  constructor(private rootEl: HTMLElement, private app: App) {
    this.build();
  }

  private build(): void {
    this.rootEl.innerHTML = "";
    this.rootEl.className = "panel";
    const head = h("div", "panel-head", t("panel.layers"));
    const btnRow = h("div", "panel-btns");
    const mkBtn = (key: string, glyph: string, fn: () => void) => {
      const b = h("button", "icon-btn", glyph);
      b.title = t(key);
      b.addEventListener("click", fn);
      btnRow.appendChild(b);
      return b;
    };
    mkBtn("layers.add", "＋", () => this.app.addLayerAction());
    mkBtn("layers.duplicate", "⧉", () => this.app.duplicateLayerAction());
    mkBtn("layers.delete", "🗑", () => this.app.deleteLayerAction());
    mkBtn("layers.up", "↑", () => this.app.moveLayerAction(1));
    mkBtn("layers.down", "↓", () => this.app.moveLayerAction(-1));
    mkBtn("layers.mergeDown", "⇣", () => this.app.mergeDownAction());
    mkBtn("layers.flatten", "▤", () => this.app.flattenAction());
    const btnRow2 = h("div", "panel-btns");
    mkBtn2("mask.add", "▦＋", () => this.app.toggleMaskAction());
    mkBtn2("mask.apply", "▦⤓", () => this.app.applyMaskAction());
    mkBtn2("mask.remove", "▦✕", () => this.app.removeMaskAction());
    function mkBtn2(key: string, glyph: string, fn: () => void) {
      const b = h("button", "icon-btn", glyph);
      b.title = t(key);
      b.addEventListener("click", fn);
      btnRow2.appendChild(b);
      return b;
    }
    this.list = h("div", "layers-list") as HTMLDivElement;
    this.rootEl.append(head, btnRow, btnRow2, this.list);
    this.bindDnd();
  }

  private dragFrom = -1;

  private bindDnd(): void {
    this.list.addEventListener("dragover", (e) => {
      e.preventDefault();
      if (this.dragFrom < 0) return;
      const target = this.domIndexAt(e.clientY);
      if (target >= 0 && target !== this.dragFrom) {
        const rows = Array.from(this.list.querySelectorAll<HTMLElement>(".layer-row"));
        const dragged = rows[this.dragFrom];
        const anchor = rows[target];
        if (dragged && anchor) {
          this.list.insertBefore(dragged, anchor);
          this.dragFrom = target;
        }
      }
    });
    this.list.addEventListener("drop", (e) => {
      e.preventDefault();
      const domFrom = Number(e.dataTransfer?.getData("text/plain"));
      const rows = Array.from(this.list.querySelectorAll<HTMLElement>(".layer-row"));
      const domTo = Math.max(0, rows.findIndex((r) => Number(r.dataset.idx) === domFrom));
      const n = this.app.engine.layerCount();
      const fromE = n - 1 - domFrom;
      const toE = n - 1 - domTo;
      this.dragFrom = -1;
      this.app.commitMoveLayer(fromE, toE);
    });
    this.list.addEventListener("dragend", () => {
      this.dragFrom = -1;
      this.app.refreshLayers();
    });
  }

  private domIndexAt(clientY: number): number {
    const rows = Array.from(this.list.querySelectorAll<HTMLElement>(".layer-row"));
    for (let i = 0; i < rows.length; i++) {
      const r = rows[i].getBoundingClientRect();
      if (clientY < r.top + r.height / 2) return i;
    }
    return rows.length - 1;
  }

  render(): void {
    const eng = this.app.engine;
    const n = eng.layerCount();
    const active = this.app.state.activeLayer;
    this.list.innerHTML = "";
    for (let i = n - 1; i >= 0; i--) {
      const row = h("div", "layer-row" + (i === active ? " active" : ""));
      row.dataset.idx = String(i);
      // 拖拽手柄（避免整行 draggable 影响内部滑块）
      const grip = h("span", "layer-grip", "⋮⋮");
      grip.draggable = true;
      grip.addEventListener("dragstart", (e) => {
        this.dragFrom = Array.from(this.list.querySelectorAll(".layer-row")).indexOf(row);
        row.classList.add("dragging");
        e.dataTransfer?.setData("text/plain", String(i));
        if (e.dataTransfer) e.dataTransfer.effectAllowed = "move";
      });
      grip.addEventListener("dragend", () => {
        row.classList.remove("dragging");
      });
      row.appendChild(grip);

      const eye = h("button", "layer-eye", eng.layerVisible(i) ? "👁" : "–");
      eye.title = t("layers.visible");
      eye.addEventListener("click", (e) => {
        e.stopPropagation();
        this.app.commitLayer(t("layers.visible"), () => eng.setLayerVisible(i, !eng.layerVisible(i)));
      });

      const cv = document.createElement("canvas");
      cv.className = "layer-thumb";
      cv.width = 44;
      cv.height = 34;
      drawThumb(cv, this.app.getLayerThumbnail(i));

      const meta = h("div", "layer-meta");
      const name = h("span", "layer-name", eng.layerName(i) || `#${i}`);
      if (eng.layerHasMask(i)) {
        const micon = h("span", "layer-mask-icon" + (i === active && this.app.state.maskEditing ? " on" : ""), "▦");
        micon.title = t("mask.edit");
        micon.addEventListener("click", (e) => {
          e.stopPropagation();
          this.app.setActiveLayer(i);
          this.app.toggleMaskAction();
        });
        name.appendChild(micon);
      }
      name.title = t("layers.add");
      name.addEventListener("dblclick", (e) => {
        e.stopPropagation();
        this.startRename(row, name, i);
      });
      const controls = h("div", "layer-controls");
      const op = document.createElement("input");
      op.type = "range";
      op.min = "0";
      op.max = "100";
      op.value = String(Math.round(eng.layerOpacity(i) * 100));
      op.title = t("layers.opacity");
      let opCommitted = false;
      op.addEventListener("pointerdown", () => {
        opCommitted = false;
        eng.historyBeginLayer(i);
      });
      op.addEventListener("input", () => {
        eng.setLayerOpacity(i, Number(op.value) / 100);
        this.app.requestRender();
      });
      op.addEventListener("change", () => {
        opCommitted = true;
        eng.historyCommit(t("layers.opacity"));
        this.app.refresh();
      });
      op.addEventListener("pointerup", () => {
        if (!opCommitted) eng.historyCancel();
      });
      const blend = document.createElement("select");
      blend.className = "blend-select";
      for (let b = 0; b < 13; b++) {
        const opt = document.createElement("option");
        opt.value = String(b);
        opt.textContent = t(`blend.${b}`);
        blend.appendChild(opt);
      }
      blend.value = String(eng.layerBlend(i));
      let blendCommitted = false;
      blend.addEventListener("pointerdown", () => {
        blendCommitted = false;
        eng.historyBeginLayer(i);
      });
      blend.addEventListener("change", () => {
        blendCommitted = true;
        eng.setLayerBlend(i, Number(blend.value));
        eng.historyCommit(t("layers.blend"));
        this.app.refresh();
      });
      blend.addEventListener("blur", () => {
        if (!blendCommitted) eng.historyCancel();
      });
      controls.append(op, blend);
      meta.append(name, controls);
      row.append(eye, cv, meta);
      row.addEventListener("click", () => {
        this.app.setActiveLayer(i);
      });
      // 图层行右键菜单
      row.addEventListener("contextmenu", (e) => {
        e.preventDefault();
        e.stopPropagation();
        this.app.setActiveLayer(i);
        const hasMask = eng.layerHasMask(i);
        showContextMenu(e.clientX, e.clientY, [
          {
            kind: "action",
            label: t("layers.rename"),
            onClick: () => {
              const nameEl = row.querySelector<HTMLElement>(".layer-name");
              if (nameEl) this.startRename(row, nameEl, i);
            },
          },
          {
            kind: "action",
            label: t("layers.visible"),
            onClick: () => this.app.commitLayer(t("layers.visible"), () => eng.setLayerVisible(i, !eng.layerVisible(i))),
          },
          { kind: "action", label: t("layers.duplicate"), onClick: () => this.app.duplicateLayerAction() },
          "sep",
          { kind: "action", label: t("layers.up"), onClick: () => this.app.moveLayerAction(1) },
          { kind: "action", label: t("layers.down"), onClick: () => this.app.moveLayerAction(-1) },
          "sep",
          {
            kind: "action",
            label: t(hasMask ? "mask.remove" : "mask.add"),
            onClick: () => this.app.toggleMaskAction(),
          },
          { kind: "action", label: t("layers.delete"), onClick: () => this.app.deleteLayerAction() },
        ]);
      });
      this.list.appendChild(row);
    }
  }

  private startRename(row: HTMLElement, nameEl: HTMLElement, idx: number): void {
    const input = document.createElement("input");
    input.className = "layer-name-input";
    input.value = this.app.engine.layerName(idx);
    nameEl.replaceWith(input);
    input.focus();
    input.select();
    const done = (commit: boolean) => {
      const val = input.value.trim();
      if (commit && val) {
        this.app.engine.setLayerName(idx, val);
        this.app.refreshLayers();
      } else {
        this.app.refreshLayers();
      }
      void row;
    };
    input.addEventListener("keydown", (e) => {
      if (e.key === "Enter") done(true);
      if (e.key === "Escape") done(false);
    });
    input.addEventListener("blur", () => done(true));
  }
}

// ================= 画笔设置面板 =================

export class BrushPanel {
  private size!: HTMLInputElement;
  private hardness!: HTMLInputElement;
  private opacity!: HTMLInputElement;
  private sizeVal!: HTMLElement;
  private hardnessVal!: HTMLElement;
  private opacityVal!: HTMLElement;
  private swatch!: HTMLElement;
  private pressureSel!: HTMLSelectElement;
  private curveSel!: HTMLSelectElement;
  private tipSel!: HTMLSelectElement;

  constructor(private rootEl: HTMLElement, private app: App) {
    this.build();
    this.render();
  }

  private build(): void {
    this.rootEl.innerHTML = "";
    this.rootEl.className = "panel";
    this.rootEl.appendChild(h("div", "panel-head", t("panel.brush")));

    const mk = (labelKey: string, min: string, max: string, step: string, val: number): [HTMLInputElement, HTMLElement] => {
      const row = h("div", "brush-row");
      const lab = h("span", "brush-label", t(labelKey));
      const input = document.createElement("input");
      input.type = "range";
      input.min = min;
      input.max = max;
      input.step = step;
      input.value = String(val);
      const v = h("span", "brush-value", String(val));
      row.append(lab, v, input);
      this.rootEl.appendChild(row);
      return [input, v];
    };

    const s = this.app.state;
    [this.size, this.sizeVal] = mk("brush.size", "1", "500", "1", s.brushSize);
    [this.hardness, this.hardnessVal] = mk("brush.hardness", "0", "100", "1", Math.round(s.brushHardness * 100));
    [this.opacity, this.opacityVal] = mk("brush.opacity", "0", "100", "1", Math.round(s.brushOpacity * 100));

    this.size.addEventListener("input", () => {
      s.brushSize = Number(this.size.value);
      this.sizeVal.textContent = this.size.value;
    });
    this.hardness.addEventListener("input", () => {
      s.brushHardness = Number(this.hardness.value) / 100;
      this.hardnessVal.textContent = this.hardness.value + "%";
    });
    this.opacity.addEventListener("input", () => {
      s.brushOpacity = Number(this.opacity.value) / 100;
      this.opacityVal.textContent = this.opacity.value + "%";
    });

    const row = h("div", "brush-row");
    row.append(h("span", "brush-label", t("brush.color")));
    this.swatch = h("span", "color-swatch");
    row.appendChild(this.swatch);
    this.rootEl.appendChild(row);

    // 压感模式
    const pRow = h("div", "brush-row");
    pRow.append(h("span", "brush-label", t("brush.pressure")));
    this.pressureSel = document.createElement("select");
    const pOpts: [string, string][] = [
      ["both", "pressure.both"],
      ["size", "pressure.size"],
      ["opacity", "pressure.opacity"],
      ["off", "pressure.off"],
    ];
    for (const [v, key] of pOpts) {
      const o = document.createElement("option");
      o.value = v;
      o.textContent = t(key);
      this.pressureSel.appendChild(o);
    }
    this.pressureSel.addEventListener("change", () => {
      const v = this.pressureSel.value;
      this.app.state.brushPressureSize = v === "both" || v === "size";
      this.app.state.brushPressureOpacity = v === "both" || v === "opacity";
    });
    pRow.appendChild(this.pressureSel);
    this.rootEl.appendChild(pRow);

    // 压感曲线
    const cRow = h("div", "brush-row");
    cRow.append(h("span", "brush-label", t("brush.curve")));
    const curveSel = document.createElement("select");
    const curveOpts: [string, string][] = [
      ["linear", "curve.linear"],
      ["soft", "curve.soft"],
      ["hard", "curve.hard"],
    ];
    for (const [v, key] of curveOpts) {
      const o = document.createElement("option");
      o.value = v;
      o.textContent = t(key);
      curveSel.appendChild(o);
    }
    curveSel.addEventListener("change", () => {
      this.app.state.brushPressureCurve =
        curveSel.value === "soft" ? 1 : curveSel.value === "hard" ? 2 : 0;
    });
    this.curveSel = curveSel;
    cRow.appendChild(curveSel);
    this.rootEl.appendChild(cRow);

    // 笔尖类型
    const tRow = h("div", "brush-row");
    tRow.append(h("span", "brush-label", t("brush.tip")));
    const tipSel = document.createElement("select");
    const tipOpts: [string, string][] = [
      ["round", "tip.round"],
      ["square", "tip.square"],
      ["pencil", "tip.pencil"],
      ["airbrush", "tip.airbrush"],
      ["custom", "tip.custom"],
    ];
    for (const [v, key] of tipOpts) {
      const o = document.createElement("option");
      o.value = v;
      o.textContent = t(key);
      tipSel.appendChild(o);
    }
    tipSel.addEventListener("change", () => {
      const map: Record<string, number> = { round: 0, square: 1, pencil: 2, airbrush: 3, custom: 4 };
      this.app.state.brushTip = (map[tipSel.value] ?? 0) as 0 | 1 | 2 | 3 | 4;
    });
    this.tipSel = tipSel;
    tRow.appendChild(tipSel);
    this.rootEl.appendChild(tRow);

    // 导入自定义笔触
    const impBtn = h("button", "icon-btn wide", t("brush.importTip"));
    impBtn.addEventListener("click", () => void this.app.importBrushTip());
    this.rootEl.appendChild(impBtn);
  }

  render(): void {
    const s = this.app.state;
    this.size.value = String(s.brushSize);
    this.sizeVal.textContent = String(Math.round(s.brushSize));
    this.hardness.value = String(Math.round(s.brushHardness * 100));
    this.hardnessVal.textContent = Math.round(s.brushHardness * 100) + "%";
    this.opacity.value = String(Math.round(s.brushOpacity * 100));
    this.opacityVal.textContent = Math.round(s.brushOpacity * 100) + "%";
    this.swatch.style.background = s.fg;
    this.pressureSel.value = s.brushPressureSize
      ? s.brushPressureOpacity
        ? "both"
        : "size"
      : s.brushPressureOpacity
        ? "opacity"
        : "off";
    this.curveSel.value =
      s.brushPressureCurve === 1 ? "soft" : s.brushPressureCurve === 2 ? "hard" : "linear";
    const tipMap = ["round", "square", "pencil", "airbrush", "custom"];
    this.tipSel.value = tipMap[s.brushTip] ?? "round";
  }
}

// ================= 颜色面板 =================

function hexToHsv(hex: string): { h: number; s: number; v: number } {
  const [r, g, b] = hexToRgb(hex).map((v) => v / 255);
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const d = max - min;
  let h = 0;
  if (d > 0) {
    if (max === r) h = ((g - b) / d) % 6;
    else if (max === g) h = (b - r) / d + 2;
    else h = (r - g) / d + 4;
    h *= 60;
    if (h < 0) h += 360;
  }
  return { h, s: max === 0 ? 0 : d / max, v: max };
}

function hsvToHex(h: number, s: number, v: number): string {
  const c = v * s;
  const x = c * (1 - Math.abs(((h / 60) % 2) - 1));
  const m = v - c;
  let [r, g, b] = [0, 0, 0];
  if (h < 60) [r, g, b] = [c, x, 0];
  else if (h < 120) [r, g, b] = [x, c, 0];
  else if (h < 180) [r, g, b] = [0, c, x];
  else if (h < 240) [r, g, b] = [0, x, c];
  else if (h < 300) [r, g, b] = [x, 0, c];
  else [r, g, b] = [c, 0, x];
  return rgbToHex(Math.round((r + m) * 255), Math.round((g + m) * 255), Math.round((b + m) * 255));
}

export class ColorPanel {
  private fgEl!: HTMLElement;
  private bgEl!: HTMLElement;
  private hue!: HTMLInputElement;
  private hexInput!: HTMLInputElement;
  private svCanvas!: HTMLCanvasElement;
  private rgbInputs: HTMLInputElement[] = [];

  constructor(private rootEl: HTMLElement, private app: App) {
    this.build();
    this.render();
  }

  private build(): void {
    this.rootEl.innerHTML = "";
    this.rootEl.className = "panel";
    this.rootEl.appendChild(h("div", "panel-head", t("panel.color")));

    const swatches = h("div", "swatches");
    this.bgEl = h("div", "swatch bg");
    this.fgEl = h("div", "swatch fg");
    this.bgEl.title = t("color.bg");
    this.fgEl.title = t("color.fg");
    this.fgEl.addEventListener("click", () => this.pick("fg"));
    this.bgEl.addEventListener("click", () => this.pick("bg"));
    const swap = h("button", "icon-btn", "⇄");
    swap.title = t("color.swap");
    swap.addEventListener("click", () => {
      const s = this.app.state;
      [s.fg, s.bg] = [s.bg, s.fg];
      this.render();
    });
    swatches.append(this.bgEl, this.fgEl, swap);
    this.rootEl.appendChild(swatches);

    this.svCanvas = document.createElement("canvas");
    this.svCanvas.className = "sv-canvas";
    this.svCanvas.width = 200;
    this.svCanvas.height = 120;
    this.rootEl.appendChild(this.svCanvas);

    this.hue = document.createElement("input");
    this.hue.type = "range";
    this.hue.min = "0";
    this.hue.max = "360";
    this.hue.className = "hue-slider";
    this.rootEl.appendChild(this.hue);

    const hexRow = h("div", "hex-row");
    hexRow.append(h("span", "brush-label", "HEX"));
    this.hexInput = document.createElement("input");
    this.hexInput.type = "text";
    this.hexInput.className = "hex-input";
    hexRow.appendChild(this.hexInput);
    this.rootEl.appendChild(hexRow);

    // RGB 数字输入
    const rgbRow = h("div", "hex-row");
    rgbRow.append(h("span", "brush-label", "RGB"));
    const chs = ["R", "G", "B"] as const;
    chs.forEach((ch, ci) => {
      const inp = document.createElement("input");
      inp.type = "number";
      inp.min = "0";
      inp.max = "255";
      inp.className = "rgb-input";
      inp.title = ch;
      inp.addEventListener("input", () => {
        const [r0, g0, b0] = hexToRgb(this.app.state.fg);
        const v = Math.min(255, Math.max(0, Number(inp.value) || 0));
        const c = ci === 0 ? [v, g0, b0] : ci === 1 ? [r0, v, b0] : [r0, g0, v];
        this.app.state.fg = rgbToHex(c[0], c[1], c[2]);
        this.render();
      });
      this.rgbInputs.push(inp);
      rgbRow.appendChild(inp);
    });
    this.rootEl.appendChild(rgbRow);

    // 预设色板
    const prRow = h("div", "swatch-row");
    const presets = [
      "#1e90ff", "#ff4757", "#2ed573", "#ffa502", "#a55eea", "#ff6b81",
      "#70a1ff", "#7bed9f", "#eccc68", "#2f3542", "#ffffff", "#111111",
    ];
    for (const c of presets) {
      const chip = h("div", "preset-chip");
      chip.style.background = c;
      chip.title = c;
      chip.addEventListener("click", () => {
        this.app.state.fg = c;
        this.render();
      });
      prRow.appendChild(chip);
    }
    this.rootEl.appendChild(prRow);

    const dragging = { active: false };
    const setFromSV = (e: PointerEvent) => {
      const r = this.svCanvas.getBoundingClientRect();
      const x = (e.clientX - r.left) / r.width;
      const y = (e.clientY - r.top) / r.height;
      const s = Math.min(1, Math.max(0, x));
      const v = 1 - Math.min(1, Math.max(0, y));
      const { h } = hexToHsv(this.app.state.fg);
      this.app.state.fg = hsvToHex(h, s, v);
      this.render();
    };
    this.svCanvas.addEventListener("pointerdown", (e) => {
      if (e.pointerType !== "mouse") e.preventDefault();
      dragging.active = true;
      this.svCanvas.setPointerCapture(e.pointerId);
      setFromSV(e);
    });
    this.svCanvas.addEventListener("pointermove", (e) => {
      if (!dragging.active) return;
      // 兜底：笔/触摸已抬起但没收到 pointerup → 立即停止
      if (e.pointerType !== "mouse" && e.buttons === 0) {
        dragging.active = false;
        return;
      }
      setFromSV(e);
    });
    this.svCanvas.addEventListener("pointerup", () => (dragging.active = false));
    this.svCanvas.addEventListener("pointercancel", () => (dragging.active = false));

    this.hue.addEventListener("input", () => {
      const { s, v } = hexToHsv(this.app.state.fg);
      this.app.state.fg = hsvToHex(Number(this.hue.value), s, v);
      this.render();
    });

    this.hexInput.addEventListener("input", () => {
      const m = /^#?[0-9a-fA-F]{6}$/.exec(this.hexInput.value.trim());
      if (m) {
        this.app.state.fg = "#" + m[0].replace(/^#/, "").toLowerCase();
        this.render();
      }
    });
  }

  private pick(which: "fg" | "bg"): void {
    // 当前选中色通过输入框修改前景色；MVP 中前景为编辑色
    void which;
  }

  render(): void {
    const s = this.app.state;
    this.fgEl.style.background = s.fg;
    this.bgEl.style.background = s.bg;
    const { h, s: sv, v } = hexToHsv(s.fg);
    this.hue.value = String(Math.round(h));
    this.hexInput.value = s.fg.replace(/^#/, "").toUpperCase();
    const [r, g, b] = hexToRgb(s.fg);
    if (this.rgbInputs.length === 3) {
      this.rgbInputs[0].value = String(r);
      this.rgbInputs[1].value = String(g);
      this.rgbInputs[2].value = String(b);
    }
    const ctx = this.svCanvas.getContext("2d")!;
    ctx.fillStyle = `hsl(${Math.round(h)}, 100%, 50%)`;
    ctx.fillRect(0, 0, this.svCanvas.width, this.svCanvas.height);
    const wg = ctx.createLinearGradient(0, 0, this.svCanvas.width, 0);
    wg.addColorStop(0, "#ffffff");
    wg.addColorStop(1, "rgba(255,255,255,0)");
    ctx.fillStyle = wg;
    ctx.fillRect(0, 0, this.svCanvas.width, this.svCanvas.height);
    const bg = ctx.createLinearGradient(0, 0, 0, this.svCanvas.height);
    bg.addColorStop(0, "rgba(0,0,0,0)");
    bg.addColorStop(1, "#000000");
    ctx.fillStyle = bg;
    ctx.fillRect(0, 0, this.svCanvas.width, this.svCanvas.height);
    // 标记
    ctx.beginPath();
    ctx.arc(sv * this.svCanvas.width, (1 - v) * this.svCanvas.height, 4, 0, Math.PI * 2);
    ctx.strokeStyle = v > 0.6 ? "#111" : "#fff";
    ctx.lineWidth = 2;
    ctx.stroke();
    this.app.refreshBrushUI();
  }
}

// ================= 历史面板 =================

export class HistoryPanel {
  private undoBtn!: HTMLButtonElement;
  private redoBtn!: HTMLButtonElement;
  private list!: HTMLDivElement;

  constructor(private rootEl: HTMLElement, private app: App) {
    this.build();
    this.render();
  }

  private build(): void {
    this.rootEl.innerHTML = "";
    this.rootEl.className = "panel";
    this.rootEl.appendChild(h("div", "panel-head", t("panel.history")));
    const btns = h("div", "panel-btns");
    this.undoBtn = h("button", "icon-btn", "↶") as HTMLButtonElement;
    this.undoBtn.title = t("hist.undo");
    this.undoBtn.addEventListener("click", () => {
      if (this.app.engine.historyUndo()) this.app.refresh();
    });
    this.redoBtn = h("button", "icon-btn", "↷") as HTMLButtonElement;
    this.redoBtn.title = t("hist.redo");
    this.redoBtn.addEventListener("click", () => {
      if (this.app.engine.historyRedo()) this.app.refresh();
    });
    btns.append(this.undoBtn, this.redoBtn);
    this.list = h("div", "history-list") as HTMLDivElement;
    this.rootEl.append(btns, this.list);
  }

  render(): void {
    const eng = this.app.engine;
    this.undoBtn.disabled = !eng.historyCanUndo();
    this.redoBtn.disabled = !eng.historyCanRedo();
    const depth = eng.historyUndoDepth();
    this.list.innerHTML = "";
    if (depth === 0) {
      this.list.appendChild(h("div", "history-empty", t("hist.empty")));
      return;
    }
    for (let j = 0; j < depth; j++) {
      const item = h("button", "history-item", eng.historyUndoLabel(depth - 1 - j) || `#${depth - j}`);
      const target = depth - j;
      item.addEventListener("click", () => {
        eng.historyGoto(target);
        this.app.refresh();
      });
      this.list.appendChild(item);
    }
  }
}

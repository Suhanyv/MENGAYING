// 导航器面板：全图缩略 + 视口框，点击/拖动定位

import type { App } from "../app";
import { t } from "../i18n";

export class NavigatorPanel {
  private cv: HTMLCanvasElement;
  private thumb: HTMLCanvasElement | null = null;

  constructor(private rootEl: HTMLElement, private app: App) {
    this.rootEl.innerHTML = "";
    this.rootEl.className = "panel";
    const head = document.createElement("div");
    head.className = "panel-head";
    head.textContent = t("nav.title");
    this.cv = document.createElement("canvas");
    this.cv.className = "nav-canvas";
    this.cv.width = 200;
    this.cv.height = 120;
    this.rootEl.append(head, this.cv);
    this.bind();
  }

  setThumb(c: HTMLCanvasElement | null): void {
    this.thumb = c;
  }

  private bind(): void {
    let on = false;
    this.cv.addEventListener("pointerdown", (e) => {
      on = true;
      this.cv.setPointerCapture(e.pointerId);
      this.panTo(e);
    });
    this.cv.addEventListener("pointermove", (e) => {
      if (on) this.panTo(e);
    });
    this.cv.addEventListener("pointerup", () => (on = false));
  }

  private panTo(e: PointerEvent): void {
    const r = this.cv.getBoundingClientRect();
    const fx = (e.clientX - r.left) / r.width;
    const fy = (e.clientY - r.top) / r.height;
    const vp = this.app.viewport;
    vp.offsetX = vp.canvasW / 2 - fx * vp.docW * vp.scale;
    vp.offsetY = vp.canvasH / 2 - fy * vp.docH * vp.scale;
    vp.clampPan();
  }

  render(): void {
    const ctx = this.cv.getContext("2d")!;
    const W = this.cv.width;
    const H = this.cv.height;
    ctx.clearRect(0, 0, W, H);
    if (!this.thumb) return;
    const tw = this.thumb.width;
    const th = this.thumb.height;
    if (!tw || !th) return;
    const s = Math.min(W / tw, H / th);
    const dw = tw * s;
    const dh = th * s;
    const ox = (W - dw) / 2;
    const oy = (H - dh) / 2;
    ctx.imageSmoothingQuality = "high";
    ctx.drawImage(this.thumb, ox, oy, dw, dh);
    // 视口框
    const vp = this.app.viewport;
    const k = s / vp.scale;
    const vx = ox - vp.offsetX * k;
    const vy = oy - vp.offsetY * k;
    const vw = vp.canvasW * k;
    const vh = vp.canvasH * k;
    ctx.strokeStyle = "#ff5fa2";
    ctx.lineWidth = 1.5;
    ctx.strokeRect(vx, vy, vw, vh);
  }
}

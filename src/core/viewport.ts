// 视口：平移/缩放变换（文档像素空间 ↔ 画布屏幕空间）

export interface Vec2 {
  x: number;
  y: number;
}

export class Viewport {
  scale = 1;
  offsetX = 0;
  offsetY = 0;
  canvasW = 0;
  canvasH = 0;

  constructor(public docW = 0, public docH = 0) {}

  resizeCanvas(w: number, h: number): void {
    this.canvasW = w;
    this.canvasH = h;
  }

  setDocSize(w: number, h: number): void {
    this.docW = w;
    this.docH = h;
  }

  /** 居中显示文档 */
  center(): void {
    this.offsetX = (this.canvasW - this.docW * this.scale) / 2;
    this.offsetY = (this.canvasH - this.docH * this.scale) / 2;
  }

  /** 适应窗口 */
  fit(): void {
    const s = Math.min(this.canvasW / this.docW, this.canvasH / this.docH) * 0.95;
    this.scale = Math.min(64, Math.max(0.02, s));
    this.center();
  }

  screenToDoc(sx: number, sy: number): Vec2 {
    return {
      x: (sx - this.offsetX) / this.scale,
      y: (sy - this.offsetY) / this.scale,
    };
  }

  docToScreen(dx: number, dy: number): Vec2 {
    return {
      x: dx * this.scale + this.offsetX,
      y: dy * this.scale + this.offsetY,
    };
  }

  /** 文档在屏幕上的矩形 */
  docRect(): { x: number; y: number; w: number; h: number } {
    return {
      x: this.offsetX,
      y: this.offsetY,
      w: this.docW * this.scale,
      h: this.docH * this.scale,
    };
  }

  /** 以屏幕点 (sx, sy) 为锚缩放 */
  zoomAt(sx: number, sy: number, factor: number): void {
    const old = this.scale;
    const next = Math.min(64, Math.max(0.02, old * factor));
    const k = next / old;
    this.offsetX = sx - (sx - this.offsetX) * k;
    this.offsetY = sy - (sy - this.offsetY) * k;
    this.scale = next;
  }

  panBy(dx: number, dy: number): void {
    this.offsetX += dx;
    this.offsetY += dy;
  }

  /** 限制平移，避免文档完全滑出视野 */
  clampPan(): void {
    const r = this.docRect();
    const m = 40;
    const minX = m - r.w;
    const minY = m - r.h;
    const maxX = this.canvasW - m;
    const maxY = this.canvasH - m;
    this.offsetX = Math.min(maxX, Math.max(minX, this.offsetX));
    this.offsetY = Math.min(maxY, Math.max(minY, this.offsetY));
  }
}

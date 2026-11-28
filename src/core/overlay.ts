// 覆盖层（2D Canvas）：蚂蚁线、工具预览

export class Overlay {
  readonly canvas: HTMLCanvasElement;
  readonly ctx: CanvasRenderingContext2D;
  private edgeCanvas: HTMLCanvasElement | null = null;
  private patCanvas: HTMLCanvasElement | null = null;

  constructor(canvas: HTMLCanvasElement) {
    this.canvas = canvas;
    this.ctx = canvas.getContext("2d")!;
  }

  resize(w: number, h: number, dpr: number): void {
    this.canvas.width = Math.max(1, Math.round(w * dpr));
    this.canvas.height = Math.max(1, Math.round(h * dpr));
    this.canvas.style.width = w + "px";
    this.canvas.style.height = h + "px";
    this.ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  }

  /** 更新选区掩码并计算边缘（蚂蚁线轮廓） */
  setSelectionMask(mask: Uint8Array | null, w: number, h: number): void {
    if (!mask || mask.length === 0 || mask.length !== w * h) {
      this.edgeCanvas = null;
      return;
    }
    const edge = new Uint8Array(w * h);
    for (let y = 0; y < h; y++) {
      const row = y * w;
      for (let x = 0; x < w; x++) {
        if (mask[row + x] === 0) continue;
        const nx = x > 0 && mask[row + x - 1] !== 0;
        const px = x < w - 1 && mask[row + x + 1] !== 0;
        const ny = y > 0 && mask[row - w + x] !== 0;
        const py = y < h - 1 && mask[row + w + x] !== 0;
        if (!(nx && px && ny && py)) edge[row + x] = 1;
      }
    }
    const c = document.createElement("canvas");
    c.width = w;
    c.height = h;
    const ictx = c.getContext("2d")!;
    const img = ictx.createImageData(w, h);
    for (let i = 0; i < w * h; i++) {
      img.data[i * 4 + 3] = edge[i] ? 255 : 0;
    }
    ictx.putImageData(img, 0, 0);
    this.edgeCanvas = c;
    // 8x8 黑白斜纹图案
    const pc = document.createElement("canvas");
    pc.width = 8;
    pc.height = 8;
    const pctx = pc.getContext("2d")!;
    pctx.fillStyle = "#ffffff";
    pctx.fillRect(0, 0, 8, 8);
    pctx.strokeStyle = "#000000";
    pctx.lineWidth = 2;
    pctx.beginPath();
    pctx.moveTo(-1, 9);
    pctx.lineTo(9, -1);
    pctx.moveTo(-1, 1);
    pctx.lineTo(1, -1);
    pctx.moveTo(7, 9);
    pctx.lineTo(9, 7);
    pctx.stroke();
    this.patCanvas = pc;
  }

  clearSelection(): void {
    this.edgeCanvas = null;
  }

  get hasSelection(): boolean {
    return this.edgeCanvas !== null;
  }

  clear(): void {
    this.ctx.clearRect(0, 0, this.canvas.width, this.canvas.height);
  }

  /** 在屏幕矩形内绘制动画蚂蚁线 */
  drawAnts(rect: { x: number; y: number; w: number; h: number }, time: number): void {
    if (!this.edgeCanvas || !this.patCanvas) return;
    const { ctx } = this;
    const shift = (time * 0.02) % 8;
    ctx.save();
    ctx.beginPath();
    ctx.rect(rect.x, rect.y, rect.w, rect.h);
    ctx.clip();
    ctx.drawImage(this.edgeCanvas, rect.x, rect.y, rect.w, rect.h);
    ctx.globalCompositeOperation = "source-in";
    ctx.translate(-shift, 0);
    ctx.fillStyle = ctx.createPattern(this.patCanvas, "repeat")!;
    ctx.fillRect(rect.x - 16, rect.y, rect.w + 32, rect.h);
    ctx.restore();
  }
}

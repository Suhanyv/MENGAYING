// 覆盖层（2D Canvas）：矢量蚂蚁线（marching squares 提取轮廓，任意缩放平滑）、工具预览

export class Overlay {
  readonly canvas: HTMLCanvasElement;
  readonly ctx: CanvasRenderingContext2D;
  private contour: number[] | null = null;
  private maskW = 0;
  private maskH = 0;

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

  /** 更新选区掩码：计算边缘并用 marching squares 提取矢量轮廓 */
  setSelectionMask(mask: Uint8Array | null, w: number, h: number): void {
    if (!mask || mask.length === 0 || mask.length !== w * h) {
      this.contour = null;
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
    this.maskW = w;
    this.maskH = h;
    this.contour = this.buildContour(edge, w, h);
  }

  clearSelection(): void {
    this.contour = null;
  }

  get hasSelection(): boolean {
    return this.contour !== null;
  }

  /** marching squares：边缘掩码 → 轮廓线段（文档坐标） */
  private buildContour(edge: Uint8Array, w: number, h: number): number[] {
    const segs: number[] = [];
    const at = (x: number, y: number) =>
      x >= 0 && y >= 0 && x < w && y < h && edge[y * w + x] ? 1 : 0;
    // 顶点：0=左上(x,y) 1=右上(x+1,y) 2=右下(x+1,y+1) 3=左下(x,y+1)
    const vx = (i: number, x: number) => (i === 0 || i === 3 ? x : x + 1);
    const vy = (i: number, y: number) => (i === 0 || i === 1 ? y : y + 1);
    const E = (a: number, b: number, x: number, y: number) => {
      segs.push((vx(a, x) + vx(b, x)) / 2, (vy(a, y) + vy(b, y)) / 2);
    };
    for (let y = 0; y < h; y++) {
      for (let x = 0; x < w; x++) {
        const c = at(x, y) | (at(x + 1, y) << 1) | (at(x + 1, y + 1) << 2) | (at(x, y + 1) << 3);
        if (c === 0 || c === 15) continue;
        switch (c) {
          case 1:
          case 14:
            E(0, 1, x, y);
            E(0, 3, x, y);
            break;
          case 2:
          case 13:
            E(0, 1, x, y);
            E(1, 2, x, y);
            break;
          case 3:
          case 12:
            E(0, 3, x, y);
            E(1, 2, x, y);
            break;
          case 4:
          case 11:
            E(1, 2, x, y);
            E(2, 3, x, y);
            break;
          case 6:
          case 9:
            E(0, 1, x, y);
            E(2, 3, x, y);
            break;
          case 7:
          case 8:
            E(0, 3, x, y);
            E(2, 3, x, y);
            break;
          case 5:
          case 10:
            E(0, 3, x, y);
            E(0, 1, x, y);
            E(1, 2, x, y);
            E(2, 3, x, y);
            break;
        }
      }
    }
    return segs;
  }

  clear(): void {
    this.ctx.clearRect(0, 0, this.canvas.width, this.canvas.height);
  }

  /** 在屏幕矩形内绘制动画蚂蚁线（矢量轮廓，任意缩放平滑） */
  drawAnts(rect: { x: number; y: number; w: number; h: number }, time: number): void {
    if (!this.contour || this.contour.length === 0) return;
    const { ctx } = this;
    const s = rect.w / this.maskW;
    ctx.save();
    ctx.beginPath();
    ctx.rect(rect.x, rect.y, rect.w, rect.h);
    ctx.clip();
    ctx.translate(rect.x, rect.y);
    ctx.scale(s, s);
    // 两遍：黑色底 + 白色虚线（滚动动画）
    ctx.lineWidth = 2.5 / s;
    ctx.strokeStyle = "rgba(0,0,0,0.75)";
    ctx.beginPath();
    for (let i = 0; i < this.contour.length; i += 4) {
      ctx.moveTo(this.contour[i], this.contour[i + 1]);
      ctx.lineTo(this.contour[i + 2], this.contour[i + 3]);
    }
    ctx.stroke();
    ctx.lineWidth = 1.1 / s;
    ctx.strokeStyle = "#ffffff";
    ctx.setLineDash([5 / s, 4 / s]);
    ctx.lineDashOffset = -((time * 0.03) % 1) * (9 / s);
    ctx.beginPath();
    for (let i = 0; i < this.contour.length; i += 4) {
      ctx.moveTo(this.contour[i], this.contour[i + 1]);
      ctx.lineTo(this.contour[i + 2], this.contour[i + 3]);
    }
    ctx.stroke();
    ctx.setLineDash([]);
    ctx.restore();
  }
}

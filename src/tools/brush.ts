// 画笔 / 橡皮擦工具（实时预览笔迹）

import { Tool, pressureOf, type AppLike } from "./tool";
import type { Vec2 } from "../core/viewport";

export class BrushTool extends Tool {
  readonly id: string = "brush";
  cursor = "none";
  protected drawing = false;
  protected pts: { x: number; y: number; pressure: number; tiltX: number; tiltY: number }[] = [];
  protected lastDoc: Vec2 = { x: -1e9, y: -1e9 };
  protected lastScreen: Vec2 = { x: -1e9, y: -1e9 };
  private airTimer = 0;
  private airPhase = 0;

  private startAirTimer(): void {
    window.clearInterval(this.airTimer);
    this.airTimer = window.setInterval(() => {
      if (!this.drawing || this.app.brushParams().tip !== 3) return;
      const last = this.pts[this.pts.length - 1];
      if (!last) return;
      // 原地持续喷涂：微小抖动避免零距离段被跳过
      const jx = this.airPhase++ % 2 === 0 ? 0.02 : -0.02;
      this.app.previewStroke(
        [{ x: last.x + jx, y: last.y, pressure: last.pressure, tiltX: last.tiltX, tiltY: last.tiltY }],
        false,
      );
    }, 60);
  }

  private stopAirTimer(): void {
    window.clearInterval(this.airTimer);
    this.airTimer = 0;
  }

  onPointerDown(e: PointerEvent, doc: Vec2, screen: Vec2): void {
    // 0=左键/笔尖，1=中键，5=笔尾橡皮
    if (e.button !== 0 && e.button !== 1 && e.button !== 5) return;
    this.drawing = true;
    const tiltX = e.pointerType === "pen" ? e.tiltX : 0;
    const tiltY = e.pointerType === "pen" ? e.tiltY : 0;
    this.pts = [{ x: doc.x, y: doc.y, pressure: pressureOf(e), tiltX, tiltY }];
    this.lastDoc = doc;
    this.lastScreen = screen;
    this.app.beginStroke();
    // 立即画出起点
    this.app.previewStroke(this.pts, true);
    if (this.app.brushParams().tip === 3) this.startAirTimer();
  }

  onPointerMove(e: PointerEvent, doc: Vec2, screen: Vec2): void {
    this.lastDoc = doc;
    this.lastScreen = screen;
    if (!this.drawing) return;
    // 兜底：按键已松开却没收到 pointerup（驱动/手势异常）→ 强制收笔
    if (e.buttons === 0) {
      this.drawing = false;
      this.app.endStroke();
      this.pts = [];
      return;
    }
    const prev = this.pts[this.pts.length - 1];
    const dx = doc.x - prev.x;
    const dy = doc.y - prev.y;
    if (dx * dx + dy * dy < 0.25) {
      // 距离过近：只更新压力与倾斜
      prev.pressure = Math.max(prev.pressure, pressureOf(e));
      if (e.pointerType === "pen") {
        prev.tiltX = e.tiltX;
        prev.tiltY = e.tiltY;
      }
      return;
    }
    const tiltX = e.pointerType === "pen" ? e.tiltX : 0;
    const tiltY = e.pointerType === "pen" ? e.tiltY : 0;
    this.pts.push({ x: doc.x, y: doc.y, pressure: pressureOf(e), tiltX, tiltY });
    this.app.previewStroke([this.pts[this.pts.length - 1]], false);
  }

  onPointerUp(_e: PointerEvent, _doc: Vec2, _screen: Vec2): void {
    if (!this.drawing) return;
    this.drawing = false;
    this.stopAirTimer();
    this.app.endStroke();
    this.pts = [];
  }

  onKeyDown(e: KeyboardEvent): boolean {
    if (e.key === "Escape" && this.drawing) {
      this.drawing = false;
      this.stopAirTimer();
      this.app.cancelStroke();
      this.pts = [];
      return true;
    }
    return false;
  }

  drawPreview(g: CanvasRenderingContext2D): void {
    if (this.lastScreen.x < -1e8) return;
    const p = this.app.brushParams();
    // 缩小时保持最小可见半径
    const r = Math.max(3, (p.size / 2) * this.app.viewport.scale);
    if (p.tip === 1) {
      // 方形笔尖
      g.strokeStyle = "rgba(255,255,255,0.9)";
      g.lineWidth = 1;
      g.strokeRect(this.lastScreen.x - r, this.lastScreen.y - r, r * 2, r * 2);
      g.strokeStyle = "rgba(0,0,0,0.7)";
      g.strokeRect(this.lastScreen.x - r + 1, this.lastScreen.y - r + 1, r * 2 - 2, r * 2 - 2);
      return;
    }
    if (p.tip === 3) {
      // 喷枪：双层圆
      g.beginPath();
      g.arc(this.lastScreen.x, this.lastScreen.y, r, 0, Math.PI * 2);
      g.strokeStyle = "rgba(255,255,255,0.9)";
      g.lineWidth = 1;
      g.stroke();
      g.beginPath();
      g.arc(this.lastScreen.x, this.lastScreen.y, r * 0.45, 0, Math.PI * 2);
      g.strokeStyle = "rgba(0,0,0,0.7)";
      g.stroke();
      return;
    }
    g.beginPath();
    g.arc(this.lastScreen.x, this.lastScreen.y, r, 0, Math.PI * 2);
    g.strokeStyle = "rgba(255,255,255,0.9)";
    g.lineWidth = 1;
    g.setLineDash([]);
    g.stroke();
    g.beginPath();
    g.arc(this.lastScreen.x, this.lastScreen.y, Math.max(0.25, r - 1), 0, Math.PI * 2);
    g.strokeStyle = "rgba(0,0,0,0.7)";
    g.stroke();
    // 硬度内圈
    const hr = r * p.hardness;
    if (hr > 1) {
      g.beginPath();
      g.arc(this.lastScreen.x, this.lastScreen.y, hr, 0, Math.PI * 2);
      g.strokeStyle = "rgba(255,255,255,0.35)";
      g.stroke();
    }
  }
}

export class EraserTool extends BrushTool {
  readonly id = "eraser";
}

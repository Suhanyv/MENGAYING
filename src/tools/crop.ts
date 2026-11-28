// 裁剪工具：拖动框选裁剪区域，Enter 确认，Esc 取消

import { Tool } from "./tool";
import type { Vec2 } from "../core/viewport";

export class CropTool extends Tool {
  readonly id = "crop";
  cursor = "crosshair";
  private dragging = false;
  private a: Vec2 | null = null;
  private b: Vec2 | null = null;
  private aScreen: Vec2 | null = null;
  private bScreen: Vec2 | null = null;

  onPointerDown(e: PointerEvent, doc: Vec2, screen: Vec2): void {
    if (e.button !== 0) return;
    this.dragging = true;
    this.a = doc;
    this.b = doc;
    this.aScreen = screen;
    this.bScreen = screen;
  }

  onPointerMove(_e: PointerEvent, doc: Vec2, screen: Vec2): void {
    if (!this.dragging) return;
    this.b = doc;
    this.bScreen = screen;
  }

  onPointerUp(): void {
    this.dragging = false;
  }

  onKeyDown(e: KeyboardEvent): boolean {
    if (e.key === "Enter" && this.a && this.b) {
      this.app.cropTo(this.a, this.b);
      this.clear();
      return true;
    }
    if (e.key === "Escape") {
      this.clear();
      return true;
    }
    return false;
  }

  private clear(): void {
    this.dragging = false;
    this.a = null;
    this.b = null;
    this.aScreen = null;
    this.bScreen = null;
  }

  drawPreview(g: CanvasRenderingContext2D): void {
    if (!this.a || !this.b || !this.aScreen || !this.bScreen) return;
    const x = Math.min(this.aScreen.x, this.bScreen.x);
    const y = Math.min(this.aScreen.y, this.bScreen.y);
    const w = Math.abs(this.bScreen.x - this.aScreen.x);
    const h = Math.abs(this.bScreen.y - this.aScreen.y);
    // 暗化区域外
    const cw = g.canvas.width;
    const ch = g.canvas.height;
    g.save();
    g.fillStyle = "rgba(0,0,0,0.45)";
    g.beginPath();
    g.rect(0, 0, cw, ch);
    g.rect(x, y, w, h);
    g.fill("evenodd");
    g.restore();
    // 三分构图线
    g.strokeStyle = "rgba(255,255,255,0.35)";
    g.lineWidth = 1;
    for (let i = 1; i <= 2; i++) {
      const lx = x + (w * i) / 3;
      const ly = y + (h * i) / 3;
      g.beginPath();
      g.moveTo(lx, y);
      g.lineTo(lx, y + h);
      g.moveTo(x, ly);
      g.lineTo(x + w, ly);
      g.stroke();
    }
    // 边框
    g.strokeStyle = "#ffffff";
    g.setLineDash([4, 3]);
    g.strokeRect(x, y, w, h);
    g.setLineDash([]);
  }
}

// 形状工具：直线/矩形/椭圆（拖动定义，Alt = 填充）

import { Tool } from "./tool";
import type { Vec2 } from "../core/viewport";

export class ShapeTool extends Tool {
  readonly id = "shape";
  cursor = "crosshair";
  private dragging = false;
  private a: Vec2 = { x: 0, y: 0 };
  private b: Vec2 = { x: 0, y: 0 };
  private aScreen: Vec2 = { x: 0, y: 0 };
  private bScreen: Vec2 = { x: 0, y: 0 };
  private fill = false;
  private kind: 0 | 1 | 2 = 1;

  onPointerDown(e: PointerEvent, doc: Vec2, screen: Vec2): void {
    if (e.button !== 0) return;
    this.dragging = true;
    this.fill = e.altKey;
    this.kind = this.app.shapeKind();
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

  onPointerUp(_e: PointerEvent): void {
    if (!this.dragging) return;
    this.dragging = false;
    this.app.shapeApply(this.kind, this.a, this.b, this.fill);
  }

  onKeyDown(e: KeyboardEvent): boolean {
    if (e.key === "Escape" && this.dragging) {
      this.dragging = false;
      return true;
    }
    return false;
  }

  drawPreview(g: CanvasRenderingContext2D): void {
    if (!this.dragging) return;
    const x = Math.min(this.aScreen.x, this.bScreen.x);
    const y = Math.min(this.aScreen.y, this.bScreen.y);
    const w = Math.abs(this.bScreen.x - this.aScreen.x);
    const h = Math.abs(this.bScreen.y - this.aScreen.y);
    g.strokeStyle = "#ffffff";
    g.lineWidth = 1;
    g.setLineDash([5, 4]);
    g.beginPath();
    if (this.kind === 0) {
      g.moveTo(this.aScreen.x, this.aScreen.y);
      g.lineTo(this.bScreen.x, this.bScreen.y);
    } else if (this.kind === 1) {
      g.rect(x, y, w, h);
    } else {
      g.ellipse(x + w / 2, y + h / 2, w / 2, h / 2, 0, 0, Math.PI * 2);
    }
    g.stroke();
    g.setLineDash([]);
  }
}

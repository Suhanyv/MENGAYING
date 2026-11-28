// 渐变工具：拖动定义渐变段（Alt = 径向）

import { Tool } from "./tool";
import type { Vec2 } from "../core/viewport";

export class GradientTool extends Tool {
  readonly id = "gradient";
  private dragging = false;
  private a: Vec2 = { x: 0, y: 0 };
  private b: Vec2 = { x: 0, y: 0 };
  private aScreen: Vec2 = { x: 0, y: 0 };
  private bScreen: Vec2 = { x: 0, y: 0 };
  private radial = false;

  onPointerDown(e: PointerEvent, doc: Vec2, screen: Vec2): void {
    if (e.button !== 0) return;
    this.dragging = true;
    this.radial = e.altKey;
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

  onPointerUp(_e: PointerEvent, _doc: Vec2): void {
    if (!this.dragging) return;
    this.dragging = false;
    this.app.gradientApply(this.a, this.b, this.radial);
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
    g.strokeStyle = "#ffffff";
    g.lineWidth = 1.5;
    g.setLineDash([5, 4]);
    g.beginPath();
    if (this.radial) {
      const r = Math.hypot(this.bScreen.x - this.aScreen.x, this.bScreen.y - this.aScreen.y);
      g.arc(this.aScreen.x, this.aScreen.y, r, 0, Math.PI * 2);
    } else {
      g.moveTo(this.aScreen.x, this.aScreen.y);
      g.lineTo(this.bScreen.x, this.bScreen.y);
    }
    g.stroke();
    g.setLineDash([]);
  }
}

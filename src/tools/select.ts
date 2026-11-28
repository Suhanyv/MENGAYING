// 选区工具：矩形选框、椭圆选框、套索

import { Tool, type AppLike } from "./tool";
import type { Vec2 } from "../core/viewport";

function dashedRect(g: CanvasRenderingContext2D, x: number, y: number, w: number, h: number): void {
  g.setLineDash([4, 3]);
  g.strokeRect(x, y, w, h);
  g.setLineDash([]);
}

function dashedEllipse(g: CanvasRenderingContext2D, x: number, y: number, w: number, h: number): void {
  g.setLineDash([4, 3]);
  g.beginPath();
  g.ellipse(x + w / 2, y + h / 2, Math.abs(w) / 2, Math.abs(h) / 2, 0, 0, Math.PI * 2);
  g.stroke();
  g.setLineDash([]);
}

class ShapeSelectTool extends Tool {
  readonly id: string = "rectSel";
  kind: 0 | 1 = 0;
  protected drag: Vec2 | null = null;
  protected cur: Vec2 | null = null;
  protected mode = 0;
  protected curScreen: Vec2 | null = null;
  protected dragScreen: Vec2 | null = null;

  onPointerDown(e: PointerEvent, doc: Vec2, screen: Vec2): void {
    if (e.button !== 0) return;
    this.mode = this.app.selModeFromEvent(e);
    this.drag = doc;
    this.cur = doc;
    this.dragScreen = screen;
    this.curScreen = screen;
  }

  onPointerMove(_e: PointerEvent, doc: Vec2, screen: Vec2): void {
    if (this.drag) {
      this.cur = doc;
      this.curScreen = screen;
    }
  }

  onPointerUp(_e: PointerEvent, _doc: Vec2, _screen: Vec2): void {
    if (this.drag && this.cur) {
      this.app.applySelShape(this.kind, this.drag, this.cur, this.mode);
    }
    this.drag = null;
    this.cur = null;
  }

  drawPreview(g: CanvasRenderingContext2D): void {
    if (!this.drag || !this.cur || !this.dragScreen || !this.curScreen) return;
    const x = Math.min(this.dragScreen.x, this.curScreen.x);
    const y = Math.min(this.dragScreen.y, this.curScreen.y);
    const w = Math.abs(this.curScreen.x - this.dragScreen.x);
    const h = Math.abs(this.curScreen.y - this.dragScreen.y);
    g.strokeStyle = "#ffffff";
    g.lineWidth = 1;
    if (this.kind === 0) dashedRect(g, x, y, w, h);
    else dashedEllipse(g, x, y, w, h);
  }
}

export class RectSelectTool extends ShapeSelectTool {
  readonly id = "rectSel";
  kind = 0 as const;
}

export class EllipseSelectTool extends ShapeSelectTool {
  readonly id = "ellipseSel";
  kind = 1 as const;
}

export class LassoTool extends Tool {
  readonly id = "lasso";
  protected pts: Vec2[] = [];
  protected screenPts: Vec2[] = [];
  protected drawing = false;
  protected mode = 0;

  onPointerDown(e: PointerEvent, doc: Vec2, screen: Vec2): void {
    if (e.button !== 0) return;
    if (!this.drawing) {
      this.drawing = true;
      this.mode = this.app.selModeFromEvent(e);
      this.pts = [doc];
      this.screenPts = [screen];
    } else {
      const last = this.pts[this.pts.length - 1];
      if (Math.abs(last.x - doc.x) > 1e-6 || Math.abs(last.y - doc.y) > 1e-6) {
        this.pts.push(doc);
        this.screenPts.push(screen);
      }
    }
  }

  onPointerMove(_e: PointerEvent, _doc: Vec2, _screen: Vec2): void {
    // 预览线到光标
    if (this.drawing) {
      this.preview = _doc;
      this.previewScreen = _screen;
    }
  }

  private preview: Vec2 | null = null;
  private previewScreen: Vec2 | null = null;

  onDblClick(_e: MouseEvent, _doc: Vec2, _screen: Vec2): void {
    this.finish();
  }

  onKeyDown(e: KeyboardEvent): boolean {
    if (e.key === "Enter" && this.drawing) {
      this.finish();
      return true;
    }
    if (e.key === "Escape" && this.drawing) {
      this.drawing = false;
      this.pts = [];
      this.preview = null;
      return true;
    }
    return false;
  }

  protected finish(): void {
    if (this.pts.length >= 3) {
      this.app.applySelLasso(this.pts, this.mode);
    }
    this.drawing = false;
    this.pts = [];
    this.preview = null;
  }

  onDeactivate(): void {
    this.drawing = false;
    this.pts = [];
  }

  drawPreview(g: CanvasRenderingContext2D): void {
    if (this.screenPts.length === 0 && !this.preview) return;
    g.strokeStyle = "#ffffff";
    g.lineWidth = 1;
    g.setLineDash([4, 3]);
    g.beginPath();
    const pts = this.screenPts;
    for (let i = 0; i < pts.length; i++) {
      if (i === 0) g.moveTo(pts[i].x, pts[i].y);
      else g.lineTo(pts[i].x, pts[i].y);
    }
    const target = this.previewScreen ?? this.screenPts[this.screenPts.length - 1];
    if (this.drawing && target) g.lineTo(target.x, target.y);
    if (this.drawing && this.screenPts.length > 1) g.closePath();
    g.stroke();
    g.setLineDash([]);
  }
}

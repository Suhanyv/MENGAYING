// 移动工具：拖动当前图层内容

import { Tool } from "./tool";
import type { Vec2 } from "../core/viewport";

export class MoveTool extends Tool {
  readonly id = "move";
  cursor = "move";
  private dragging = false;
  private start: Vec2 = { x: 0, y: 0 };
  private snapshot: Uint8Array | null = null;
  private lastIx = 0;
  private lastIy = 0;

  onPointerDown(e: PointerEvent, doc: Vec2): void {
    if (e.button !== 0) return;
    this.dragging = true;
    this.start = doc;
    this.snapshot = this.app.engine_getLayerRgba();
    this.lastIx = 0;
    this.lastIy = 0;
    this.app.beginStroke();
  }

  onPointerMove(_e: PointerEvent, doc: Vec2): void {
    if (!this.dragging || !this.snapshot) return;
    const ix = Math.round(doc.x - this.start.x);
    const iy = Math.round(doc.y - this.start.y);
    if (ix === this.lastIx && iy === this.lastIy) return;
    this.lastIx = ix;
    this.lastIy = iy;
    this.app.engine_shiftLayer(this.snapshot, ix, iy);
    this.app.requestRender();
  }

  onPointerUp(): void {
    if (!this.dragging) return;
    this.dragging = false;
    this.snapshot = null;
    this.app.endStroke("tool.move");
  }

  onKeyDown(e: KeyboardEvent): boolean {
    if (e.key === "Escape" && this.dragging) {
      this.dragging = false;
      const snap = this.snapshot;
      this.snapshot = null;
      // 回滚已移动的像素
      if (snap) this.app.engine_setLayerRgba(snap);
      this.app.cancelStroke();
      return true;
    }
    return false;
  }
}

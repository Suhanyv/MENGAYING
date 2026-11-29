// 移动工具：拖动当前图层内容（增量平移，整数像素搬移无损）

import { Tool } from "./tool";
import type { Vec2 } from "../core/viewport";

export class MoveTool extends Tool {
  readonly id = "move";
  cursor = "move";
  private dragging = false;
  private start: Vec2 = { x: 0, y: 0 };
  private lastIx = 0;
  private lastIy = 0;

  onPointerDown(e: PointerEvent, doc: Vec2): void {
    if (e.button !== 0) return;
    this.dragging = true;
    this.start = doc;
    this.lastIx = 0;
    this.lastIy = 0;
    this.app.beginStroke();
    // 准备复合拆分缓存（拖动期间每帧只合成 3 层）
    this.app.engine_ensureCompSplit();
  }

  onPointerMove(_e: PointerEvent, doc: Vec2): void {
    if (!this.dragging) return;
    const ix = Math.round(doc.x - this.start.x);
    const iy = Math.round(doc.y - this.start.y);
    const ddx = ix - this.lastIx;
    const ddy = iy - this.lastIy;
    if (ddx === 0 && ddy === 0) return;
    this.lastIx = ix;
    this.lastIy = iy;
    this.app.engine_translateDelta(ddx, ddy);
    this.app.requestRender();
  }

  onPointerUp(): void {
    if (!this.dragging) return;
    this.dragging = false;
    this.app.endStroke("tool.move");
  }

  onKeyDown(e: KeyboardEvent): boolean {
    if (e.key === "Escape" && this.dragging) {
      this.dragging = false;
      // 引擎从挂起快照回滚已移动的像素
      this.app.cancelStroke();
      return true;
    }
    return false;
  }
}

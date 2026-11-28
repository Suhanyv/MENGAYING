// 抓手 / 缩放工具

import { Tool } from "./tool";
import type { Vec2 } from "../core/viewport";

export class HandTool extends Tool {
  readonly id = "hand";
  cursor = "grab";
  private panning = false;
  private last: Vec2 = { x: 0, y: 0 };

  onPointerDown(e: PointerEvent, _doc: Vec2, screen: Vec2): void {
    if (e.button !== 0) return;
    this.panning = true;
    this.last = screen;
    this.cursor = "grabbing";
  }

  onPointerMove(_e: PointerEvent, _doc: Vec2, screen: Vec2): void {
    if (!this.panning) return;
    this.app.viewport.panBy(screen.x - this.last.x, screen.y - this.last.y);
    this.app.viewport.clampPan();
    this.last = screen;
  }

  onPointerUp(): void {
    this.panning = false;
    this.cursor = "grab";
  }
}

export class ZoomTool extends Tool {
  readonly id = "zoom";
  cursor = "zoom-in";

  onPointerDown(e: PointerEvent, doc: Vec2, screen: Vec2): void {
    if (e.button !== 0) return;
    const factor = e.altKey ? 1 / 1.25 : 1.25;
    this.app.viewport.zoomAt(screen.x, screen.y, factor);
    this.app.viewport.clampPan();
    void doc;
  }
}

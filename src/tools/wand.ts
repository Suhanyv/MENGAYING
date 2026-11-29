// 魔棒工具

import { Tool } from "./tool";
import type { Vec2 } from "../core/viewport";

export class WandTool extends Tool {
  readonly id = "wand";

  onPointerDown(e: PointerEvent, doc: Vec2): void {
    if (e.button !== 0) return;
    const mode = this.app.selModeFromEvent(e);
    // Shift = 非连续（全图同色）；Alt = 取样所有图层（合并图）
    const nonContiguous = e.shiftKey && !e.altKey;
    const sampleMerged = e.altKey;
    this.app.applySelWand(doc.x, doc.y, nonContiguous, sampleMerged, mode);
  }
}

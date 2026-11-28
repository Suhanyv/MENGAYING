// 油漆桶工具

import { Tool } from "./tool";
import type { Vec2 } from "../core/viewport";

export class BucketTool extends Tool {
  readonly id = "bucket";

  onPointerDown(e: PointerEvent, doc: Vec2): void {
    if (e.button !== 0) return;
    const contiguous = !e.shiftKey;
    this.app.bucketFillAt(doc.x, doc.y, contiguous);
  }
}

// 文本工具

import { Tool } from "./tool";
import type { Vec2 } from "../core/viewport";

export class TextTool extends Tool {
  readonly id = "text";
  cursor = "text";

  onPointerDown(e: PointerEvent, doc: Vec2): void {
    if (e.button !== 0) return;
    this.app.openTextEditor(doc.x, doc.y);
  }

  onDblClick(_e: MouseEvent, doc: Vec2): void {
    this.app.openTextEditor(doc.x, doc.y, true);
  }
}

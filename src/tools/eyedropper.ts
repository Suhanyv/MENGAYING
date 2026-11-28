// 吸管工具

import { Tool } from "./tool";
import type { Vec2 } from "../core/viewport";

export class EyedropperTool extends Tool {
  readonly id = "eyedropper";
  cursor = "copy";

  onPointerDown(e: PointerEvent, doc: Vec2): void {
    if (e.button !== 0 && e.button !== 2) return;
    const c = this.app.sampleColorAt(doc.x, doc.y);
    if (!c) return;
    const hex = "#" + c.map((v) => Math.round(v).toString(16).padStart(2, "0")).join("");
    if (e.altKey || e.button === 2) {
      this.app.state.bg = hex;
    } else {
      this.app.state.fg = hex;
    }
    this.app.commit("__nop__", () => {}); // 触发 UI 刷新
  }
}

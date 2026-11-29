// 工具基类与接口

import type { Vec2, Viewport } from "../core/viewport";
import type { Overlay } from "../core/overlay";
import type { BrushParams } from "../engine/bridge";

export interface AppLike {
  readonly viewport: Viewport;
  readonly overlay: Overlay;
  state: {
    fg: string;
    bg: string;
    brushSize: number;
    brushHardness: number;
    brushOpacity: number;
    wandTolerance: number;
    activeLayer: number;
  };
  brushParams(): BrushParams;
  beginStroke(): void;
  previewStroke(
    pts: { x: number; y: number; pressure: number; tiltX?: number; tiltY?: number }[],
    first: boolean,
  ): void;
  endStroke(label?: string): void;
  cancelStroke(): void;
  requestRender(): void;
  engine_getLayerRgba(): Uint8Array;
  engine_shiftLayer(snapshot: Uint8Array, dx: number, dy: number): void;
  engine_setLayerRgba(bytes: Uint8Array): void;
  engine_ensureCompSplit(): void;
  engine_translateDelta(dx: number, dy: number): void;
  bucketFillAt(x: number, y: number, contiguous: boolean): void;
  gradientApply(a: Vec2, b: Vec2, radial: boolean): void;
  cropTo(a: Vec2, b: Vec2): void;
  shapeKind(): 0 | 1 | 2;
  shapeApply(kind: 0 | 1 | 2, a: Vec2, b: Vec2, fill: boolean): void;
  commit(label: string, fn: () => void): void;
  commitLayer(label: string, fn: () => void): void;
  refreshSelection(): void;
  applySelShape(kind: 0 | 1, a: Vec2, b: Vec2, mode: number): void;
  applySelLasso(pts: Vec2[], mode: number): void;
  applySelWand(x: number, y: number, nonContiguous: boolean, sampleMerged: boolean, mode: number): void;
  getLayerThumbnail(idx: number): { w: number; h: number; data: Uint8Array };
  sampleColorAt(x: number, y: number): [number, number, number] | null;
  openTextEditor(x: number, y: number, editExisting?: boolean): void;
  selModeFromEvent(e: PointerEvent | KeyboardEvent): number;
}

export abstract class Tool {
  abstract readonly id: string;
  cursor = "crosshair";
  protected app: AppLike;

  constructor(app: AppLike) {
    this.app = app;
  }

  onActivate(): void {}
  onDeactivate(): void {}
  onPointerDown(_e: PointerEvent, _doc: Vec2, _screen: Vec2): void {}
  onPointerMove(_e: PointerEvent, _doc: Vec2, _screen: Vec2): void {}
  onPointerUp(_e: PointerEvent, _doc: Vec2, _screen: Vec2): void {}
  onDblClick(_e: MouseEvent, _doc: Vec2, _screen: Vec2): void {}
  drawPreview(_g: CanvasRenderingContext2D): void {}
  onKeyDown(_e: KeyboardEvent): boolean {
    return false;
  }
}

export function pressureOf(e: PointerEvent): number {
  if (e.pointerType === "mouse") return 1.0;
  const p = (e as PointerEvent).pressure;
  if (Number.isFinite(p) && p > 0) return Math.min(1, p);
  return 1.0;
}

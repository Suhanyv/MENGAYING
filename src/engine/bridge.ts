// WASM 引擎桥接：类型化的 ABI 封装

export interface WasmExports {
  memory: WebAssembly.Memory;
  mya_alloc(size: number): number;
  mya_free(ptr: number, size: number): void;
  mya_version(): number;
  mya_create(w: number, h: number, background: number): number;
  mya_create_from_image(ptr: number, len: number): number;
  mya_destroy(e: number): void;
  mya_doc_size(e: number, out: number): number;
  mya_layer_count(e: number): number;
  mya_add_layer(e: number, namePtr: number, nameLen: number): number;
  mya_add_text_layer(
    e: number, namePtr: number, nameLen: number, textPtr: number, textLen: number,
    familyPtr: number, familyLen: number, fontSize: number, color: number,
    x: number, y: number, pxPtr: number, pxLen: number, w: number, h: number,
  ): number;
  mya_update_text_layer(
    e: number, idx: number, textPtr: number, textLen: number,
    familyPtr: number, familyLen: number, fontSize: number, color: number,
    x: number, y: number, pxPtr: number, pxLen: number, w: number, h: number,
  ): number;
  mya_delete_layer(e: number, idx: number): number;
  mya_move_layer(e: number, from: number, to: number): number;
  mya_duplicate_layer(e: number, idx: number): number;
  mya_merge_down(e: number, idx: number): number;
  mya_flatten(e: number): number;
  mya_layer_visible(e: number, idx: number): number;
  mya_set_layer_visible(e: number, idx: number, v: number): number;
  mya_layer_opacity(e: number, idx: number): number;
  mya_set_layer_opacity(e: number, idx: number, o: number): number;
  mya_layer_blend(e: number, idx: number): number;
  mya_set_layer_blend(e: number, idx: number, b: number): number;
  mya_set_layer_name(e: number, idx: number, namePtr: number, nameLen: number): number;
  mya_layer_name(e: number, idx: number, out: number): number;
  mya_layer_is_text(e: number, idx: number): number;
  mya_layer_text_meta(e: number, idx: number, out: number): number;
  mya_get_layer_rgba(e: number, idx: number, out: number): number;
  mya_set_layer_rgba(e: number, idx: number, ptr: number, len: number): number;
  mya_clear_layer(e: number, idx: number): number;
  mya_layer_thumbnail(e: number, idx: number, maxSide: number, out: number): number;
  mya_composite(e: number, out: number): number;
  mya_brush_stroke(
    e: number, idx: number, ptsPtr: number, ptsCount: number,
    size: number, hardness: number, opacity: number, color: number, erase: number,
    pressureSize: number, pressureOpacity: number, pressureCurve: number, tip: number,
  ): number;
  mya_brush_begin(
    e: number, idx: number, ptsPtr: number, ptsCount: number,
    size: number, hardness: number, opacity: number, color: number, erase: number,
    pressureSize: number, pressureOpacity: number, pressureCurve: number, tip: number,
  ): number;
  mya_brush_append(e: number, ptsPtr: number, ptsCount: number): number;
  mya_brush_end(e: number): number;
  mya_brush_cancel(e: number): number;
  mya_brush_set_image(e: number, ptr: number, len: number, w: number, h: number): number;
  mya_brush_clear_image(e: number): number;
  mya_brush_has_image(e: number): number;
  mya_sel_active(e: number): number;
  mya_sel_set_none(e: number): number;
  mya_sel_set_all(e: number): number;
  mya_sel_invert(e: number): number;
  mya_sel_feather(e: number, radius: number): number;
  mya_sel_shape(e: number, kind: number, x0: number, y0: number, x1: number, y1: number, mode: number): number;
  mya_sel_lasso(e: number, ptsPtr: number, ptsCount: number, mode: number): number;
  mya_sel_wand(
    e: number, layerIdx: number, x: number, y: number,
    tolerance: number, contiguous: number, sampleMerged: number,
  ): number;
  mya_sel_mask(e: number, out: number): number;
  mya_sel_clear(e: number, layerIdx: number): number;
  mya_sel_fill(e: number, layerIdx: number, color: number): number;
  mya_filter_bc(e: number, idx: number, brightness: number, contrast: number): number;
  mya_filter_hsl(e: number, idx: number, hueDeg: number, sat: number, light: number): number;
  mya_filter_blur(e: number, idx: number, radius: number): number;
  mya_history_begin(e: number): number;
  mya_history_begin_layer(e: number, idx: number): number;
  mya_history_commit(e: number, labelPtr: number, labelLen: number): number;
  mya_history_cancel(e: number): number;
  mya_history_undo(e: number): number;
  mya_history_redo(e: number): number;
  mya_history_can_undo(e: number): number;
  mya_history_can_redo(e: number): number;
  mya_history_undo_depth(e: number): number;
  mya_history_redo_depth(e: number): number;
  mya_history_undo_label(e: number, i: number, out: number): number;
  mya_history_goto(e: number, target: number): number;
  mya_encode_png(e: number, layerIdx: number, out: number): number;
  mya_encode_jpeg(e: number, layerIdx: number, quality: number, out: number): number;
  mya_import_layer(e: number, namePtr: number, nameLen: number): number;
  mya_import_size(e: number, out: number): number;
  mya_project_bytes(e: number, out: number): number;
  mya_load_project(e: number, ptr: number, len: number): number;
  mya_translate_layer(e: number, idx: number, dx: number, dy: number): number;
  mya_translate_delta(e: number, idx: number, dx: number, dy: number): number;
  mya_ensure_comp_split(e: number, idx: number): number;
  mya_history_cancel_restore(e: number): number;
  mya_shift_layer_from(e: number, idx: number, ptr: number, len: number, dx: number, dy: number): number;
  mya_transform_layer(
    e: number, idx: number, cx: number, cy: number, sx: number, sy: number,
    rot: number, tx: number, ty: number,
  ): number;
  mya_transform_selection(
    e: number, idx: number, cx: number, cy: number, sx: number, sy: number,
    rot: number, tx: number, ty: number,
  ): number;
  mya_bucket_fill(
    e: number, idx: number, x: number, y: number, tolerance: number,
    contiguous: number, color: number,
  ): number;
  mya_gradient(
    e: number, idx: number, kind: number, x0: number, y0: number, x1: number, y1: number,
    c0: number, c1: number,
  ): number;
  mya_filter_invert(e: number, idx: number): number;
  mya_filter_desaturate(e: number, idx: number): number;
  mya_filter_threshold(e: number, idx: number, level: number): number;
  mya_filter_posterize(e: number, idx: number, levels: number): number;
  mya_filter_levels(e: number, idx: number, black: number, white: number, gamma: number): number;
  mya_filter_curves(e: number, idx: number, x1: number, y1: number, x2: number, y2: number): number;
  mya_filter_sharpen(e: number, idx: number, amount: number): number;
  mya_crop(e: number, x: number, y: number, w: number, h: number): number;
  mya_resize_canvas(e: number, w: number, h: number, anchor: number): number;
  mya_layer_add_mask(e: number, idx: number): number;
  mya_layer_remove_mask(e: number, idx: number): number;
  mya_layer_has_mask(e: number, idx: number): number;
  mya_layer_apply_mask(e: number, idx: number): number;
  mya_mask_begin(
    e: number, idx: number, ptsPtr: number, ptsCount: number,
    size: number, hardness: number, opacity: number, erase: number,
  ): number;
  mya_mask_append(e: number, ptsPtr: number, ptsCount: number): number;
  mya_mask_end(e: number): number;
  mya_mask_cancel(e: number): number;
  mya_clip_copy(e: number, idx: number): number;
  mya_clip_paste(e: number, namePtr: number, nameLen: number): number;
  mya_clip_has(e: number): number;
  mya_shape(
    e: number, idx: number, kind: number, x0: number, y0: number, x1: number, y1: number,
    size: number, hardness: number, opacity: number,
    strokeColor: number, strokeOn: number, fillColor: number, fillOn: number,
  ): number;
}

export function packColor(r: number, g: number, b: number, a = 255): number {
  return ((r << 24) | (g << 16) | (b << 8) | a) >>> 0;
}

export function unpackColor(v: number): [number, number, number, number] {
  return [(v >>> 24) & 0xff, (v >>> 16) & 0xff, (v >>> 8) & 0xff, v & 0xff];
}

export function hexToRgb(hex: string): [number, number, number] {
  const m = /^#?([0-9a-f]{6})$/i.exec(hex.trim());
  if (!m) return [0, 0, 0];
  const n = parseInt(m[1], 16);
  return [(n >> 16) & 0xff, (n >> 8) & 0xff, n & 0xff];
}

export function rgbToHex(r: number, g: number, b: number): string {
  return (
    "#" + [r, g, b].map((v) => Math.round(v).toString(16).padStart(2, "0")).join("")
  );
}

export interface BrushPoint {
  x: number;
  y: number;
  pressure: number;
  tiltX?: number;
  tiltY?: number;
}

export interface BrushParams {
  size: number;
  hardness: number;
  opacity: number;
  color: number;
  erase: boolean;
  pressureSize: boolean;
  pressureOpacity: boolean;
  pressureCurve: number;
  tip: number;
}

export interface TextMetaJS {
  kind: "text" | "raster";
  text: string;
  fontFamily: string;
  fontSize: number;
  color: string;
  x: number;
  y: number;
}

export const MERGED = 0xffffffff;
export const FAIL = 0xffffffff;

export class Engine {
  readonly ex: WasmExports;
  readonly id: number;
  private slot: number;
  private enc = new TextEncoder();
  private dec = new TextDecoder();

  constructor(ex: WasmExports, id: number) {
    this.ex = ex;
    this.id = id;
    this.slot = ex.mya_alloc(16);
  }

  private scratchPtr = 0;
  private scratchSize = 0;

  destroy(): void {
    if (this.id) this.ex.mya_destroy(this.id);
    if (this.scratchPtr) this.ex.mya_free(this.scratchPtr, this.scratchSize);
    this.scratchPtr = 0;
    this.scratchSize = 0;
  }

  private get mem(): DataView {
    return new DataView(this.ex.memory.buffer);
  }

  private get u8(): Uint8Array {
    return new Uint8Array(this.ex.memory.buffer);
  }

  /** 分配一段字节并拷贝数据 */
  allocBytes(data: Uint8Array): { ptr: number; len: number } {
    const len = data.length;
    const ptr = this.ex.mya_alloc(len || 1);
    if (ptr === 0) throw new Error("WASM arena out of memory");
    if (len > 0) new Uint8Array(this.ex.memory.buffer, ptr, len).set(data);
    return { ptr, len };
  }

  freeBytes(ptr: number, len: number): void {
    this.ex.mya_free(ptr, len);
  }

  /** 常驻临时缓冲（高频小分配复用，消除竞技场碎片） */
  private scratchBytes(data: Uint8Array): { ptr: number; len: number } {
    const len = data.length;
    if (len > this.scratchSize) {
      if (this.scratchPtr) this.ex.mya_free(this.scratchPtr, this.scratchSize);
      this.scratchPtr = this.ex.mya_alloc(len || 1);
      if (this.scratchPtr === 0) throw new Error("WASM arena out of memory");
      this.scratchSize = len;
    }
    if (len > 0) new Uint8Array(this.ex.memory.buffer, this.scratchPtr, len).set(data);
    return { ptr: this.scratchPtr, len };
  }

  /** UTF-8 字符串输入 */
  private utf8(s: string): { ptr: number; len: number } {
    return this.scratchBytes(this.enc.encode(s));
  }

  private readOut(): { len: number; ptr: number } {
    return { len: this.mem.getUint32(this.slot, true), ptr: this.mem.getUint32(this.slot + 4, true) };
  }

  private readOutWH(): { w: number; h: number; len: number; ptr: number } {
    return {
      w: this.mem.getUint32(this.slot, true),
      h: this.mem.getUint32(this.slot + 4, true),
      len: this.mem.getUint32(this.slot + 8, true),
      ptr: this.mem.getUint32(this.slot + 12, true),
    };
  }

  /** 拷贝引擎导出缓冲（下次引擎调用会覆盖） */
  private copyOut(): Uint8Array {
    const { len, ptr } = this.readOut();
    return this.u8.slice(ptr, ptr + len);
  }

  /** 合成结果持久缓冲（复用，避免每帧大拷贝；仅限调用方同步消费） */
  private compositeOut: Uint8Array = new Uint8Array(0);
  composite(): Uint8Array {
    if (this.ex.mya_composite(this.id, this.slot) !== 1) return this.compositeOut;
    const { len, ptr } = this.readOut();
    if (this.compositeOut.length !== len) {
      this.compositeOut = new Uint8Array(len);
    }
    this.compositeOut.set(this.u8.subarray(ptr, ptr + len));
    return this.compositeOut;
  }

  // ---------- 文档 ----------

  docSize(): { w: number; h: number } {
    const out = this.ex.mya_alloc(8);
    this.ex.mya_doc_size(this.id, out);
    const m = new DataView(this.ex.memory.buffer);
    const r = { w: m.getUint32(out, true), h: m.getUint32(out + 4, true) };
    this.ex.mya_free(out, 8);
    return r;
  }

  layerCount(): number {
    return this.ex.mya_layer_count(this.id);
  }

  addLayer(name = ""): number {
    const n = this.utf8(name);
    const r = this.ex.mya_add_layer(this.id, n.ptr, n.len);
    this.freeBytes(n.ptr, n.len);
    return r;
  }

  addTextLayer(meta: TextMetaJS & { pixels: Uint8Array; w: number; h: number }): number {
    // 多字符串同传：必须用独立缓冲（scratch 会被覆盖）
    const name = this.allocBytes(this.enc.encode(meta.text.slice(0, 32)));
    const text = this.allocBytes(this.enc.encode(meta.text));
    const family = this.allocBytes(this.enc.encode(meta.fontFamily));
    const px = this.allocBytes(meta.pixels);
    const [r, g, b] = hexToRgb(meta.color);
    const rv = this.ex.mya_add_text_layer(
      this.id, name.ptr, name.len, text.ptr, text.len, family.ptr, family.len,
      meta.fontSize, packColor(r, g, b), meta.x, meta.y, px.ptr, px.len, meta.w, meta.h,
    );
    this.freeBytes(name.ptr, name.len);
    this.freeBytes(text.ptr, text.len);
    this.freeBytes(family.ptr, family.len);
    this.freeBytes(px.ptr, px.len);
    return rv;
  }

  updateTextLayer(idx: number, meta: TextMetaJS & { pixels: Uint8Array; w: number; h: number }): boolean {
    const text = this.allocBytes(this.enc.encode(meta.text));
    const family = this.allocBytes(this.enc.encode(meta.fontFamily));
    const px = this.allocBytes(meta.pixels);
    const [r, g, b] = hexToRgb(meta.color);
    const rv = this.ex.mya_update_text_layer(
      this.id, idx, text.ptr, text.len, family.ptr, family.len,
      meta.fontSize, packColor(r, g, b), meta.x, meta.y, px.ptr, px.len, meta.w, meta.h,
    );
    this.freeBytes(text.ptr, text.len);
    this.freeBytes(family.ptr, family.len);
    this.freeBytes(px.ptr, px.len);
    return rv === 1;
  }

  deleteLayer(idx: number): boolean {
    return this.ex.mya_delete_layer(this.id, idx) === 1;
  }

  moveLayer(from: number, to: number): boolean {
    return this.ex.mya_move_layer(this.id, from, to) === 1;
  }

  duplicateLayer(idx: number): number {
    return this.ex.mya_duplicate_layer(this.id, idx);
  }

  mergeDown(idx: number): boolean {
    return this.ex.mya_merge_down(this.id, idx) === 1;
  }

  flatten(): void {
    this.ex.mya_flatten(this.id);
  }

  layerVisible(idx: number): boolean {
    return this.ex.mya_layer_visible(this.id, idx) === 1;
  }

  setLayerVisible(idx: number, v: boolean): void {
    this.ex.mya_set_layer_visible(this.id, idx, v ? 1 : 0);
  }

  layerOpacity(idx: number): number {
    return this.ex.mya_layer_opacity(this.id, idx);
  }

  setLayerOpacity(idx: number, o: number): void {
    this.ex.mya_set_layer_opacity(this.id, idx, o);
  }

  layerBlend(idx: number): number {
    return this.ex.mya_layer_blend(this.id, idx);
  }

  setLayerBlend(idx: number, b: number): void {
    this.ex.mya_set_layer_blend(this.id, idx, b);
  }

  setLayerName(idx: number, name: string): void {
    const n = this.utf8(name);
    this.ex.mya_set_layer_name(this.id, idx, n.ptr, n.len);
    this.freeBytes(n.ptr, n.len);
  }

  layerName(idx: number): string {
    if (this.ex.mya_layer_name(this.id, idx, this.slot) !== 1) return "";
    return this.dec.decode(this.copyOut());
  }

  layerIsText(idx: number): boolean {
    return this.ex.mya_layer_is_text(this.id, idx) === 1;
  }

  layerTextMeta(idx: number): TextMetaJS | null {
    if (this.ex.mya_layer_text_meta(this.id, idx, this.slot) !== 1) return null;
    const s = this.dec.decode(this.copyOut());
    try {
      return JSON.parse(s) as TextMetaJS;
    } catch {
      return null;
    }
  }

  getLayerRgba(idx: number): Uint8Array {
    if (this.ex.mya_get_layer_rgba(this.id, idx, this.slot) !== 1) return new Uint8Array(0);
    return this.copyOut();
  }

  setLayerRgba(idx: number, bytes: Uint8Array): boolean {
    const b = this.scratchBytes(bytes);
    return this.ex.mya_set_layer_rgba(this.id, idx, b.ptr, b.len) === 1;
  }

  clearLayer(idx: number): void {
    this.ex.mya_clear_layer(this.id, idx);
  }

  layerThumbnail(idx: number, maxSide: number): { w: number; h: number; data: Uint8Array } {
    if (this.ex.mya_layer_thumbnail(this.id, idx, maxSide, this.slot) !== 1) {
      return { w: 0, h: 0, data: new Uint8Array(0) };
    }
    const { w, h, len, ptr } = this.readOutWH();
    return { w, h, data: this.u8.slice(ptr, ptr + len) };
  }

  /** 合成结果（拷贝，安全持有） */
  compositeReuse(): Uint8Array {
    return this.composite();
  }

  // ---------- 画笔 ----------

  brushStroke(idx: number, pts: BrushPoint[], p: BrushParams): void {
    if (pts.length === 0) return;
    const b = this.packPoints(pts);
    this.ex.mya_brush_stroke(
      this.id, idx, b.ptr, pts.length, p.size, p.hardness, p.opacity, p.color, p.erase ? 1 : 0,
      p.pressureSize ? 1 : 0, p.pressureOpacity ? 1 : 0, p.pressureCurve ?? 0, p.tip ?? 0,
    );
    this.freeBytes(b.ptr, b.len);
  }

  /** 笔迹点打包：x, y, pressure, tiltX, tiltY（5 × f32） */
  private packPoints(pts: BrushPoint[]): { ptr: number; len: number } {
    const buf = new Float32Array(pts.length * 5);
    pts.forEach((pt, i) => {
      buf[i * 5] = pt.x;
      buf[i * 5 + 1] = pt.y;
      buf[i * 5 + 2] = pt.pressure;
      buf[i * 5 + 3] = pt.tiltX ?? 0;
      buf[i * 5 + 4] = pt.tiltY ?? 0;
    });
    return this.scratchBytes(new Uint8Array(buf.buffer));
  }

  /** 蒙版笔迹点打包：x, y, pressure（3 × f32） */
  private packMaskPoints(pts: BrushPoint[]): { ptr: number; len: number } {
    const buf = new Float32Array(pts.length * 3);
    pts.forEach((pt, i) => {
      buf[i * 3] = pt.x;
      buf[i * 3 + 1] = pt.y;
      buf[i * 3 + 2] = pt.pressure;
    });
    return this.scratchBytes(new Uint8Array(buf.buffer));
  }

  /** 开始笔迹会话（实时预览） */
  brushBegin(idx: number, pts: BrushPoint[], p: BrushParams): void {
    if (pts.length === 0) return;
    const b = this.packPoints(pts);
    this.ex.mya_brush_begin(
      this.id, idx, b.ptr, pts.length, p.size, p.hardness, p.opacity, p.color, p.erase ? 1 : 0,
      p.pressureSize ? 1 : 0, p.pressureOpacity ? 1 : 0, p.pressureCurve ?? 0, p.tip ?? 0,
    );
  }

  brushAppend(pts: BrushPoint[]): void {
    if (pts.length === 0) return;
    const b = this.packPoints(pts);
    this.ex.mya_brush_append(this.id, b.ptr, pts.length);
    this.freeBytes(b.ptr, b.len);
  }

  brushEnd(): void {
    this.ex.mya_brush_end(this.id);
  }

  brushCancel(): void {
    this.ex.mya_brush_cancel(this.id);
  }

  /** 设置自定义笔触图像（RGBA） */
  setBrushImage(bytes: Uint8Array, w: number, h: number): boolean {
    const b = this.allocBytes(bytes);
    const r = this.ex.mya_brush_set_image(this.id, b.ptr, b.len, w, h) === 1;
    this.freeBytes(b.ptr, b.len);
    return r;
  }

  clearBrushImage(): void {
    this.ex.mya_brush_clear_image(this.id);
  }

  brushHasImage(): boolean {
    return this.ex.mya_brush_has_image(this.id) === 1;
  }

  // ---------- 选区 ----------

  selActive(): boolean {
    return this.ex.mya_sel_active(this.id) === 1;
  }

  selSetNone(): void {
    this.ex.mya_sel_set_none(this.id);
  }

  selSetAll(): void {
    this.ex.mya_sel_set_all(this.id);
  }

  selInvert(): void {
    this.ex.mya_sel_invert(this.id);
  }

  selFeather(radius: number): void {
    this.ex.mya_sel_feather(this.id, radius);
  }

  selShape(kind: 0 | 1, x0: number, y0: number, x1: number, y1: number, mode: number): void {
    this.ex.mya_sel_shape(this.id, kind, x0, y0, x1, y1, mode);
  }

  selLasso(pts: { x: number; y: number }[], mode: number): void {
    const buf = new Float32Array(pts.length * 2);
    pts.forEach((pt, i) => {
      buf[i * 2] = pt.x;
      buf[i * 2 + 1] = pt.y;
    });
    const b = this.allocBytes(new Uint8Array(buf.buffer));
    this.ex.mya_sel_lasso(this.id, b.ptr, pts.length, mode);
    this.freeBytes(b.ptr, b.len);
  }

  selWand(layerIdx: number, x: number, y: number, tolerance: number, contiguous: boolean, sampleMerged: boolean): void {
    this.ex.mya_sel_wand(this.id, layerIdx, x, y, tolerance, contiguous ? 1 : 0, sampleMerged ? 1 : 0);
  }

  selMask(): Uint8Array {
    if (this.ex.mya_sel_mask(this.id, this.slot) !== 1) return new Uint8Array(0);
    return this.copyOut();
  }

  selClear(idx: number): void {
    this.ex.mya_sel_clear(this.id, idx);
  }

  selFill(idx: number, color: number): void {
    this.ex.mya_sel_fill(this.id, idx, color);
  }

  // ---------- 滤镜 ----------

  filterBC(idx: number, brightness: number, contrast: number): void {
    this.ex.mya_filter_bc(this.id, idx, brightness, contrast);
  }

  filterHSL(idx: number, hueDeg: number, sat: number, light: number): void {
    this.ex.mya_filter_hsl(this.id, idx, hueDeg, sat, light);
  }

  filterBlur(idx: number, radius: number): void {
    this.ex.mya_filter_blur(this.id, idx, radius);
  }

  filterInvert(idx: number): void {
    this.ex.mya_filter_invert(this.id, idx);
  }

  filterDesaturate(idx: number): void {
    this.ex.mya_filter_desaturate(this.id, idx);
  }

  filterThreshold(idx: number, level: number): void {
    this.ex.mya_filter_threshold(this.id, idx, level);
  }

  filterPosterize(idx: number, levels: number): void {
    this.ex.mya_filter_posterize(this.id, idx, levels);
  }

  filterLevels(idx: number, black: number, white: number, gamma: number): void {
    this.ex.mya_filter_levels(this.id, idx, black, white, gamma);
  }

  filterCurves(idx: number, x1: number, y1: number, x2: number, y2: number): void {
    this.ex.mya_filter_curves(this.id, idx, x1, y1, x2, y2);
  }

  filterSharpen(idx: number, amount: number): void {
    this.ex.mya_filter_sharpen(this.id, idx, amount);
  }

  // ---------- 变换 ----------

  translateLayer(idx: number, dx: number, dy: number): void {
    this.ex.mya_translate_layer(this.id, idx, dx, dy);
  }

  /** 移动工具：增量平移（不失效复合缓存） */
  translateDelta(idx: number, dx: number, dy: number): void {
    this.ex.mya_translate_delta(this.id, idx, dx, dy);
  }

  /** 为实时编辑会话准备复合拆分缓存 */
  ensureCompSplit(idx: number): void {
    this.ex.mya_ensure_comp_split(this.id, idx);
  }

  /** 取消挂起快照并恢复文档（预览取消） */
  historyCancelRestore(): void {
    this.ex.mya_history_cancel_restore(this.id);
  }

  /** 移动工具实时拖动：清空图层并按偏移重贴原始快照 */
  shiftLayerFrom(idx: number, snapshot: Uint8Array, dx: number, dy: number): void {
    const b = this.scratchBytes(snapshot);
    this.ex.mya_shift_layer_from(this.id, idx, b.ptr, b.len, dx, dy);
  }

  transformLayer(idx: number, cx: number, cy: number, sx: number, sy: number, rot: number, tx: number, ty: number): void {
    this.ex.mya_transform_layer(this.id, idx, cx, cy, sx, sy, rot, tx, ty);
  }

  transformSelection(idx: number, cx: number, cy: number, sx: number, sy: number, rot: number, tx: number, ty: number): void {
    this.ex.mya_transform_selection(this.id, idx, cx, cy, sx, sy, rot, tx, ty);
  }

  // ---------- 填充 / 渐变 ----------

  bucketFill(idx: number, x: number, y: number, tolerance: number, contiguous: boolean, color: number): void {
    this.ex.mya_bucket_fill(this.id, idx, x, y, tolerance, contiguous ? 1 : 0, color);
  }

  gradient(idx: number, kind: 0 | 1, x0: number, y0: number, x1: number, y1: number, c0: number, c1: number): void {
    this.ex.mya_gradient(this.id, idx, kind, x0, y0, x1, y1, c0, c1);
  }

  // ---------- 裁剪 / 画布 ----------

  crop(x: number, y: number, w: number, h: number): void {
    this.ex.mya_crop(this.id, x, y, w, h);
  }

  resizeCanvas(w: number, h: number, anchor: number): void {
    this.ex.mya_resize_canvas(this.id, w, h, anchor);
  }

  // ---------- 图层蒙版 ----------

  layerAddMask(idx: number): void {
    this.ex.mya_layer_add_mask(this.id, idx);
  }

  layerRemoveMask(idx: number): void {
    this.ex.mya_layer_remove_mask(this.id, idx);
  }

  layerHasMask(idx: number): boolean {
    return this.ex.mya_layer_has_mask(this.id, idx) === 1;
  }

  layerApplyMask(idx: number): void {
    this.ex.mya_layer_apply_mask(this.id, idx);
  }

  maskBegin(idx: number, pts: BrushPoint[], p: BrushParams): void {
    if (pts.length === 0) return;
    const b = this.packMaskPoints(pts);
    this.ex.mya_mask_begin(this.id, idx, b.ptr, pts.length, p.size, p.hardness, p.opacity, p.erase ? 1 : 0);
  }

  maskAppend(pts: BrushPoint[]): void {
    if (pts.length === 0) return;
    const b = this.packMaskPoints(pts);
    this.ex.mya_mask_append(this.id, b.ptr, pts.length);
  }

  maskEnd(): void {
    this.ex.mya_mask_end(this.id);
  }

  maskCancel(): void {
    this.ex.mya_mask_cancel(this.id);
  }

  // ---------- 内部剪贴板 ----------

  clipCopy(idx: number): boolean {
    return this.ex.mya_clip_copy(this.id, idx) === 1;
  }

  clipPaste(name = ""): number {
    const n = this.utf8(name);
    const r = this.ex.mya_clip_paste(this.id, n.ptr, n.len);
    this.freeBytes(n.ptr, n.len);
    return r;
  }

  clipHas(): boolean {
    return this.ex.mya_clip_has(this.id) === 1;
  }

  // ---------- 形状 ----------

  shape(
    idx: number,
    kind: 0 | 1 | 2,
    x0: number,
    y0: number,
    x1: number,
    y1: number,
    size: number,
    hardness: number,
    opacity: number,
    strokeColor: number,
    strokeOn: boolean,
    fillColor: number,
    fillOn: boolean,
  ): void {
    this.ex.mya_shape(
      this.id, idx, kind, x0, y0, x1, y1, size, hardness, opacity,
      strokeColor, strokeOn ? 1 : 0, fillColor, fillOn ? 1 : 0,
    );
  }

  // ---------- 历史 ----------

  historyBegin(): void {
    this.ex.mya_history_begin(this.id);
  }

  /** 单图层增量快照（画笔/滤镜/属性修改，大文档性能关键） */
  historyBeginLayer(idx: number): void {
    this.ex.mya_history_begin_layer(this.id, idx);
  }

  historyCommit(label: string): boolean {
    const l = this.utf8(label);
    const r = this.ex.mya_history_commit(this.id, l.ptr, l.len) === 1;
    this.freeBytes(l.ptr, l.len);
    return r;
  }

  historyCancel(): void {
    this.ex.mya_history_cancel(this.id);
  }

  historyUndo(): boolean {
    return this.ex.mya_history_undo(this.id) === 1;
  }

  historyRedo(): boolean {
    return this.ex.mya_history_redo(this.id) === 1;
  }

  historyCanUndo(): boolean {
    return this.ex.mya_history_can_undo(this.id) === 1;
  }

  historyCanRedo(): boolean {
    return this.ex.mya_history_can_redo(this.id) === 1;
  }

  historyUndoDepth(): number {
    return this.ex.mya_history_undo_depth(this.id);
  }

  historyRedoDepth(): number {
    return this.ex.mya_history_redo_depth(this.id);
  }

  historyUndoLabel(i: number): string {
    if (this.ex.mya_history_undo_label(this.id, i, this.slot) !== 1) return "";
    return this.dec.decode(this.copyOut());
  }

  historyGoto(target: number): void {
    this.ex.mya_history_goto(this.id, target);
  }

  // ---------- 文件 ----------

  encodePng(layerIdx: number): Uint8Array {
    if (this.ex.mya_encode_png(this.id, layerIdx, this.slot) !== 1) return new Uint8Array(0);
    return this.copyOut();
  }

  encodeJpeg(layerIdx: number, quality: number): Uint8Array {
    if (this.ex.mya_encode_jpeg(this.id, layerIdx, quality, this.slot) !== 1) return new Uint8Array(0);
    return this.copyOut();
  }

  importLayer(name = ""): number {
    const n = this.utf8(name);
    const r = this.ex.mya_import_layer(this.id, n.ptr, n.len);
    this.freeBytes(n.ptr, n.len);
    return r;
  }

  importSize(): { w: number; h: number } | null {
    const out = this.ex.mya_alloc(8);
    if (this.ex.mya_import_size(this.id, out) !== 1) {
      this.ex.mya_free(out, 8);
      return null;
    }
    const m = new DataView(this.ex.memory.buffer);
    const r = { w: m.getUint32(out, true), h: m.getUint32(out + 4, true) };
    this.ex.mya_free(out, 8);
    return r;
  }

  projectBytes(): Uint8Array {
    if (this.ex.mya_project_bytes(this.id, this.slot) !== 1) return new Uint8Array(0);
    return this.copyOut();
  }

  loadProject(bytes: Uint8Array): boolean {
    const b = this.allocBytes(bytes);
    const r = this.ex.mya_load_project(this.id, b.ptr, b.len) === 1;
    this.freeBytes(b.ptr, b.len);
    return r;
  }
}

/** 加载 WASM 模块（带 streaming 降级，兼容 Tauri 生产环境） */
export async function loadEngineModule(): Promise<WasmExports> {
  const url = "/engine/engine.wasm";
  if (typeof WebAssembly.instantiateStreaming === "function") {
    try {
      const res = await fetch(url);
      const { instance } = await WebAssembly.instantiateStreaming(res, {});
      return instance.exports as unknown as WasmExports;
    } catch {
      // MIME 不支持时降级到 ArrayBuffer 实例化
    }
  }
  const res = await fetch(url);
  const bytes = new Uint8Array(await res.arrayBuffer());
  const { instance } = await WebAssembly.instantiate(bytes, {});
  return instance.exports as unknown as WasmExports;
}

/** 创建新文档引擎 */
export function createEngine(ex: WasmExports, w: number, h: number, background: number): Engine | null {
  const id = ex.mya_create(w, h, background);
  return id ? new Engine(ex, id) : null;
}

/** 从图像字节创建引擎（打开图像） */
export function createEngineFromImage(ex: WasmExports, bytes: Uint8Array): Engine | null {
  const b = new Engine(ex, 0);
  const buf = b.allocBytes(bytes);
  const id = ex.mya_create_from_image(buf.ptr, buf.len);
  b.freeBytes(buf.ptr, buf.len);
  if (!id) return null;
  return new Engine(ex, id);
}

/** 解码图像字节（复用一次临时引擎） */
export function decodeImageSize(ex: WasmExports, bytes: Uint8Array): { w: number; h: number } | null {
  const eng = createEngineFromImage(ex, bytes);
  if (!eng) return null;
  const r = eng.docSize();
  eng.destroy();
  return r;
}

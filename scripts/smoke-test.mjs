// 引擎 WASM ABI 冒烟测试：Node 直接加载 wasm 验证核心链路
import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const wasmPath =
  process.argv[2] ??
  path.join(__dirname, "..", "target", "wasm32-unknown-unknown", "release", "mengaying_engine.wasm");

const bytes = readFileSync(wasmPath);
const { instance } = await WebAssembly.instantiate(bytes, {});
const ex = instance.exports;
const mem = () => new DataView(ex.memory.buffer);
const u8 = () => new Uint8Array(ex.memory.buffer);

function alloc(data) {
  const p = ex.mya_alloc(data.length || 1);
  u8().set(data, p);
  return [p, data.length];
}
function readOut(slot) {
  return { len: mem().getUint32(slot, true), ptr: mem().getUint32(slot + 4, true) };
}
const enc = new TextEncoder();
let failures = 0;
function check(name, cond) {
  console.log((cond ? "PASS" : "FAIL") + "  " + name);
  if (!cond) failures++;
}

// 0. 版本
check("mya_version", ex.mya_version() === 0x00010000);

// 1. 创建引擎
const e = ex.mya_create(64, 64, 0);
check("mya_create", e !== 0);
const slot = ex.mya_alloc(16);

// 2. 初始合成全透明
check("mya_composite", ex.mya_composite(e, slot) === 1);
{
  const { len, ptr } = readOut(slot);
  const px = u8().slice(ptr, ptr + len);
  check("初始画布透明", len === 64 * 64 * 4 && px.every((v) => v === 0));
}

// 3. 新建图层 + 画笔
const nameBuf = alloc(enc.encode("测试"));
const idx = ex.mya_add_layer(e, nameBuf[0], nameBuf[1]);
check("mya_add_layer", idx === 1);
const pts = new Float32Array([10, 10, 1, 0, 0, 20, 12, 1, 30, 0, 30, 10, 1, -30, 0]);
const ptsBuf = alloc(new Uint8Array(pts.buffer));
const red = (255 << 24) | (0 << 16) | (0 << 8) | 255;
const green = (0 << 24) | (255 << 16) | (0 << 8) | 255;
check("mya_brush_stroke", ex.mya_brush_stroke(e, idx, ptsBuf[0], 3, 8, 1.0, 1.0, red, 0, 1, 1, 0, 0) === 1);
{
  ex.mya_composite(e, slot);
  const { len, ptr } = readOut(slot);
  const px = u8().slice(ptr, ptr + len);
  let anyRed = false;
  for (let i = 0; i < px.length; i += 4) {
    if (px[i] > 200 && px[i + 3] > 200) {
      anyRed = true;
      break;
    }
  }
  check("画面出现红色像素", anyRed);
}

// 4. 选区 + 填充
check("mya_sel_shape", ex.mya_sel_shape(e, 0, 2, 2, 30, 30, 0) === 1);
check("mya_sel_active", ex.mya_sel_active(e) === 1);
check("mya_sel_mask", ex.mya_sel_mask(e, slot) === 1);
{
  const { len } = readOut(slot);
  check("掩码长度", len === 64 * 64);
}
const blue = (0 << 24) | (0 << 16) | (255 << 8) | 255;
check("mya_sel_fill", ex.mya_sel_fill(e, idx, blue) === 1);

// 5. 滤镜
check("mya_filter_blur", ex.mya_filter_blur(e, idx, 3) === 1);
check("mya_filter_bc", ex.mya_filter_bc(e, idx, 20, -10) === 1);
check("mya_filter_hsl", ex.mya_filter_hsl(e, idx, 30, 20, 0) === 1);

// 6. 历史
ex.mya_history_begin(e);
ex.mya_brush_stroke(e, idx, ptsBuf[0], 3, 8, 1, 1, red, 0, 1, 1, 0, 0);
const lbl = alloc(enc.encode("笔画"));
check("mya_history_commit", ex.mya_history_commit(e, lbl[0], lbl[1]) === 1);
check("mya_history_can_undo", ex.mya_history_can_undo(e) === 1);
check("mya_history_undo", ex.mya_history_undo(e) === 1);
check("mya_history_can_redo", ex.mya_history_can_redo(e) === 1);
check("mya_history_redo", ex.mya_history_redo(e) === 1);

// 7. PNG 编码
check("mya_encode_png", ex.mya_encode_png(e, 0xffffffff, slot) === 1);
let pngBytes = null;
{
  const { len, ptr } = readOut(slot);
  pngBytes = u8().slice(ptr, ptr + len);
  check("PNG 签名", pngBytes[0] === 0x89 && pngBytes[1] === 0x50 && pngBytes[2] === 0x4e && pngBytes[3] === 0x47);
}

// 8. 图像解码（PNG → 新引擎）
const e2 = ex.mya_create_from_image(...alloc(pngBytes));
check("mya_create_from_image", e2 !== 0);
check("导入引擎合成", ex.mya_composite(e2, slot) === 1);
ex.mya_destroy(e2);

// 9. 工程文件往返
check("mya_project_bytes", ex.mya_project_bytes(e, slot) === 1);
{
  const { len, ptr } = readOut(slot);
  const proj = u8().slice(ptr, ptr + len);
  const pbuf = alloc(proj);
  const e3 = ex.mya_create(4, 4, 0);
  check("mya_load_project", ex.mya_load_project(e3, pbuf[0], pbuf[1]) === 1);
  check("工程文档尺寸", ex.mya_doc_size(e3, slot) === 1 && mem().getUint32(slot, true) === 64 && mem().getUint32(slot + 4, true) === 64);
  check("工程图层数", ex.mya_layer_count(e3) === 2);
  ex.mya_destroy(e3);
}

// 10. 图层缩略图
check("mya_layer_thumbnail", ex.mya_layer_thumbnail(e, 0, 32, slot) === 1);

// ================= v0.2 功能 =================
// 变换
check("mya_translate_layer", ex.mya_translate_layer(e, 1, 5, 5) === 1);
check("mya_transform_layer", ex.mya_transform_layer(e, 1, 32, 32, 1.2, 1.2, 0.3, 0, 0) === 1);
// 油漆桶 / 渐变
check("mya_bucket_fill", ex.mya_bucket_fill(e, 1, 10, 10, 20, 1, blue) === 1);
check("mya_gradient", ex.mya_gradient(e, 1, 0, 2, 2, 60, 60, blue, red) === 1);
// 更多调整
check("mya_filter_invert", ex.mya_filter_invert(e, 1) === 1);
check("mya_filter_desaturate", ex.mya_filter_desaturate(e, 1) === 1);
check("mya_filter_threshold", ex.mya_filter_threshold(e, 1, 128) === 1);
check("mya_filter_posterize", ex.mya_filter_posterize(e, 1, 4) === 1);
check("mya_filter_levels", ex.mya_filter_levels(e, 1, 0, 255, 1.2) === 1);
check("mya_filter_curves", ex.mya_filter_curves(e, 1, 0.3, 0.4, 0.7, 0.6) === 1);
check("mya_filter_sharpen", ex.mya_filter_sharpen(e, 1, 0.5) === 1);
// 裁剪 / 画布调整
check("mya_crop", ex.mya_crop(e, 4, 4, 32, 32) === 1);
check(
  "裁剪后文档尺寸",
  ex.mya_doc_size(e, slot) === 1 && mem().getUint32(slot, true) === 32 && mem().getUint32(slot + 4, true) === 32,
);
check("mya_resize_canvas", ex.mya_resize_canvas(e, 48, 48, 4) === 1);
check(
  "调整后文档尺寸",
  ex.mya_doc_size(e, slot) === 1 && mem().getUint32(slot, true) === 48 && mem().getUint32(slot + 4, true) === 48,
);
// 图层蒙版
check("mya_layer_add_mask", ex.mya_layer_add_mask(e, 0) === 1);
check("mya_layer_has_mask", ex.mya_layer_has_mask(e, 0) === 1);
const mpts = new Float32Array([5, 5, 1, 15, 10, 1, 25, 15, 1]);
const mbuf = alloc(new Uint8Array(mpts.buffer));
check("mya_mask_begin", ex.mya_mask_begin(e, 0, mbuf[0], 3, 8, 1, 1, 0) === 1);
check("mya_mask_append", ex.mya_mask_append(e, mbuf[0], 3) === 1);
check("mya_mask_end", ex.mya_mask_end(e) === 1);
check("mya_layer_apply_mask", ex.mya_layer_apply_mask(e, 0) === 1);
// 内部剪贴板
check("mya_clip_copy(全层)", ex.mya_clip_copy(e, 0) === 1);
check("mya_clip_has", ex.mya_clip_has(e) === 1);
const layerCountBefore = ex.mya_layer_count(e);
const pname = alloc(enc.encode("粘贴"));
const pasteIdx = ex.mya_clip_paste(e, pname[0], pname[1]);
check("mya_clip_paste", pasteIdx !== 0xffffffff && ex.mya_layer_count(e) === layerCountBefore + 1);

// ================= 竞技场压力（混合尺寸反复分配/释放） =================
{
  let arenaOk = true;
  const ptrs = [];
  for (let i = 0; i < 4000; i++) {
    const sz = i % 3 === 0 ? 8 * 1024 * 1024 : i % 3 === 1 ? 128 : 4096;
    const p = ex.mya_alloc(sz);
    if (p === 0) {
      arenaOk = false;
      break;
    }
    ptrs.push([p, sz]);
    if (ptrs.length > 32) {
      const [fp, fs] = ptrs.shift();
      ex.mya_free(fp, fs);
    }
  }
  for (const [fp, fs] of ptrs) ex.mya_free(fp, fs);
  check("竞技场压力分配（混合尺寸）", arenaOk);
}

// 形状工具
check(
  "mya_shape(矩形描边)",
  ex.mya_shape(e, 1, 1, 5, 5, 40, 30, 6, 1, 1, blue, 1, blue, 0) === 1,
);
check(
  "mya_shape(椭圆填充)",
  ex.mya_shape(e, 1, 2, 10, 10, 30, 30, 6, 1, 1, blue, 0, red, 1) === 1,
);
check("mya_shape(直线)", ex.mya_shape(e, 1, 0, 0, 0, 47, 47, 4, 1, 1, green, 1, green, 0) === 1);

// ================= 重启恢复后能否作画（回归） =================
{
  // 导出工程字节
  ex.mya_project_bytes(e, slot);
  const { len, ptr } = readOut(slot);
  const proj = u8().slice(ptr, ptr + len);
  const pbuf = alloc(proj);
  // 模拟重启：新引擎加载工程
  const e4 = ex.mya_create(4, 4, 0);
  check("模拟重启加载工程", ex.mya_load_project(e4, pbuf[0], pbuf[1]) === 1);
  // 恢复后作画（点格式：x, y, pressure, tiltX, tiltY）
  const sp = new Float32Array([10, 10, 1, 0, 0, 20, 20, 1, 45, 45]);
  const sbuf = alloc(new Uint8Array(sp.buffer));
  check("恢复后 brush_begin", ex.mya_brush_begin(e4, 0, sbuf[0], 2, 10, 1, 1, green, 0, 1, 1, 0, 0) === 1);
  check("恢复后 brush_append", ex.mya_brush_append(e4, sbuf[0], 2) === 1);
  check("恢复后 brush_end", ex.mya_brush_end(e4) === 1);
  ex.mya_composite(e4, slot);
  {
    const { len: l2, ptr: p2 } = readOut(slot);
    const px2 = u8().slice(p2, p2 + l2);
    let greenFound = false;
    for (let i = 0; i < px2.length; i += 4) {
      if (px2[i + 1] > 200 && px2[i + 3] > 200) {
        greenFound = true;
        break;
      }
    }
    check("恢复后画出的绿色像素可见", greenFound);
  }
  // 恢复后再撤销重做
  ex.mya_history_begin(e4);
  ex.mya_brush_stroke(e4, 0, sbuf[0], 2, 10, 1, 1, red, 0, 1, 1, 0, 0);
  const l2 = alloc(enc.encode("重开"));
  check("恢复后历史提交", ex.mya_history_commit(e4, l2[0], l2[1]) === 1);
  check("恢复后撤销", ex.mya_history_undo(e4) === 1);
  check("恢复后重做", ex.mya_history_redo(e4) === 1);
  ex.mya_destroy(e4);
}

ex.mya_destroy(e);
console.log(failures === 0 ? "\n全部通过 ✔" : `\n${failures} 项失败 ✘`);
process.exit(failures === 0 ? 0 : 1);

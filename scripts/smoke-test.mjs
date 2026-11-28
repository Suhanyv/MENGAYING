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
const pts = new Float32Array([10, 10, 1, 20, 12, 1, 30, 10, 1]);
const ptsBuf = alloc(new Uint8Array(pts.buffer));
const red = (255 << 24) | (0 << 16) | (0 << 8) | 255;
check("mya_brush_stroke", ex.mya_brush_stroke(e, idx, ptsBuf[0], 3, 8, 1.0, 1.0, red, 0) === 1);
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
ex.mya_brush_stroke(e, idx, ptsBuf[0], 3, 8, 1, 1, red, 0);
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

ex.mya_destroy(e);
console.log(failures === 0 ? "\n全部通过 ✔" : `\n${failures} 项失败 ✘`);
process.exit(failures === 0 ? 0 : 1);

// 用真实 autosave 文档做 150 笔压力测试（诊断用户文档内存峰值）
import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const wasmPath = path.join(__dirname, "..", "target", "wasm32-unknown-unknown", "release", "mengaying_engine.wasm");
const { instance } = await WebAssembly.instantiate(readFileSync(wasmPath), {});
const ex = instance.exports;
const u8 = () => new Uint8Array(ex.memory.buffer);
const mb = (n) => (n / 1048576).toFixed(1) + "MB";
const enc = new TextEncoder();
function alloc(data) {
  const p = ex.mya_alloc(data.length || 1);
  if (p === 0) throw new Error("arena OOM");
  u8().set(data, p);
  return [p, data.length];
}

const e = ex.mya_create(64, 64, 0);
const slot = ex.mya_alloc(16);
const proj = readFileSync("F:/MENGAYINGData/autosave.mya");
const pbuf = alloc(proj);
ex.mya_free(pbuf[0]);
const ok = ex.mya_load_project(e, pbuf[0], proj.length);
console.log("load_project: " + (ok === 1 ? "OK" : "失败"));
if (ok !== 1) {
  ex.mya_destroy(e);
  process.exit(1);
}
const szPtr = ex.mya_alloc(8);
ex.mya_doc_size(e, szPtr);
const dv = new DataView(ex.memory.buffer);
console.log(`文档: ${dv.getUint32(szPtr, true)} x ${dv.getUint32(szPtr + 4, true)}，图层: ${ex.mya_layer_count(e)}`);
console.log("初始内存: " + mb(ex.memory.buffer.byteLength));

const red = (255 << 24) | (0 << 16) | (0 << 8) | 255;
const pts = new Float32Array([100, 100, 1, 0, 0, 400, 300, 1, 20, 10, 800, 600, 1, -20, -10]);
const pp = alloc(new Uint8Array(pts.buffer));

for (let i = 0; i < 150; i++) {
  const layer = i % ex.mya_layer_count(e);
  ex.mya_history_begin_layer(e, layer);
  ex.mya_brush_begin(e, layer, pp[0], 3, 40, 0.7, 1, red, 0, 1, 1, 0, 0);
  ex.mya_brush_append(e, pp[0], 3);
  ex.mya_brush_end(e);
  const lbl = alloc(enc.encode("笔画"));
  ex.mya_history_commit(e, lbl[0], lbl[1]);
  ex.mya_composite(e, slot);
  if (i % 25 === 0) {
    console.log(`第 ${i} 笔: ${mb(ex.memory.buffer.byteLength)}（历史 ${ex.mya_history_undo_depth(e)}）`);
  }
}
console.log("结束内存: " + mb(ex.memory.buffer.byteLength));
// 撤销 20 步
for (let i = 0; i < 20; i++) ex.mya_history_undo(e);
console.log("撤销 20 步后: " + mb(ex.memory.buffer.byteLength));
ex.mya_destroy(e);
console.log("真实文档压力测试完成 ✔");

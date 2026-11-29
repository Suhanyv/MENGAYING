// 150 笔压力测试：观察内存增长 / 复现引擎崩溃
import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const wasmPath = path.join(__dirname, "..", "target", "wasm32-unknown-unknown", "release", "mengaying_engine.wasm");
const bytes = readFileSync(wasmPath);
const { instance } = await WebAssembly.instantiate(bytes, {});
const ex = instance.exports;
const u8 = () => new Uint8Array(ex.memory.buffer);
const mem = () => new DataView(ex.memory.buffer);

function alloc(data) {
  const p = ex.mya_alloc(data.length || 1);
  if (p === 0) throw new Error("arena OOM");
  u8().set(data, p);
  return [p, data.length];
}
const enc = new TextEncoder();
const mb = (n) => (n / 1024 / 1024).toFixed(1) + "MB";

const e = ex.mya_create(1920, 1080, 0);
const slot = ex.mya_alloc(16);
ex.mya_add_layer(e, 0, 0);
ex.mya_add_layer(e, 0, 0);
console.log("图层数: " + ex.mya_layer_count(e) + "，初始内存: " + mb(ex.memory.buffer.byteLength));

const red = (255 << 24) | (0 << 16) | (0 << 8) | 255;
const pts = new Float32Array([100, 100, 1, 0, 0, 300, 200, 1, 20, 10, 600, 400, 1, -20, -10]);
const pbuf = alloc(new Uint8Array(pts.buffer));

let failed = false;
for (let i = 0; i < 150; i++) {
  try {
    const layer = i % 3;
    ex.mya_history_begin_layer(e, layer);
    ex.mya_brush_begin(e, layer, pbuf[0], 3, 40, 0.7, 1, red, 0, 1, 1, 0, 0);
    ex.mya_brush_append(e, pbuf[0], 3);
    ex.mya_brush_end(e);
    const lbl = alloc(enc.encode("笔画"));
    ex.mya_history_commit(e, lbl[0], lbl[1]);
    if (i % 10 === 0) ex.mya_composite(e, slot);
    if (i % 25 === 0) {
      console.log(`第 ${i} 笔后内存: ${mb(ex.memory.buffer.byteLength)}，历史深度: ${ex.mya_history_undo_depth(e)}`);
    }
  } catch (err) {
    console.log(`第 ${i} 笔崩溃: ${err}`);
    failed = true;
    break;
  }
}
console.log("结束内存: " + mb(ex.memory.buffer.byteLength));
// 撤销到底
try {
  for (let i = 0; i < 40; i++) ex.mya_history_undo(e);
  console.log("撤销 40 步 OK，内存: " + mb(ex.memory.buffer.byteLength));
} catch (err) {
  console.log("撤销时崩溃: " + err);
  failed = true;
}
ex.mya_destroy(e);

// 阶段 2：模拟真实流程（加图层 = 全量快照 + 笔画）
console.log("--- 阶段 2：交替加图层/笔画（全量快照压力）---");
const e2 = ex.mya_create(1920, 1080, 0);
const slot2 = ex.mya_alloc(16);
let failed2 = false;
for (let i = 0; i < 24; i++) {
  try {
    ex.mya_history_begin(e2);
    ex.mya_add_layer(e2, 0, 0);
    const lbl2 = alloc(enc.encode("加图层"));
    ex.mya_history_commit(e2, lbl2[0], lbl2[1]);
    for (let s = 0; s < 6; s++) {
      const layer = (i * 7 + s) % (ex.mya_layer_count(e2) || 1);
      ex.mya_history_begin_layer(e2, layer);
      ex.mya_brush_begin(e2, layer, pbuf[0], 3, 40, 0.7, 1, red, 0, 1, 1, 0, 0);
      ex.mya_brush_append(e2, pbuf[0], 3);
      ex.mya_brush_end(e2);
      const lbl3 = alloc(enc.encode("笔画"));
      ex.mya_history_commit(e2, lbl3[0], lbl3[1]);
    }
    ex.mya_composite(e2, slot2);
    if (i % 6 === 0) {
      console.log(`第 ${i + 1} 轮（${ex.mya_layer_count(e2)} 层）内存: ${mb(ex.memory.buffer.byteLength)}，历史: ${ex.mya_history_undo_depth(e2)}`);
    }
  } catch (err) {
    console.log(`第 ${i + 1} 轮崩溃: ${err}`);
    failed2 = true;
    break;
  }
}
console.log("阶段 2 结束内存: " + mb(ex.memory.buffer.byteLength));
ex.mya_destroy(e2);
console.log(failed || failed2 ? "压力测试失败 ✘" : "压力测试通过 ✔");
process.exit(failed || failed2 ? 1 : 0);

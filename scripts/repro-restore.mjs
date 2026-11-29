// 用真实 autosave.mya 复现：恢复 → 画第一笔 → 加图层 → 撤销
import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const wasmPath = path.join(__dirname, "..", "target", "wasm32-unknown-unknown", "release", "mengaying_engine.wasm");
const autoPath = process.argv[2] ?? "F:\\MENGAYINGData\\autosave.mya";

const bytes = readFileSync(wasmPath);
const { instance } = await WebAssembly.instantiate(bytes, {});
const ex = instance.exports;
const mem = () => new DataView(ex.memory.buffer);
const u8 = () => new Uint8Array(ex.memory.buffer);
const enc = new TextEncoder();

function alloc(data) {
  const p = ex.mya_alloc(data.length || 1);
  if (p === 0) throw new Error("arena OOM at " + data.length);
  u8().set(data, p);
  return [p, data.length];
}
function call(name, fn) {
  try {
    fn();
    console.log("OK   " + name);
  } catch (e) {
    console.log("FAIL " + name + " :: " + e);
    process.exit(2);
  }
}

console.log("autosave: " + autoPath + " (" + readFileSync(autoPath).length + " bytes)");
const e = ex.mya_create(4, 4, 0);
const slot = ex.mya_alloc(16);

// 1. 恢复
const ab = readFileSync(autoPath);
const abuf = alloc(ab);
call("load_project", () => {
  if (ex.mya_load_project(e, abuf[0], abuf[1]) !== 1) throw new Error("load failed");
});
console.log("  图层数: " + ex.mya_layer_count(e));

// 2. 第一笔（模拟前端流程，点格式：x, y, pressure, tiltX, tiltY）
call("history_begin_layer(0)", () => ex.mya_history_begin_layer(e, 0));
const pts = new Float32Array([100, 100, 1, 0, 0, 120, 110, 1, 25, 10, 150, 130, 1, -25, -10]);
const pbuf = alloc(new Uint8Array(pts.buffer));
const red = (255 << 24) | (0 << 16) | (0 << 8) | 255;
call("brush_begin", () => {
  if (ex.mya_brush_begin(e, 0, pbuf[0], 3, 24, 0.8, 1.0, red, 0, 1, 1, 0, 0) !== 1) throw new Error("brush_begin failed");
});
call("composite(笔画中)", () => ex.mya_composite(e, slot));
call("brush_append", () => ex.mya_brush_append(e, pbuf[0], 3));
call("brush_end", () => ex.mya_brush_end(e));
const lbl = alloc(enc.encode("笔画"));
call("history_commit", () => ex.mya_history_commit(e, lbl[0], lbl[1]));
call("composite(笔画后)", () => ex.mya_composite(e, slot));

// 3. 加图层 × 10
for (let i = 0; i < 10; i++) {
  const nm = alloc(enc.encode("图层 " + i));
  call("add_layer #" + i, () => {
    if (ex.mya_add_layer(e, nm[0], nm[1]) === 0xffffffff) throw new Error("add_layer failed");
  });
  call("history_begin(full)", () => ex.mya_history_begin(e));
  call("history_commit #" + i, () => ex.mya_history_commit(e, lbl[0], lbl[1]));
}

// 4. 撤销 / 重做
call("undo", () => ex.mya_history_undo(e));
call("undo", () => ex.mya_history_undo(e));
call("redo", () => ex.mya_history_redo(e));

console.log("复现通过（未崩溃）");
ex.mya_destroy(e);
process.exit(0);

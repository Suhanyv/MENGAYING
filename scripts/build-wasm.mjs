// Builds the Rust engine to WASM and copies it to public/engine/engine.wasm
import { spawnSync } from "node:child_process";
import { mkdirSync, copyFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(__dirname, "..");

const env = {
  ...process.env,
  CARGO_HOME: process.env.CARGO_HOME || "F:\\cargo",
  RUSTUP_HOME: process.env.RUSTUP_HOME || "F:\\rustup",
  TEMP: "F:\\temp",
  TMP: "F:\\temp",
};

const cargo = process.env.CARGO || "F:\\cargo\\bin\\cargo.exe";

const res = spawnSync(
  cargo,
  ["build", "--release", "--target", "wasm32-unknown-unknown", "-p", "mengaying-engine"],
  { cwd: root, env, stdio: "inherit", shell: false },
);
if (res.status !== 0) process.exit(res.status ?? 1);

const outDir = path.join(root, "public", "engine");
mkdirSync(outDir, { recursive: true });
copyFileSync(
  path.join(root, "target", "wasm32-unknown-unknown", "release", "mengaying_engine.wasm"),
  path.join(outDir, "engine.wasm"),
);
console.log("OK: engine.wasm -> public/engine/engine.wasm");

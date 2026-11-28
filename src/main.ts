import "./style.css";
import { loadEngineModule } from "./engine/bridge";
import { App } from "./app";

async function boot(): Promise<void> {
  const root = document.getElementById("app")!;
  try {
    const ex = await loadEngineModule();
    const app = new App(root, ex);
    (window as unknown as { __app: App }).__app = app;
  } catch (err) {
    console.error(err);
    root.innerHTML = `<div class="boot-error"><h2>MENGAYING 启动失败</h2><p>${String(err)}</p></div>`;
  }
}

void boot();

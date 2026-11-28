// 右键上下文菜单（支持滑块/颜色/动作行）

export type CtxRow =
  | {
      kind: "action";
      label: string;
      shortcut?: string;
      disabled?: boolean;
      onClick: () => void;
    }
  | {
      kind: "slider";
      label: string;
      min: number;
      max: number;
      step: number;
      value: number;
      fmt?: (v: number) => string;
      onInput: (v: number) => void;
    }
  | {
      kind: "color";
      label: string;
      value: string;
      onChange: (hex: string) => void;
    };

let current: HTMLElement | null = null;
let cleanup: (() => void) | null = null;

function closeAll(): void {
  current?.remove();
  current = null;
  cleanup?.();
  cleanup = null;
}

export function showContextMenu(x: number, y: number, rows: (CtxRow | "sep")[]): void {
  closeAll();
  const menu = document.createElement("div");
  menu.className = "ctx-menu";

  for (const row of rows) {
    if (row === "sep") {
      const sep = document.createElement("div");
      sep.className = "ctx-sep";
      menu.appendChild(sep);
      continue;
    }
    if (row.kind === "action") {
      const b = document.createElement("button");
      b.className = "ctx-item";
      const lab = document.createElement("span");
      lab.textContent = row.label;
      b.appendChild(lab);
      if (row.shortcut) {
        const k = document.createElement("span");
        k.className = "ctx-shortcut";
        k.textContent = row.shortcut;
        b.appendChild(k);
      }
      b.disabled = Boolean(row.disabled);
      b.addEventListener("click", () => {
        closeAll();
        row.onClick();
      });
      menu.appendChild(b);
    } else if (row.kind === "slider") {
      const line = document.createElement("div");
      line.className = "ctx-slider-row";
      const lab = document.createElement("span");
      lab.className = "ctx-label";
      lab.textContent = row.label;
      const input = document.createElement("input");
      input.type = "range";
      input.min = String(row.min);
      input.max = String(row.max);
      input.step = String(row.step);
      input.value = String(row.value);
      const val = document.createElement("span");
      val.className = "ctx-value";
      const fmt = row.fmt ?? ((v: number) => String(Math.round(v * 100) / 100));
      val.textContent = fmt(row.value);
      input.addEventListener("input", () => {
        const v = Number(input.value);
        val.textContent = fmt(v);
        row.onInput(v);
      });
      line.append(lab, input, val);
      menu.appendChild(line);
    } else {
      const line = document.createElement("div");
      line.className = "ctx-slider-row";
      const lab = document.createElement("span");
      lab.className = "ctx-label";
      lab.textContent = row.label;
      const c = document.createElement("input");
      c.type = "color";
      c.value = row.value;
      c.addEventListener("input", () => row.onChange(c.value));
      line.append(lab, c);
      menu.appendChild(line);
    }
  }

  document.body.appendChild(menu);
  current = menu;

  // 定位（视口内收拢）
  const r = menu.getBoundingClientRect();
  const px = Math.min(x, window.innerWidth - r.width - 8);
  const py = Math.min(y, window.innerHeight - r.height - 8);
  menu.style.left = Math.max(4, px) + "px";
  menu.style.top = Math.max(4, py) + "px";

  // 关闭：点击外部 / Esc / 右键
  const onDown = (e: MouseEvent) => {
    if (!menu.contains(e.target as Node)) closeAll();
  };
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape") closeAll();
  };
  const onCtx = () => closeAll();
  setTimeout(() => {
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey);
    document.addEventListener("contextmenu", onCtx);
  }, 0);
  cleanup = () => {
    document.removeEventListener("mousedown", onDown);
    document.removeEventListener("keydown", onKey);
    document.removeEventListener("contextmenu", onCtx);
  };
}

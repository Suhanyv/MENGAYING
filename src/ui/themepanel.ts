// 主题面板：预设 + 自定义强调色/底色

import type { App } from "../app";
import { t } from "../i18n";
import { THEME_PRESETS } from "../theme";

export class ThemePanel {
  private accentA!: HTMLInputElement;
  private accentB!: HTMLInputElement;
  private bgInput!: HTMLInputElement;

  constructor(private rootEl: HTMLElement, private app: App) {
    this.build();
    this.render();
  }

  private build(): void {
    this.rootEl.innerHTML = "";
    this.rootEl.className = "panel";
    const head = document.createElement("div");
    head.className = "panel-head";
    head.textContent = t("theme.title");
    this.rootEl.appendChild(head);

    // 预设主题
    const prRow = document.createElement("div");
    prRow.className = "theme-presets";
    for (const p of THEME_PRESETS) {
      const chip = document.createElement("button");
      chip.className = "theme-chip";
      chip.title = t(p.nameKey);
      chip.style.background = `linear-gradient(120deg, ${p.def.accentA}, ${p.def.accentB})`;
      chip.addEventListener("click", () => this.app.saveTheme(p.def));
      prRow.appendChild(chip);
    }
    this.rootEl.appendChild(prRow);

    // 自定义
    const mk = (label: string, value: string, onInput: (v: string) => void): HTMLInputElement => {
      const row = document.createElement("div");
      row.className = "theme-row";
      const lab = document.createElement("span");
      lab.className = "ctx-label";
      lab.textContent = label;
      const c = document.createElement("input");
      c.type = "color";
      c.value = value;
      c.addEventListener("input", () => onInput(c.value));
      row.append(lab, c);
      this.rootEl.appendChild(row);
      return c;
    };
    this.accentA = mk(t("theme.accentA"), this.app.state.theme.accentA, (v) =>
      this.app.saveTheme({ ...this.app.state.theme, accentA: v }),
    );
    this.accentB = mk(t("theme.accentB"), this.app.state.theme.accentB, (v) =>
      this.app.saveTheme({ ...this.app.state.theme, accentB: v }),
    );
    this.bgInput = mk(t("theme.bg"), this.app.state.theme.bg, (v) =>
      this.app.saveTheme({ ...this.app.state.theme, bg: v }),
    );

    // 重置
    const reset = document.createElement("button");
    reset.className = "icon-btn wide";
    reset.textContent = t("theme.reset");
    reset.addEventListener("click", () => this.app.resetTheme());
    this.rootEl.appendChild(reset);
  }

  render(): void {
    const th = this.app.state.theme;
    if (this.accentA) this.accentA.value = th.accentA;
    if (this.accentB) this.accentB.value = th.accentB;
    if (this.bgInput) this.bgInput.value = th.bg;
  }
}

// 扩展面板：API 设置 + 发送当前图像给 AI

import type { App } from "../app";
import { t } from "../i18n";
import { MERGED } from "../engine/bridge";
import { getExtensions, loadSettings, saveSettings, type ApiSettings } from "./registry";

export class ApiPanel {
  private url!: HTMLInputElement;
  private key!: HTMLInputElement;
  private model!: HTMLInputElement;
  private prompt!: HTMLTextAreaElement;
  private result!: HTMLElement;
  private sendBtn!: HTMLButtonElement;

  constructor(private rootEl: HTMLElement, private app: App) {
    this.build();
    void this.load();
  }

  private build(): void {
    this.rootEl.innerHTML = "";
    this.rootEl.className = "panel";
    this.rootEl.appendChild(h("div", "panel-head", t("panel.api")));

    const hint = h("div", "api-hint", t("api.hint"));
    this.rootEl.appendChild(hint);

    const mkInput = (labelKey: string, type: string): HTMLInputElement => {
      const row = h("div", "api-row");
      row.appendChild(h("span", "brush-label", t(labelKey)));
      const input = document.createElement("input");
      input.type = type;
      input.className = "api-input";
      row.appendChild(input);
      this.rootEl.appendChild(row);
      return input;
    };
    this.url = mkInput("api.url", "text");
    this.key = mkInput("api.key", "password");
    this.model = mkInput("api.model", "text");

    const saveBtn = h("button", "icon-btn wide", t("api.save"));
    saveBtn.addEventListener("click", () => void this.save());
    this.rootEl.appendChild(saveBtn);

    const proRow = h("div", "api-row");
    proRow.appendChild(h("span", "brush-label", t("api.prompt")));
    this.prompt = document.createElement("textarea");
    this.prompt.className = "api-prompt";
    this.prompt.rows = 3;
    proRow.appendChild(this.prompt);
    this.rootEl.appendChild(proRow);

    this.sendBtn = h("button", "icon-btn wide primary-text", t("api.send")) as HTMLButtonElement;
    this.sendBtn.addEventListener("click", () => void this.send());
    this.rootEl.appendChild(this.sendBtn);

    this.result = h("div", "api-result");
    this.rootEl.appendChild(this.result);
  }

  private settings(): ApiSettings {
    return {
      url: this.url.value.trim(),
      key: this.key.value.trim(),
      model: this.model.value.trim(),
    };
  }

  private async load(): Promise<void> {
    const s = await loadSettings();
    this.url.value = s.url;
    this.key.value = s.key;
    this.model.value = s.model;
  }

  private async save(): Promise<void> {
    await saveSettings(this.settings());
    this.app.toast(t("api.save"));
  }

  private async send(): Promise<void> {
    const ext = getExtensions()[0];
    if (!ext) return;
    const png = this.app.engine.encodePng(MERGED);
    if (!png.length) {
      this.result.textContent = t("api.error", { err: "PNG" });
      return;
    }
    this.sendBtn.disabled = true;
    this.result.textContent = t("api.thinking");
    try {
      const out = await ext.run(png, this.prompt.value || "请描述这张图", this.settings());
      this.result.textContent = out;
    } catch (err) {
      this.result.textContent = t("api.error", { err: String(err) });
    } finally {
      this.sendBtn.disabled = false;
    }
  }
}

function h(tag: string, cls: string, text?: string): HTMLElement {
  const el = document.createElement(tag);
  el.className = cls;
  if (text !== undefined) el.textContent = text;
  return el;
}

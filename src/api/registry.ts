// 扩展注册表 + 内置扩展（AI 辅助）

import { apiRequest, responseJson, responseText } from "./client";
import { bytesToB64 } from "../util";
import { isTauri } from "../util";
import { t } from "../i18n";

export interface ApiSettings {
  url: string;
  key: string;
  model: string;
}

export interface Extension {
  id: string;
  nameKey: string;
  run(png: Uint8Array, prompt: string, settings: ApiSettings): Promise<string>;
}

const registry: Extension[] = [];

export function registerExtension(ext: Extension): void {
  registry.push(ext);
}

export function getExtensions(): Extension[] {
  return registry;
}

export async function loadSettings(): Promise<ApiSettings> {
  const fallback = { url: "", key: "", model: "" };
  try {
    if (isTauri()) {
      const { invoke } = await import("@tauri-apps/api/core");
      const json = (await invoke("settings_get")) as string;
      const parsed = JSON.parse(json || "{}");
      return { ...fallback, ...parsed };
    }
    const raw = localStorage.getItem("mengaying.api");
    return raw ? { ...fallback, ...JSON.parse(raw) } : fallback;
  } catch {
    return fallback;
  }
}

export async function saveSettings(s: ApiSettings): Promise<void> {
  const json = JSON.stringify(s);
  if (isTauri()) {
    const { invoke } = await import("@tauri-apps/api/core");
    const cur = JSON.parse(((await invoke("settings_get")) as string) || "{}") as Record<string, unknown>;
    Object.assign(cur, s);
    await invoke("settings_set", { json: JSON.stringify(cur) });
  } else {
    localStorage.setItem("mengaying.api", json);
  }
}

/** 内置扩展：OpenAI 兼容视觉对话 */
registerExtension({
  id: "ai-chat",
  nameKey: "api.send",
  async run(png: Uint8Array, prompt: string, settings: ApiSettings): Promise<string> {
    const base = (settings.url || "").trim().replace(/\/+$/, "");
    if (!base) throw new Error(t("api.error", { err: t("api.url") + "?" }));
    const dataUrl = "data:image/png;base64," + bytesToB64(png);
    const resp = await apiRequest({
      url: base + "/chat/completions",
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        ...(settings.key ? { Authorization: `Bearer ${settings.key}` } : {}),
      },
      body: JSON.stringify({
        model: settings.model || "gpt-4o-mini",
        messages: [
          {
            role: "user",
            content: [
              { type: "text", text: prompt },
              { type: "image_url", image_url: { url: dataUrl } },
            ],
          },
        ],
        max_tokens: 1024,
      }),
      timeoutSecs: 180,
    });
    if (!resp.ok) {
      throw new Error(`HTTP ${resp.status}: ${responseText(resp).slice(0, 300)}`);
    }
    const data = responseJson<{
      choices?: { message?: { content?: string } }[];
      error?: { message?: string };
    }>(resp);
    if (data.error?.message) throw new Error(data.error.message);
    return data.choices?.[0]?.message?.content ?? JSON.stringify(data).slice(0, 500);
  },
});

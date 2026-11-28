import zh from "./zh";
import en from "./en";

export type Lang = "zh" | "en";

const dicts: Record<Lang, Record<string, string>> = { zh, en };
const STORE_KEY = "mengaying.lang";

function detect(): Lang {
  const saved = localStorage.getItem(STORE_KEY);
  if (saved === "zh" || saved === "en") return saved;
  return navigator.language.toLowerCase().startsWith("zh") ? "zh" : "en";
}

let current: Lang = detect();

export function t(key: string, params?: Record<string, string | number>): string {
  let s: string = dicts[current][key] ?? dicts.zh[key] ?? key;
  if (params) {
    for (const [k, v] of Object.entries(params)) {
      s = s.split(`{${k}}`).join(String(v));
    }
  }
  return s;
}

export function setLang(l: Lang): void {
  current = l;
  localStorage.setItem(STORE_KEY, l);
}

export function getLang(): Lang {
  return current;
}

/** 重新渲染所有带 data-i18n 的文本 */
export function applyI18n(root: ParentNode = document): void {
  root.querySelectorAll<HTMLElement>("[data-i18n]").forEach((el) => {
    el.textContent = t(el.dataset.i18n!);
  });
  root.querySelectorAll<HTMLElement>("[data-i18n-title]").forEach((el) => {
    el.title = t(el.dataset.i18nTitle!);
  });
}

// 主题引擎：强调色/底色 → 全套 CSS 变量（面板色、边框、弹窗、渐变、画布背景自动推导）

export interface ThemeDef {
  accentA: string;
  accentB: string;
  bg: string;
  text?: string;
}

export const DEFAULT_THEME: ThemeDef = { accentA: "#6d8df2", accentB: "#e97ab5", bg: "#151827" };

export const THEME_PRESETS: { id: string; nameKey: string; def: ThemeDef }[] = [
  { id: "space", nameKey: "theme.preset.space", def: { accentA: "#6d8df2", accentB: "#e97ab5", bg: "#151827" } },
  { id: "violet", nameKey: "theme.preset.violet", def: { accentA: "#9a6ff0", accentB: "#4fd1c5", bg: "#191327" } },
  { id: "mint", nameKey: "theme.preset.mint", def: { accentA: "#34d399", accentB: "#60a5fa", bg: "#12211f" } },
  { id: "sunset", nameKey: "theme.preset.sunset", def: { accentA: "#f59e0b", accentB: "#ef5f8d", bg: "#211a15" } },
  { id: "graphite", nameKey: "theme.preset.graphite", def: { accentA: "#8e94a3", accentB: "#c2c8d4", bg: "#18191c" } },
];

function hexToRgb(hex: string): [number, number, number] {
  const m = /^#?([0-9a-f]{6})$/i.exec(hex.trim());
  if (!m) return [0, 0, 0];
  const n = parseInt(m[1], 16);
  return [(n >> 16) & 0xff, (n >> 8) & 0xff, n & 0xff];
}

export function mix(a: string, b: string, t: number): string {
  const ca = hexToRgb(a);
  const cb = hexToRgb(b);
  const c = ca.map((v, i) => Math.round(v + (cb[i] - v) * t));
  return "#" + c.map((v) => v.toString(16).padStart(2, "0")).join("");
}

export function withAlpha(hex: string, alpha: number): string {
  const [r, g, b] = hexToRgb(hex);
  return `rgba(${r}, ${g}, ${b}, ${alpha})`;
}

/** 应用主题：写入 CSS 变量（全部派生色自动计算） */
export function applyTheme(def: ThemeDef): void {
  const mid = mix(def.accentA, def.accentB, 0.55);
  const text = def.text ?? "#eef0f8";
  const root = document.documentElement.style;
  const set = (k: string, v: string) => root.setProperty(k, v);
  set("--bg", def.bg);
  set("--bg-panel", mix(def.bg, "#ffffff", 0.045));
  set("--bg-hover", mix(def.bg, "#ffffff", 0.09));
  set("--bg-active", mix(def.bg, "#ffffff", 0.16));
  set("--border", mix(def.bg, "#ffffff", 0.2));
  set("--pop", mix(def.bg, "#ffffff", 0.08));
  set("--text", text);
  set("--muted", mix(def.bg, text, 0.52));
  set("--accent", def.accentA);
  set("--accent-2", def.accentB);
  set("--accent-soft", withAlpha(def.accentA, 0.16));
  set("--grad", `linear-gradient(120deg, ${def.accentA} 0%, ${mid} 55%, ${def.accentB} 100%)`);
  set("--canvasA", mix(def.accentA, "#ffffff", 0.78));
  set("--canvasB", mix(mid, "#ffffff", 0.78));
  set("--canvasC", mix(def.accentB, "#ffffff", 0.78));
}

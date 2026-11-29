// 快捷键系统：默认绑定 + 自定义覆盖 + 格式化/匹配

export interface Binding {
  ctrl: boolean;
  alt: boolean;
  shift: boolean;
  /** e.key 小写，如 "z"、"delete"、"+"、"f1" */
  key: string;
}

export interface ShortcutAction {
  id: string;
  labelKey: string;
  default: Binding;
}

const K = (key: string, mods: { ctrl?: boolean; alt?: boolean; shift?: boolean } = {}): Binding => ({
  ctrl: mods.ctrl ?? false,
  alt: mods.alt ?? false,
  shift: mods.shift ?? false,
  key,
});

export const SHORTCUT_ACTIONS: ShortcutAction[] = [
  { id: "tool.brush", labelKey: "tool.brush", default: K("b") },
  { id: "tool.eraser", labelKey: "tool.eraser", default: K("e") },
  { id: "tool.eyedropper", labelKey: "tool.eyedropper", default: K("i") },
  { id: "tool.rectSel", labelKey: "tool.rectSel", default: K("m") },
  { id: "tool.ellipseSel", labelKey: "tool.ellipseSel", default: K("o") },
  { id: "tool.lasso", labelKey: "tool.lasso", default: K("l") },
  { id: "tool.wand", labelKey: "tool.wand", default: K("w") },
  { id: "tool.text", labelKey: "tool.text", default: K("t") },
  { id: "tool.move", labelKey: "tool.move", default: K("v") },
  { id: "tool.bucket", labelKey: "tool.bucket", default: K("g") },
  { id: "tool.gradient", labelKey: "tool.gradient", default: K("q") },
  { id: "tool.crop", labelKey: "tool.crop", default: K("c") },
  { id: "tool.shape", labelKey: "tool.shape", default: K("u") },
  { id: "tool.hand", labelKey: "tool.hand", default: K("h") },
  { id: "tool.zoom", labelKey: "tool.zoom", default: K("z") },
  { id: "undo", labelKey: "edit.undo", default: K("z", { ctrl: true }) },
  { id: "redo", labelKey: "edit.redo", default: K("y", { ctrl: true }) },
  { id: "cut", labelKey: "edit.cut", default: K("x", { ctrl: true }) },
  { id: "copy", labelKey: "edit.copy", default: K("c", { ctrl: true }) },
  { id: "paste", labelKey: "edit.paste", default: K("v", { ctrl: true }) },
  { id: "freeTransform", labelKey: "edit.freeTransform", default: K("t", { ctrl: true }) },
  { id: "selectAll", labelKey: "select.all", default: K("a", { ctrl: true }) },
  { id: "selectNone", labelKey: "select.none", default: K("d", { ctrl: true }) },
  { id: "selectInvert", labelKey: "select.invert", default: K("i", { ctrl: true, shift: true }) },
  { id: "clearSel", labelKey: "edit.clearSel", default: K("delete") },
  { id: "newDoc", labelKey: "file.new", default: K("n", { ctrl: true }) },
  { id: "open", labelKey: "file.open", default: K("o", { ctrl: true }) },
  { id: "save", labelKey: "file.saveProject", default: K("s", { ctrl: true }) },
  { id: "saveAs", labelKey: "file.saveProjectAs", default: K("s", { ctrl: true, shift: true }) },
  { id: "exportPng", labelKey: "file.exportPng", default: K("e", { ctrl: true }) },
  { id: "fit", labelKey: "view.fit", default: K("0", { ctrl: true }) },
  { id: "actual", labelKey: "view.actual", default: K("1", { ctrl: true }) },
  { id: "zoomIn", labelKey: "view.zoomIn", default: K("+") },
  { id: "zoomOut", labelKey: "view.zoomOut", default: K("-") },
  { id: "brushSizeUp", labelKey: "sc.brushSizeUp", default: K("]") },
  { id: "brushSizeDown", labelKey: "sc.brushSizeDown", default: K("[") },
  { id: "help", labelKey: "help.shortcuts", default: K("f1") },
];

export function formatBinding(b: Binding): string {
  const parts: string[] = [];
  if (b.ctrl) parts.push("Ctrl");
  if (b.alt) parts.push("Alt");
  if (b.shift) parts.push("Shift");
  parts.push(b.key.length === 1 ? b.key.toUpperCase() : b.key);
  return parts.join("+");
}

export function matchBinding(b: Binding, e: KeyboardEvent): boolean {
  const k = e.key.toLowerCase();
  return (
    b.key === k &&
    b.ctrl === (e.ctrlKey || e.metaKey) &&
    b.alt === e.altKey &&
    b.shift === e.shiftKey
  );
}

export function bindingEquals(a: Binding, b: Binding): boolean {
  return a.key === b.key && a.ctrl === b.ctrl && a.alt === b.alt && a.shift === b.shift;
}

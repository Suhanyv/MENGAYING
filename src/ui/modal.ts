// 通用模态对话框

import { t } from "../i18n";

export interface Field {
  key: string;
  label: string;
  type: "number" | "range" | "text" | "select" | "color" | "checkbox";
  value?: string | number | boolean;
  min?: number;
  max?: number;
  step?: number;
  options?: { value: string; label: string }[];
}

export interface ModalButton {
  id: string;
  label: string;
  primary?: boolean;
}

export function showModal(opts: {
  title: string;
  fields?: Field[];
  buttons?: ModalButton[];
  onSubmit: (values: Record<string, string | number | boolean>) => void;
  onChange?: (values: Record<string, string | number | boolean>) => void;
  onCancel?: () => void;
}): void {
  const mask = document.createElement("div");
  mask.className = "modal-mask";

  const box = document.createElement("div");
  box.className = "modal";

  const title = document.createElement("h3");
  title.className = "modal-title";
  title.textContent = opts.title;
  box.appendChild(title);

  const values: Record<string, string | number | boolean> = {};
  const fields = document.createElement("div");
  fields.className = "modal-fields";
  for (const f of opts.fields ?? []) {
    const row = document.createElement("label");
    row.className = "modal-field";
    const lab = document.createElement("span");
    lab.textContent = f.label;
    row.appendChild(lab);
    let input: HTMLInputElement | HTMLSelectElement;
    if (f.type === "select") {
      const sel = document.createElement("select");
      for (const o of f.options ?? []) {
        const op = document.createElement("option");
        op.value = o.value;
        op.textContent = o.label;
        if (o.value === String(f.value)) op.selected = true;
        sel.appendChild(op);
      }
      input = sel;
      values[f.key] = String(f.value ?? f.options?.[0]?.value ?? "");
      input.addEventListener("change", () => (values[f.key] = sel.value));
    } else {
      input = document.createElement("input");
      input.type = f.type;
      if (f.min !== undefined) input.min = String(f.min);
      if (f.max !== undefined) input.max = String(f.max);
      if (f.step !== undefined) input.step = String(f.step);
      if (f.value !== undefined) input.value = String(f.value);
      if (f.type === "checkbox") {
        const cb = input as HTMLInputElement;
        cb.checked = Boolean(f.value);
        values[f.key] = cb.checked;
        cb.addEventListener("change", () => {
          values[f.key] = cb.checked;
          opts.onChange?.(values);
        });
      } else if (f.type === "number" || f.type === "range") {
        values[f.key] = Number(f.value ?? 0);
        input.addEventListener("input", () => {
          values[f.key] = Number(input.value) || 0;
          opts.onChange?.(values);
        });
      } else {
        values[f.key] = String(f.value ?? "");
        input.addEventListener("input", () => {
          values[f.key] = (input as HTMLInputElement).value;
          opts.onChange?.(values);
        });
      }
    }
    row.appendChild(input);
    fields.appendChild(row);
  }
  box.appendChild(fields);

  const btns = document.createElement("div");
  btns.className = "modal-buttons";
  const buttons = opts.buttons ?? [
    { id: "ok", label: t("dialog.ok"), primary: true },
    { id: "cancel", label: t("dialog.cancel") },
  ];
  const close = () => mask.remove();
  const cancel = () => {
    close();
    opts.onCancel?.();
  };
  const submit = () => {
    close();
    opts.onSubmit(values);
  };
  for (const b of buttons) {
    const btn = document.createElement("button");
    btn.textContent = b.label;
    btn.className = b.primary ? "primary" : "";
    btn.addEventListener("click", () => (b.id === "cancel" ? cancel() : submit()));
    btns.appendChild(btn);
  }
  box.appendChild(btns);

  mask.appendChild(box);
  mask.addEventListener("mousedown", (e) => {
    if (e.target === mask) cancel();
  });
  document.body.appendChild(mask);

  // 回车提交
  box.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && !(e.target instanceof HTMLTextAreaElement)) submit();
    if (e.key === "Escape") cancel();
  });
  const first = box.querySelector<HTMLElement>("input,select");
  first?.focus();
}

export function confirm(title: string, text: string, onOk: () => void): void {
  const mask = document.createElement("div");
  mask.className = "modal-mask";
  const box = document.createElement("div");
  box.className = "modal";
  const h = document.createElement("h3");
  h.className = "modal-title";
  h.textContent = title;
  const p = document.createElement("p");
  p.className = "modal-text";
  p.textContent = text;
  const btns = document.createElement("div");
  btns.className = "modal-buttons";
  const ok = document.createElement("button");
  ok.className = "primary";
  ok.textContent = t("dialog.ok");
  const cancel = document.createElement("button");
  cancel.textContent = t("dialog.cancel");
  const close = () => mask.remove();
  ok.addEventListener("click", () => {
    close();
    onOk();
  });
  cancel.addEventListener("click", close);
  btns.append(ok, cancel);
  box.append(h, p, btns);
  mask.appendChild(box);
  mask.addEventListener("mousedown", (e) => {
    if (e.target === mask) close();
  });
  document.body.appendChild(mask);
}

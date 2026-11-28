// 常用小工具

export function bytesToB64(bytes: Uint8Array): string {
  let bin = "";
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    bin += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(bin);
}

export function b64ToBytes(b64: string): Uint8Array {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

export function b64ToText(b64: string): string {
  return new TextDecoder().decode(b64ToBytes(b64));
}

export function isTauri(): boolean {
  return "__TAURI_INTERNALS__" in window;
}

export function clamp(v: number, lo: number, hi: number): number {
  return Math.min(hi, Math.max(lo, v));
}

// ---------- 系统剪贴板（图像） ----------

/** 写 PNG 到系统剪贴板 */
export async function clipboardWriteImage(png: Uint8Array): Promise<void> {
  if (isTauri()) {
    const { writeImage } = await import("@tauri-apps/plugin-clipboard-manager");
    await writeImage(new Uint8Array(png));
    return;
  }
  try {
    const blob = new Blob([png.buffer as ArrayBuffer], { type: "image/png" });
    await navigator.clipboard.write([new ClipboardItem({ "image/png": blob })]);
  } catch {
    // 浏览器权限不足时静默失败
  }
}

/** 读系统剪贴板图像 → { w, h, rgba } */
export async function clipboardReadImage(): Promise<{ w: number; h: number; rgba: Uint8Array } | null> {
  if (isTauri()) {
    try {
      const { readImage } = await import("@tauri-apps/plugin-clipboard-manager");
      const img = await readImage();
      if (!img) return null;
      const rgba = await img.rgba();
      const size = await img.size();
      return { w: size.width, h: size.height, rgba: new Uint8Array(rgba) };
    } catch {
      return null;
    }
  }
  try {
    const items = await navigator.clipboard.read();
    for (const item of items) {
      if (item.types.includes("image/png")) {
        const blob = await item.getType("image/png");
        const buf = new Uint8Array(await blob.arrayBuffer());
        const img = await decodeImageToCanvas(buf);
        if (img) return img;
      }
    }
    return null;
  } catch {
    return null;
  }
}

function decodeImageToCanvas(bytes: Uint8Array): Promise<{ w: number; h: number; rgba: Uint8Array } | null> {
  return new Promise((resolve) => {
    const blob = new Blob([bytes.buffer as ArrayBuffer], { type: "image/png" });
    const url = URL.createObjectURL(blob);
    const im = new Image();
    im.onload = () => {
      const c = document.createElement("canvas");
      c.width = im.naturalWidth;
      c.height = im.naturalHeight;
      const ctx = c.getContext("2d")!;
      ctx.drawImage(im, 0, 0);
      const data = ctx.getImageData(0, 0, c.width, c.height).data;
      resolve({ w: c.width, h: c.height, rgba: new Uint8Array(data) });
      URL.revokeObjectURL(url);
    };
    im.onerror = () => {
      resolve(null);
      URL.revokeObjectURL(url);
    };
    im.src = url;
  });
}

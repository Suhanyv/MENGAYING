// 外部 API 客户端（Tauri 代理，浏览器环境直接 fetch 兜底）

import { b64ToText, bytesToB64, isTauri } from "../util";

export interface ApiResponse {
  status: number;
  headers: [string, string][];
  body_base64: string;
  ok: boolean;
  error: string | null;
}

export async function apiRequest(req: {
  url: string;
  method: string;
  headers?: Record<string, string>;
  body?: Uint8Array | string;
  timeoutSecs?: number;
}): Promise<ApiResponse> {
  if (isTauri()) {
    const { invoke } = await import("@tauri-apps/api/core");
    const body = typeof req.body === "string" ? new TextEncoder().encode(req.body) : req.body;
    return (await invoke("api_request", {
      url: req.url,
      method: req.method,
      headers: req.headers ?? {},
      bodyBase64: body ? bytesToB64(body) : null,
      timeoutSecs: req.timeoutSecs ?? 120,
    })) as ApiResponse;
  }
  const resp = await fetch(req.url, {
    method: req.method,
    headers: req.headers,
    body: req.body as BodyInit | undefined,
  });
  const buf = new Uint8Array(await resp.arrayBuffer());
  return {
    status: resp.status,
    headers: [],
    body_base64: bytesToB64(buf),
    ok: resp.ok,
    error: null,
  };
}

export async function apiRequestJson(url: string, method: string, headers: Record<string, string>, bodyObj: unknown): Promise<ApiResponse> {
  return apiRequest({ url, method, headers, body: JSON.stringify(bodyObj) });
}

export function responseText(resp: ApiResponse): string {
  return b64ToText(resp.body_base64);
}

export function responseJson<T = unknown>(resp: ApiResponse): T {
  return JSON.parse(responseText(resp)) as T;
}

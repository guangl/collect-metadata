import { diagnosticId, errorText } from "../types";

declare global {
  interface Window {
    __TAURI__?: {
      core?: { invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> };
    };
  }
}

export const invoke = window.__TAURI__?.core?.invoke;
export const isDesktop = Boolean(invoke);

function httpHint(status: number): string {
  if (status === 401 || status === 403) return "请确认登录状态和访问权限。";
  if (status === 404 || status === 405) return "请检查反向代理路径，并确认页面与服务端版本一致。";
  if (status === 413) return "请缩小本次提交范围，或检查反向代理的请求大小限制。";
  if (status === 429) return "请求过于频繁，请稍后重试。";
  if (status >= 500) return "请检查 Web 服务、反向代理及应用日志。";
  return "请刷新页面后重试，仍失败时查看应用日志。";
}

export async function request<T>(route: string, options?: RequestInit): Promise<T> {
  let response: Response;
  try {
    response = await fetch(route, options);
  } catch {
    throw new Error(errorText("无法连接 Collect Metadata Web。请确认服务在线、网络可达，恢复后重新操作。", "NETWORK_UNREACHABLE"));
  }
  const id = diagnosticId(response.headers.get("x-request-id"));
  if (!response.ok) {
    const result = await response.json().catch(() => null);
    const message = typeof result?.error === "string" && result.error.trim()
      ? result.error
      : `服务请求失败（HTTP ${response.status}）。${httpHint(response.status)}`;
    throw new Error(errorText({
      error: message,
      code: result?.code,
      diagnostic_id: diagnosticId(result?.diagnostic_id) ?? id,
    }, `HTTP_${response.status}`));
  }
  if (response.status === 204) return undefined as T;
  try {
    return await response.json();
  } catch {
    throw new Error(errorText({
      code: "INVALID_RESPONSE",
      error: "Web 返回了无效的响应。请检查反向代理是否转到了登录页，并确认服务端版本。",
      diagnostic_id: id,
    }));
  }
}

export function post<T>(path: string, data: unknown) {
  return request<T>(path, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(data),
  });
}

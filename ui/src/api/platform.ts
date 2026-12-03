import type { LookupResponse } from "../types";
import { invoke } from "./transport";

export function desktopLogDirectory(): Promise<string> {
  return invoke!("desktop_log_directory");
}

export function openDesktopLogs(): Promise<void> {
  return invoke!("open_desktop_logs");
}

export async function openUrl(url: string): Promise<void> {
  if (invoke) await invoke("plugin:opener|open_url", { url });
}

export async function exportJson(response: LookupResponse, code: string): Promise<boolean> {
  const data = { ...response.record, ...(response.saved && { snapshot: response.saved }) };
  if (invoke) return invoke("export_json", { code, document: data });

  const blob = new Blob([JSON.stringify(data, null, 2), "\n"], { type: "application/json" });
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.download = code.replace(/[^a-z0-9-]/gi, "-") + ".json";
  link.href = url;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
  return true;
}

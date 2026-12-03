import type { LookupResponse, MediaType, Snapshot } from "../types";
import { invoke, post, request } from "./transport";

export function getHistory(
  before: number | null,
  kind: MediaType | null,
  language: string | null,
): Promise<Snapshot[]> {
  if (invoke) return invoke("history", { before, kind, language });
  const params = new URLSearchParams();
  if (before !== null) params.set("before", String(before));
  if (kind !== null) params.set("kind", kind);
  if (language !== null) params.set("language", language);
  return request("/api/history?" + params);
}

export function getHistoryLanguages(): Promise<string[]> {
  return invoke ? invoke("history_languages") : request("/api/history/languages");
}

export function clearHistory(): Promise<number> {
  return invoke ? invoke("clear_history") : post("/api/history/clear", null);
}

export function loadSnapshot(id: number): Promise<LookupResponse> {
  return invoke
    ? invoke("load_snapshot", { id })
    : request("/api/history/" + encodeURIComponent(id));
}

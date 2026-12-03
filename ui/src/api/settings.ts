import { errorText } from "../types";
import type { CredentialStatus, EmbyInput, EmbySettingsView, OutputOptions, OutputSettingsView, StorageStatus } from "../types";
import { invoke, post, request } from "./transport";

export async function getStorageStatus(): Promise<StorageStatus> {
  if (invoke) {
    if (!(await invoke<boolean>("storage_configured"))) return "none";
    await invoke("check_storage");
  } else {
    return await request<"none" | undefined>("/api/settings/postgres", { cache: "no-store" }) ?? "ready";
  }
  return "ready";
}

export function configureDatabase(url: string): Promise<void> {
  if (!invoke) return Promise.reject(new Error(errorText("请在服务端配置 PostgreSQL。", "STORAGE_SETTINGS_FAILED")));
  return invoke("configure_database", { url });
}

function credentialSettings(provider: "tmdb" | "bangumi") {
  const path = `/api/settings/${provider}`;
  return {
    status(): Promise<CredentialStatus> {
      return invoke ? invoke(`${provider}_status`) : request(path);
    },
    test(credential: string | null): Promise<void> {
      const input = { credential };
      return invoke ? invoke(`test_${provider}`, input) : post(path + "/test", input);
    },
    save(credential: string): Promise<CredentialStatus> {
      const input = { credential };
      return invoke ? invoke(`save_${provider}`, input) : post(path, input);
    },
  };
}

export const { status: getTmdbStatus, test: testTmdb, save: saveTmdb } = credentialSettings("tmdb");
export const { status: getBangumiStatus, test: testBangumi, save: saveBangumi } = credentialSettings("bangumi");

interface LanguageSettingsView {
  languages: string[];
  translation_configured: boolean;
}

export function getLanguageSettings(): Promise<LanguageSettingsView> {
  return invoke ? invoke("language_settings") : request("/api/settings/languages", { cache: "no-store" });
}

export function saveLanguages(languages: string[]): Promise<LanguageSettingsView> {
  return invoke ? invoke("save_languages", { languages }) : post("/api/settings/languages", languages);
}

export function getOutputSettings(): Promise<OutputSettingsView> {
  return invoke ? invoke("output_settings") : request("/api/settings/output", { cache: "no-store" });
}

export function saveOutputSettings(options: OutputOptions): Promise<OutputSettingsView> {
  return invoke ? invoke("save_output_settings", { options }) : post("/api/settings/output", options);
}

export async function pickOutputDirectory(): Promise<string | null> {
  return invoke ? invoke("pick_output_directory") : null;
}

export function getEmbySettings(): Promise<EmbySettingsView> {
  return invoke ? invoke("emby_settings") : request("/api/settings/emby", { cache: "no-store" });
}

export function testEmby(input: EmbyInput): Promise<void> {
  return invoke ? invoke("test_emby", { input }) : post("/api/settings/emby/test", input);
}

export function saveEmby(input: EmbyInput): Promise<EmbySettingsView> {
  return invoke ? invoke("save_emby", { input }) : post("/api/settings/emby", input);
}

export function getAiStatus(): Promise<boolean> {
  return invoke ? invoke("ai_status") : request("/api/settings/ai", { cache: "no-store" });
}

import { errorText } from "../types";
import type { EmbyCredit, EmbyLibraryPreview, EmbyScrapeScope, EmbyScrapeTarget, EmbySeriesPreview, ScrapeSourceLink } from "../types";
import { invoke, post, request } from "./transport";

export function getEmbyCatalog(): Promise<EmbyLibraryPreview[] | null> {
  return invoke ? invoke("emby_catalog") : request("/api/emby/catalog", { cache: "no-store" });
}

export function importEmbyCatalog(): Promise<number> {
  return invoke ? invoke("import_emby_catalog") : post("/api/emby/import-all", null);
}

export function importEmbyLibrary(library: string): Promise<number> {
  return invoke ? invoke("import_emby", { library }) : post("/api/emby/import", library);
}

export function importEmbyItem(id: string, scope: EmbyScrapeScope): Promise<number> {
  return invoke ? invoke("import_emby_item", { id, scope }) :
    post(`/api/emby/items/${encodeURIComponent(id)}/scrape`, scope);
}

export function importEmbySelection(items: { id: string; scope: EmbyScrapeScope }[], useAi: boolean): Promise<number> {
  const input = { items, use_ai: useAi };
  return invoke ? invoke("import_emby_selection", { input }) : post("/api/emby/import-selection", input);
}

export function overwriteEmby(target: EmbyScrapeTarget, replaceImages: boolean): Promise<void> {
  const input = { target, replace_images: replaceImages };
  return invoke ? invoke("overwrite_emby", { input }) : post("/api/emby/overwrite", input);
}

export function refreshEmbyMetadata(target: EmbyScrapeTarget): Promise<void> {
  return invoke ? invoke("refresh_emby_metadata", { target }) : post("/api/emby/refresh", target);
}

export function getMissingEpisodeOverviews(library: string): Promise<Record<string, string[]>> {
  return invoke ? invoke("emby_missing_episode_overviews", { library }) :
    request(`/api/emby/libraries/${encodeURIComponent(library)}/missing-episode-overviews`, { cache: "no-store" });
}

export interface EpisodeOverview {
  overview: string | null;
  source: string | null;
}

export function getEmbyEpisodeOverview(id: string): Promise<EpisodeOverview> {
  return invoke ? invoke("emby_episode_overview", { id }) :
    request(`/api/emby/episodes/${encodeURIComponent(id)}/overview`, { cache: "no-store" });
}

export function getEmbySeries(id: string): Promise<EmbySeriesPreview> {
  return invoke ? invoke("emby_series_preview", { id }) :
    request("/api/emby/series/" + encodeURIComponent(id), { cache: "no-store" });
}

export function getEmbyWorkSources(id: string): Promise<ScrapeSourceLink[]> {
  return invoke ? invoke("emby_work_sources", { id }) :
    request(`/api/emby/items/${encodeURIComponent(id)}/sources`, { cache: "no-store" });
}

export function getEmbyCredits(id: string): Promise<EmbyCredit[]> {
  return invoke ? invoke("emby_credits", { id }) : request(`/api/emby/credits/${encodeURIComponent(id)}`, { cache: "no-store" });
}

export type EmbyImage = "poster" | "backdrop" | "logo" | "landscape" | "episode" | "portrait";

export async function loadEmbyImage(id: string, image: EmbyImage): Promise<string> {
  if (!invoke) throw new Error(errorText("Emby 图片暂不可用。", "EMBY_IMAGE_UNAVAILABLE"));
  const bytes = await invoke<ArrayBuffer | number[]>("emby_preview_image", { id, image });
  const data = Array.isArray(bytes) ? Uint8Array.from(bytes) : new Uint8Array(bytes);
  const type = data[0] === 0xff ? "image/jpeg" : data[0] === 0x89 ? "image/png"
    : data[0] === 0x52 ? "image/webp" : "image/gif";
  return URL.createObjectURL(new Blob([data], { type }));
}

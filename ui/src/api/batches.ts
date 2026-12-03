import type {
  BatchAction, BatchInput, BatchSummary, BatchView, FolderBatchResult, FolderPreview, FolderSelection, FolderWorkResult,
} from "../batch/engine";
import { errorText } from "../types";
import type { Candidate, LookupResponse, MediaProvider, MediaType, WritebackPreview } from "../types";
import { invoke, post, request } from "./transport";

export function createBatch(items: BatchInput[]): Promise<number> {
  return invoke ? invoke("create_batch", { items }) : post("/api/batches", items);
}

export function createAiBatch(items: BatchInput[]): Promise<number> {
  const input = { items };
  return invoke ? invoke("create_ai_batch", { input }) : post("/api/batches/ai", input);
}

export function searchWorks(kind: MediaType, query: string): Promise<{ candidates: Candidate[]; notes: string[] }> {
  return invoke ? invoke("search_media", { kind, query }) : post("/api/search", { kind, query });
}

export async function chooseMediaFolder(paths: string[] = []): Promise<FolderSelection | null> {
  if (invoke) return invoke("choose_media_folder");
  const preview = await post<FolderPreview>("/api/folder-preview", paths);
  return { folder: paths[0]?.split("/")[0] ?? "", paths, preview };
}

export function browseMountedFolders(path: string): Promise<string[]> {
  return request("/api/media-folders?" + new URLSearchParams({ path }), { cache: "no-store" });
}

export function previewMountedFolder(path: string): Promise<FolderSelection> {
  return post("/api/media-folders", path);
}

export function scrapeFolderWork(batch: number, row: number, paths: string[],
  candidate: { provider: MediaProvider; id: string } | null): Promise<FolderWorkResult> {
  if (!invoke) return Promise.reject(new Error(errorText("本地刮削仅在桌面版可用。", "FOLDER_SCRAPE_FAILED")));
  return invoke("scrape_folder_work", { batch, row, paths, candidate });
}

export function createFolderBatch(paths: string[]): Promise<FolderBatchResult> {
  return invoke ? invoke("create_folder_batch", { paths }) : post("/api/folder-batches", paths);
}

export function listBatches(before: number | null = null): Promise<BatchSummary[]> {
  return invoke ? invoke("list_batches", { before })
    : request("/api/batches" + (before === null ? "" : "?before=" + before));
}

export function getBatchView(batch: number): Promise<BatchView> {
  return invoke ? invoke("batch_view", { batch }) : request("/api/batches/" + batch + "/state");
}

export function controlBatch(batch: number, action: BatchAction): Promise<number> {
  return invoke ? invoke("control_batch", { batch, action }) : post("/api/batches/" + batch + "/control", action);
}

export function getBatchResult(batch: number, row: number): Promise<LookupResponse> {
  return invoke ? invoke("batch_result", { batch, row }) : request("/api/batches/" + batch + "/rows/" + row + "/result");
}

export function getBatchFiles(batch: number, row: number): Promise<string[]> {
  return invoke ? invoke("batch_files", { batch, row }) : request("/api/batches/" + batch + "/rows/" + row + "/files");
}

export function retryBatchRow(batch: number, row: number): Promise<void> {
  return invoke ? invoke("retry_batch_row", { batch, row }) : post("/api/batches/" + batch + "/rows/" + row + "/retry", {});
}

export function correctBatchMatch(batch: number, row: number, candidate: { provider: MediaProvider; id: string }): Promise<void> {
  return invoke ? invoke("correct_batch_match", { batch, row, candidate })
    : post(`/api/batches/${batch}/rows/${row}/match`, candidate);
}

export function chooseBatchCandidate(batch: number, row: number, item: Candidate): Promise<void> {
  const candidate = { provider: item.provider, id: item.id };
  return invoke ? invoke("choose_batch_candidate", { batch, row, candidate })
    : post("/api/batches/" + batch + "/rows/" + row + "/candidate", candidate);
}

export function previewWriteback(batch: number, row: number | null): Promise<WritebackPreview> {
  return invoke ? invoke("preview_writeback", { batch, row }) : request(
    `/api/batches/${batch}/writeback` + (row === null ? "" : `?row=${row}`), { cache: "no-store" },
  );
}

export function queueWriteback(batch: number, row: number | null, token: string): Promise<number> {
  return invoke ? invoke("queue_writeback", { batch, row, token }) :
    post(`/api/batches/${batch}/writeback`, { row, token });
}

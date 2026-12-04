import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import type { OutputOptions } from "../src/types";

const invoke = vi.fn();

afterEach(() => {
  cleanup();
  invoke.mockReset();
  delete window.__TAURI__;
  vi.resetModules();
});

it("chooses and saves a native output directory and can reconnect PostgreSQL", async () => {
  const initial: OutputOptions = {
    enabled: false, directory: "", directory_template: "work-{row}", filename_prefix: "",
    emby_paths: [],
    metadata: true, synopsis: true, credits: true, ratings: true, episodes: true,
    raw: false, emby_nfo: false, poster: true, backdrop: false, stills: false, trailers: false, theme_videos: false, theme_music: false, extras: false, portraits: [],
  };
  const choose = vi.fn().mockRejectedValueOnce("目录选择器打开失败").mockResolvedValueOnce(null).mockResolvedValue("/Volumes/Export");
  const selection = { folder: "/Volumes/Library", paths: ["Library/Movie.mkv"],
    preview: { works: [{ kind: "movie", query: "Movie", file_count: 1 }], files: 1, skipped: 0, unrecognized: [] } };
  const id = "1234567890abcdef1234567890abcdef";
  const establish = vi.fn().mockRejectedValueOnce({
    code: "STORAGE_SETTINGS_FAILED", error: "PostgreSQL 地址无效", diagnostic_id: id,
  }).mockResolvedValue(undefined);
  invoke.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    switch (command) {
      case "output_settings": return { root: null, options: initial };
      case "save_output_settings": return { root: null, options: args?.options };
      case "pick_output_directory": return choose();
      case "choose_media_folder": return selection;
      case "create_folder_batch": return { id: 7, works: 1, files: 1, skipped: 0, unrecognized: [] };
      case "configure_database": return establish(args?.url);
      case "storage_configured": return true;
      case "check_storage": return;
      default: throw new Error(`Unexpected command ${command}`);
    }
  });
  window.__TAURI__ = { core: { invoke } };
  const { OutputSettings } = await import("../src/OutputSettings");
  const { Database } = await import("../src/Database");
  const { chooseMediaFolder, createFolderBatch, getStorageStatus } = await import("../src/api");
  expect(await chooseMediaFolder()).toEqual(selection);
  expect(invoke).not.toHaveBeenCalledWith("create_folder_batch", expect.anything());
  expect((await createFolderBatch(selection.paths)).id).toBe(7);
  expect(invoke).toHaveBeenCalledWith("create_folder_batch", { paths: selection.paths });
  const connected = vi.fn();
  const storage = vi.fn();
  render(<><OutputSettings /><Database storage="ready" onStorage={storage} onConnected={connected} /></>);

  const button = await screen.findByRole("button", { name: "选择目录" });
  const path = screen.getByLabelText("输出路径") as HTMLInputElement;
  expect(path.readOnly).toBe(true);
  fireEvent.click(button);
  expect(await screen.findByText("【错误码 OPERATION_FAILED】目录选择器打开失败")).toBeTruthy();
  fireEvent.click(button);
  await waitFor(() => expect((button as HTMLButtonElement).disabled).toBe(false));
  expect(path.value).toBe("");
  fireEvent.click(button);
  await waitFor(() => expect(path.value).toBe("/Volumes/Export"));
  fireEvent.click(screen.getByLabelText("将其他来源的刮削文件另存到输出目录"));
  fireEvent.click(screen.getByRole("button", { name: "添加路径映射" }));
  fireEvent.change(screen.getByLabelText("Emby 端目录"), { target: { value: "/media" } });
  fireEvent.change(screen.getByLabelText("本地目录"), { target: { value: "/Volumes/Library" } });
  fireEvent.change(screen.getByLabelText("作品目录名"), { target: { value: "{title}" } });
  fireEvent.click(screen.getByLabelText("海报或封面"));
  fireEvent.click(screen.getByRole("button", { name: "保存输出设置" }));
  expect(await screen.findByText("已保存，设置应用于新的刮削任务。")).toBeTruthy();
  expect(invoke).toHaveBeenCalledWith("save_output_settings", {
    options: { ...initial, enabled: true, directory: "/Volumes/Export", directory_template: "{title}", poster: false,
      emby_paths: [{ server: "/media", local: "/Volumes/Library" }] },
  });

  const url = screen.getByLabelText("PostgreSQL 连接地址") as HTMLInputElement;
  fireEvent.change(url, { target: { value: "postgresql://localhost/test" } });
  const save = screen.getByRole("button", { name: "测试连接并保存" });
  fireEvent.click(save);
  expect(await screen.findByRole("alert")).toHaveProperty("textContent",
    `【错误码 STORAGE_SETTINGS_FAILED】PostgreSQL 地址无效（诊断编号 ${id}）`);
  fireEvent.click(save);
  expect(await screen.findByText("已测试并保存 PostgreSQL 连接。")).toBeTruthy();
  expect(establish).toHaveBeenLastCalledWith("postgresql://localhost/test");
  expect(url.value).toBe("");
  expect(connected).toHaveBeenCalledOnce();
  fireEvent.click(screen.getByRole("button", { name: "测试当前数据库" }));
  await waitFor(() => expect(storage).toHaveBeenCalledWith("ready"));
  invoke.mockResolvedValueOnce(false);
  expect(await getStorageStatus()).toBe("none");
});

it("preserves native commands and payloads for both credential providers", async () => {
  const invoke = vi.fn().mockResolvedValue("saved");
  window.__TAURI__ = { core: { invoke } };
  const api = await import("../src/api");
  await api.getTmdbStatus();
  await api.testTmdb(null);
  await api.saveTmdb("fixture");
  await api.getBangumiStatus();
  await api.testBangumi(null);
  await api.saveBangumi("fixture");
  expect(invoke.mock.calls).toEqual([
    ["tmdb_status"], ["test_tmdb", { credential: null }], ["save_tmdb", { credential: "fixture" }],
    ["bangumi_status"], ["test_bangumi", { credential: null }], ["save_bangumi", { credential: "fixture" }],
  ]);
});

it("previews a folder and scrapes it locally without Emby or PostgreSQL", async () => {
  vi.resetModules();
  const paths = ["动画/剧集 S01E01.mkv", "动画/剧集 S01E02.mkv"];
  const selection = { folder: "动画", paths,
    preview: { works: [{ kind: "series", query: "剧集", file_count: 2, source_files: paths }],
      files: 2, skipped: 1, unrecognized: [] } };
  const invoke = vi.fn(async (command: string) => {
    switch (command) {
      case "ai_status": case "storage_configured": return false;
      case "emby_catalog": return null;
      case "choose_media_folder": return selection;
      case "scrape_folder_work": return { stage: "success", candidates: null, result: null, message: null,
        output: { written: 2, failed: 0, directory: "导出/剧集", message: null } };
      default: throw new Error(command);
    }
  });
  window.__TAURI__ = { core: { invoke } };
  const { App } = await import("../src/main");
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "选择媒体文件夹" }));
  await screen.findByRole("region", { name: "本地文件夹刮削" });
  expect(screen.getByTitle("剧集")).toBeTruthy();
  expect(screen.getByText("识别到 1 部作品，关联 2 个文件，跳过 1 个文件。")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "开始刮削元数据" }));
  await screen.findByText("已处理 1 / 1 部作品");
  expect(screen.getByText("导出/剧集")).toBeTruthy();
  expect(invoke).toHaveBeenCalledWith("scrape_folder_work", {
    batch: expect.any(Number), row: 1, paths, candidate: null,
  });
  expect(invoke).not.toHaveBeenCalledWith("create_folder_batch", expect.anything());
});

it("桌面无数据库时只刮削勾选的分组，调整下次选择后仍能确认原作品的候选", async () => {
  const episodes = ["媒体/暗黑/S01E01.mkv", "媒体/暗黑/S01E02.mkv"];
  const movie = "媒体/寄生虫 (2019).mkv";
  const selection = { folder: "/Volumes/媒体", paths: [movie, ...episodes], preview: {
    files: 3, skipped: 0, unrecognized: [], works: [
      { kind: "movie", query: "寄生虫", file_count: 1, source_files: [movie] },
      { kind: "series", query: "暗黑", file_count: 2, source_files: episodes },
    ],
  } };
  const match = { id: "70523", provider: "tmdb", title: "Dark", year: 2017, original_languages: ["de"] };
  const scrape = vi.fn()
    .mockResolvedValueOnce({ stage: "choice", candidates: [match], message: null, result: null, output: null })
    .mockResolvedValueOnce({ stage: "success", candidates: null, message: null, result: null, output: null });
  invoke.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    switch (command) {
      case "storage_configured": case "ai_status": return false;
      case "emby_catalog": return null;
      case "choose_media_folder": return structuredClone(selection);
      case "scrape_folder_work": return scrape(args);
      default: throw new Error(`Unexpected command ${command}`);
    }
  });
  window.__TAURI__ = { core: { invoke } };
  const { App } = await import("../src/main");
  render(<App />);
  fireEvent.click(await screen.findByRole("button", { name: "选择媒体文件夹" }));
  fireEvent.click(await screen.findByRole("checkbox", { name: "寄生虫" }));
  fireEvent.click(screen.getByRole("button", { name: "开始刮削元数据" }));
  await screen.findByRole("combobox", { name: "候选作品" });
  expect(scrape).toHaveBeenCalledTimes(1);
  const firstRequest = scrape.mock.calls[0][0];
  expect(firstRequest).toEqual({ batch: expect.any(Number), row: expect.any(Number), paths: episodes, candidate: null });
  fireEvent.click(screen.getByRole("button", { name: "重新选择作品" }));
  fireEvent.click(screen.getByRole("checkbox", { name: "暗黑" }));
  fireEvent.click(screen.getByRole("checkbox", { name: "寄生虫" }));
  fireEvent.click(screen.getByRole("button", { name: "返回刮削结果" }));
  fireEvent.change(screen.getByRole("combobox", { name: "候选作品" }), { target: { value: "0" } });
  fireEvent.click(screen.getByRole("button", { name: "采集所选作品" }));
  await waitFor(() => expect(scrape).toHaveBeenCalledTimes(2));
  expect(scrape.mock.calls[1][0]).toEqual({ ...firstRequest, candidate: { id: match.id, provider: match.provider } });
  expect(invoke.mock.calls.some(([command]) => command === "create_folder_batch")).toBe(false);

  const replace = screen.getByRole("button", { name: "更换媒体文件夹" });
  await waitFor(() => expect(replace).toHaveProperty("disabled", false));
  fireEvent.click(replace);
  await waitFor(() => expect(screen.getByRole("checkbox", { name: "暗黑" })).toHaveProperty("checked", true));
  expect(screen.queryByRole("combobox", { name: "候选作品" })).toBeNull();
});

import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "../src/App";
import { Movie } from "../src/Movie";
import { configureDatabase, getBatchView } from "../src/api";
import { parseBatch, terminal } from "../src/batch/engine";
import type { BatchRow } from "../src/batch/engine";
import type { EmbyEpisodePreview, EmbyLibraryPreview } from "../src/types";
import { safeUrl, languageName } from "../src/Catalog";

const title = "寄生虫";
const cover = "https://image.tmdb.org/t/p/w342/fixture.jpg";
const candidate = { title, cover_url: cover, provider: "tmdb", id: "496243", year: 2019, original_languages: ["ko"] };
const saved = { id: 7, title, cover_url: cover, year: 2019, code: "TMDB-496243",
  media_type: "movie", collected_at: "2026-01-01T00:00:00Z", original_languages: ["ko"] };
const record = { schema_version: 2, media_type: "movie", query: title,
  fields: { title, cover_url: cover, description: "剧情简介", runtime_minutes: 132,
    original_languages: ["ko"], tmdb_id: "496243", cast: ["演员"], rating: { value: 8, scale: 10, count: 20 },
    episodes: [{ id: 1, season: 1, number: 1, title: "第一集", date: "2024-01-01", url: null },
      { id: 2, season: 0, number: null, title: "额外内容", date: "2024-01-01", url: "https://www.themoviedb.org/" }] },
  field_sources: { runtime_minutes: "TMDB" },
  metadata_languages: ["zh-CN", "ja"],
  localized_metadata: { ja: { title: "パラサイト", "episodes/0/title": "第1話" } },
  sources: [{ provider: "TMDB", status: "ok", url: "https://www.themoviedb.org/movie/496243",
    fields: { cover_url: cover, director: "导演" }, data: { fixture: 1 } }] };
const storageOptions = { enabled: true, directory: "library", directory_template: "work-{row}", filename_prefix: "",
  metadata: true, synopsis: true, credits: true, ratings: true, episodes: true,
  raw: false, emby_nfo: false, poster: true, backdrop: false, stills: false, trailers: false, theme_videos: false, theme_music: false, extras: false, portraits: [] };

function response(data: unknown, status = 200) {
  return new Response(status === 204 ? null : JSON.stringify(data), { status });
}

function harness(initialRows: BatchRow[] = [], hasStorage = true, libraries: EmbyLibraryPreview[] | null = null, aiConfigured = false) {
  const handle = vi.fn<(route: string, options?: RequestInit) => Promise<Response>>();
  let storage = storageOptions;
  let rows = initialRows;
  let status = "running";
  let id = initialRows.length > 0 ? 9 : 0;
  let historyCleared = false;
  handle.mockImplementation(async (route, options) => {
    const body = options?.body ? JSON.parse(String(options.body)) : null;
    if (route === "/api/settings/ai") return response(aiConfigured);
    if (route === "/api/search") return response({ candidates: [candidate], notes: [] });
    if (route === "/api/settings/postgres") return hasStorage ? response(null, 204) : response({ error: "未连接" }, 503);
    if (route === "/api/settings/output") {
      if (body) storage = body;
      return response({ root: "/output", options: storage });
    }
    if (route === "/api/settings/languages") return response({ languages: body ?? ["zh-CN"], translation_configured: false });
    if (route === "/api/settings/tmdb") return response(body ? "saved" : "environment");
    if (route === "/api/settings/tmdb/test") return response(null, 204);
    if (route === "/api/settings/bangumi") return response(body ? "saved" : "unconfigured");
    if (route === "/api/settings/bangumi/test") return response(null, 204);
    if (route === "/api/settings/emby") return response(body ? { enabled: body.enabled, server: body.server, configured: true } :
      { enabled: false, server: "", configured: false });
    if (route === "/api/settings/emby/test") return response(null, 204);
    if (route === "/api/history/7") return response({ record, saved, storage_error: null });
    if (route === "/api/history/clear" && options?.method === "POST") {
      const count = historyCleared ? 0 : 50;
      historyCleared = true;
      return response(count);
    }
    if (route === "/api/history/languages") return response(historyCleared ? [] : ["ko"]);
    if (route.startsWith("/api/history?")) return response(historyCleared || route.includes("before=") ? [] :
      route.includes("kind=series") ? [] : Array.from({ length: 50 }, (_, n) => n ? { ...saved, id: n + 9, title: "影片 " + n } : saved));
    if (route === "/api/emby/catalog") return response(libraries);
    if (/^\/api\/emby\/items\/\d+\/sources$/.test(route)) return response([]);
    if (/^\/api\/emby\/items\/\d+\/scrape$/.test(route) && options?.method === "POST") {
      id = 9;
      return response(id, 201);
    }
    if (route.startsWith("/api/media-folders?")) {
      const path = new URL(route, "http://fixture.test").searchParams.get("path");
      return response(path === "" ? ["NAS 电影"] : []);
    }
    if (route === "/api/media-folders") return response({ folder: `服务器共享目录 / ${body}`,
      paths: [`${body}/Movie.mkv`], preview: { works: [{ kind: "movie", query: "NAS 作品", file_count: 1 }],
        files: 1, skipped: 0, unrecognized: [] } });
    if (route === "/api/folder-preview") {
      return response({ works: [{ kind: "movie", query: "文件夹中的电影", file_count: 1 }], files: 1,
        skipped: 1, unrecognized: ["媒体/未知.mkv"] });
    }
    if (["/api/emby/import", "/api/emby/import-all", "/api/emby/import-selection", "/api/batches/ai", "/api/folder-batches"].includes(route) || (route === "/api/batches" && body)) {
      id = 9;
      status = "running";
      return response(route === "/api/folder-batches"
        ? { id, works: 1, files: 1, skipped: 1, unrecognized: ["媒体/未知.mkv"] } : id, 201);
    }
    if (route.startsWith("/api/batches?") || route === "/api/batches") {
      return response(id ? [{ id, created_at: saved.collected_at, folder_name: "媒体", status, total: rows.length, finished: 0, waiting: 0 }] : []);
    }
    if (route.endsWith("/state")) return response({ status, rows });
    if (route.endsWith("/control")) {
      if (body === "pause") status = "paused";
      if (body === "resume") status = "running";
      if (body === "cancel") status = "cancelled";
      return response(1);
    }
    if (route === "/api/batches/9/writeback" && body) {
      rows = rows.map((row) => ({
        ...row, writeback: "done", output: { written: 1, directory: "/media/film", failed: 0, message: null },
      }));
      return response(1);
    }
    if (route.startsWith("/api/batches/9/writeback")) {
      const done = rows[0]?.writeback === "done";
      return response({ token: "approved", writable: done ? 0 : 1, files: [{
        kind: "nfo", source: "/emby/film.mkv",
        path: done ? "/media/film.nfo" : null, backup: done ? "/media/.collect-metadata-backups/old.bak" : null,
        error: done ? null : "无法写回文件，请检查挂载和写入权限。",
        destinations: done ? [] : [{ path: "/media/film.nfo", action: "replace" }],
      }] });
    }
    if (route.endsWith("/files")) return response(Array.from({ length: 101 }, (_, n) => `媒体/${n}.mkv`));
    if (route.endsWith("/result")) return response({ record, saved, storage_error: null });
    if (route.endsWith("/candidate") || route.endsWith("/retry") || route.endsWith("/match")) {
      const rowId = Number(route.split("/")[5]);
      rows = rows.map((row) => row.id === rowId ? { ...row, stage: "success" } : row);
      return response(null, 204);
    }
    return response({ error: "找不到此资料。" }, 404);
  });
  vi.stubGlobal("fetch", handle);
  return handle;
}

function button(name: string | RegExp) {
  return screen.getByRole("button", { name, exact: typeof name === "string" });
}

function click(name: string | RegExp) {
  fireEvent.click(button(name));
}

function confirmScrape(mode?: "AI 刮削" | "覆盖刮削") {
  const dialog = screen.getByRole("dialog", { name: /选择刮削方式|确认刮削/ });
  if (mode) fireEvent.click(within(dialog).getByRole("radio", { name: new RegExp(mode + "$") }));
  fireEvent.click(within(dialog).getByRole("button", {
    name: mode === "覆盖刮削" ? "确认覆盖刮削" : /提交采集任务|请求 Emby 刮削/,
  }));
}

function setLabel(name: string, value: string) {
  fireEvent.change(screen.getByLabelText(name, { exact: true }), { target: { value } });
}

function details(text: string) {
  const node = screen.getByText(text, { exact: true }).closest("details");
  if (!node) throw new Error("详情面板缺失");
  node.open = true;
  fireEvent(node, new Event("toggle"));
  return node;
}

beforeEach(() => {
  vi.spyOn(window, "scrollTo").mockImplementation(() => {});
  // jsdom doesn't implement the native dialog top layer.
  Object.defineProperties(HTMLDialogElement.prototype, {
    showModal: { configurable: true, value(this: HTMLDialogElement) { this.open = true; } },
    close: { configurable: true, value(this: HTMLDialogElement) { this.open = false; this.dispatchEvent(new Event("close")); } },
  });
});
afterEach(() => {
  cleanup();
  Reflect.deleteProperty(HTMLDialogElement.prototype, "showModal");
  Reflect.deleteProperty(HTMLDialogElement.prototype, "close");
  localStorage.clear();
  delete document.documentElement.dataset.theme;
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("外观", () => {
  it("随系统变化，手动选择后跨加载保留，也可切回跟随系统", async () => {
    harness();
    const media = Object.assign(new EventTarget(), { matches: true });
    vi.stubGlobal("matchMedia", vi.fn(() => media));
    const { unmount } = render(<App />);
    await screen.findByRole("heading", { name: "刮削工作台" });
    expect(document.documentElement.dataset.theme).toBe("dark");
    act(() => { media.matches = false; media.dispatchEvent(new Event("change")); });
    expect(document.documentElement.dataset.theme).toBe("light");
    setLabel("外观主题", "dark");
    unmount();
    render(<App />);
    await screen.findByRole("heading", { name: "刮削工作台" });
    expect((screen.getByLabelText("外观主题") as HTMLSelectElement).value).toBe("dark");
    expect(document.documentElement.dataset.theme).toBe("dark");
    setLabel("外观主题", "system");
    expect(document.documentElement.dataset.theme).toBe("light");
  });
});

describe("海报与详情", () => {
  it("以浏览器时区显示 Emby 原始首播时间，并保留没有时区的日期", () => {
    const timestamp = "2015-10-04T16:00:00.0000000Z";
    const emby = {
      provider: "Emby", status: "ok" as const, note: null, url: "https://emby.test/",
      fields: { release_date: "2015-10-04" }, data: { item: { PremiereDate: timestamp } },
    };
    const snapshot = { record: {
      schema_version: 2, scope: "episode" as const, query: "最强的男人",
      fields: { title: "最强的男人", release_date: "2015-10-04" },
      field_sources: { release_date: "Emby" }, sources: [emby],
    }, saved: null, storage_error: null };
    const noop = () => {};
    try {
      vi.stubEnv("TZ", "Asia/Shanghai");
      const { rerender } = render(<Movie response={snapshot} onNotice={noop} onError={noop} />);
      expect(screen.getByText("2015-10-05").getAttribute("datetime")).toBe(timestamp);

      vi.stubEnv("TZ", "America/Los_Angeles");
      rerender(<Movie response={snapshot} onNotice={noop} onError={noop} />);
      expect(screen.getByText("2015-10-04").getAttribute("datetime")).toBe(timestamp);

      rerender(<Movie response={{ ...snapshot, record: {
        ...snapshot.record, fields: { ...snapshot.record.fields, release_date: "2015-10-05" },
        field_sources: { release_date: "TMDB" },
      } }} onNotice={noop} onError={noop} />);
      expect(screen.getByText("2015-10-05").getAttribute("datetime")).toBe("2015-10-05");
    } finally {
      vi.unstubAllEnvs();
    }
  });

  it("显示 Bangumi 正片、特别篇和角色配音", () => {
    const snapshot = { record: {
      schema_version: 2, media_type: "series" as const, query: "动画",
      fields: { title: "动画", bangumi_id: "253", episodes: [
        { id: 1, season: null, number: 1, title: "正片第一集", date: null, url: null, runtime_minutes: null },
        { id: 2, season: 0, number: null, title: "额外故事", date: null, url: null, runtime_minutes: null },
      ] },
      field_sources: { episodes: "Bangumi" },
      sources: [{
        provider: "Bangumi", status: "ok" as const, note: null, url: "https://bgm.tv/subject/253", fields: {},
        data: {
          subject: { type: 2 },
          characters: [{ name: "主角", actors: [{ name: "配音演员", images: { medium: "https://lain.bgm.tv/pic/crt/actor.jpg" } }] }],
          persons: [{ type: 1, name: "编剧甲", relation: "脚本" }],
        },
      }],
    }, saved: null, storage_error: null };
    const noop = () => {};
    render(<Movie response={snapshot} onNotice={noop} onError={noop} />);

    fireEvent.click(screen.getByRole("tab", { name: "季与分集" }));
    const episodes = screen.getByText("分集列表").closest("details")!;
    episodes.open = true;
    fireEvent(episodes, new Event("toggle"));
    expect(screen.getByText("正片第一集")).toBeTruthy();
    expect(screen.queryByText("额外故事")).toBeNull();
    setLabel("分集类别", "0");
    expect(screen.getByText("额外故事")).toBeTruthy();
    expect(screen.queryByText("正片第一集")).toBeNull();

    fireEvent.click(screen.getByRole("tab", { name: "演职员" }));
    const voice = within(screen.getByRole("region", { name: "声优" }));
    expect(voice.getByText("主角")).toBeTruthy();
    expect(voice.getByText("配音演员").closest("li")?.querySelector("img")?.src)
      .toBe("https://lain.bgm.tv/pic/crt/actor.jpg");
    expect(within(screen.getByRole("region", { name: "编剧" })).getByText("编剧甲")).toBeTruthy();
  });

  it("默认打开刮削工作台，通过主导航单独打开后台任务", async () => {
    const calls = harness();
    render(<App />);
    expect(screen.getByRole("heading", { name: "刮削工作台", level: 1 })).toBeTruthy();
    const nav = within(screen.getByRole("navigation", { name: "工作区" }));
    expect(nav.getAllByRole("button").map((item) => item.textContent)).toEqual([
      "刮削工作台", "后台任务", "采集历史", "设置", "关于",
    ]);
    expect(nav.getByRole("button", { name: "刮削工作台" }).getAttribute("aria-current")).toBe("page");
    await screen.findByRole("button", { name: "选择媒体文件夹" });
    expect(screen.queryByRole("heading", { name: "后台任务" })).toBeNull();
    expect(calls.mock.calls.some(([route]) => route === "/api/batches")).toBe(false);
    click("后台任务");
    expect(nav.getByRole("button", { name: "后台任务" }).getAttribute("aria-current")).toBe("page");
    expect(screen.getByRole("heading", { name: "后台任务", level: 1 })).toBe(document.activeElement);
    await screen.findByText("暂无后台任务。提交刮削后，可以在这里查看进度。");
    click("采集历史");
    expect(nav.getByRole("button", { name: "采集历史" }).getAttribute("aria-current")).toBe("page");
    click("Collect Metadata");
    expect(screen.getByRole("heading", { name: "刮削工作台", level: 1 })).toBeTruthy();
  });

  it("从历史海报打开详情、切换元数据语言并导出资料", async () => {
    harness();
    render(<App />);
    click("采集历史");
    const poster = await screen.findByRole("button", { name: /寄生虫/ });
    const image = poster.querySelector("img")!;
    expect(image.getAttribute("src")).toBe(cover);
    fireEvent.error(image);
    expect(poster.querySelector("img")).toBeNull();
    fireEvent.click(poster);
    await screen.findByRole("heading", { name: title, exact: true });
    expect(screen.getByRole("link", { name: "496243" }).getAttribute("href")).toBe(record.sources[0].url);
    expect(screen.queryByRole("heading", { name: "刮削来源" })).toBeNull();
    expect(screen.getByText("剧情简介")).toBeTruthy();
    expect(screen.getByText("132 分钟")).toBeTruthy();
    expect(screen.getByText("8 / 10 · 20 人评价")).toBeTruthy();
    fireEvent.click(screen.getByRole("tab", { name: "季与分集" }));
    const episodes = screen.getByText("分集列表", { exact: false }).closest("details")!;
    episodes.open = true;
    fireEvent(episodes, new Event("toggle"));
    await screen.findByText("第一集");
    setLabel("元数据语言", "ja");
    await screen.findByRole("heading", { name: "パラサイト" });
    await screen.findByText("第1話");
    fireEvent.click(screen.getByRole("tab", { name: "简介与资料" }));
    expect(screen.getByText("剧情简介")).toBeTruthy();
    fireEvent.click(screen.getByRole("tab", { name: "季与分集" }));
    setLabel("元数据语言", "zh-CN");
    setLabel("按季查看", "0");
    await screen.findByRole("link", { name: "额外内容" });
    fireEvent.click(screen.getByRole("tab", { name: "数据来源" }));
    const source = screen.getByRole("heading", { name: "TMDB", exact: true }).closest("details")!;
    source.open = true;
    details("查看来源 JSON");
    await screen.findByText(/"fixture": 1/);
    Object.defineProperty(URL, "createObjectURL", { value: vi.fn(() => "blob:fixture"), configurable: true });
    Object.defineProperty(URL, "revokeObjectURL", { value: vi.fn(), configurable: true });
    vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
    click("导出 JSON");
    await screen.findByText("已导出 JSON。");
    click("返回采集历史");
    expect(screen.getByRole("heading", { name: "采集历史" })).toBeTruthy();
  });

  it("从历史海报进入详情后回到原列表和筛选条件", async () => {
    const calls = harness();
    render(<App />);
    click("采集历史");
    await screen.findByRole("button", { name: /寄生虫/ });
    setLabel("原始语言", "ko");
    await waitFor(() => expect(calls).toHaveBeenCalledWith("/api/history?language=ko", undefined));
    const poster = button(/寄生虫/);
    fireEvent.click(poster);
    const dialog = await screen.findByRole("dialog", { name: "作品详情" });
    const heading = within(dialog).getByRole("heading", { name: title, exact: true });
    expect(document.activeElement).toBe(button("返回采集历史"));
    fireEvent.pointerDown(heading);
    fireEvent.click(heading);
    expect(dialog.isConnected).toBe(true);
    fireEvent.pointerDown(heading);
    fireEvent.click(dialog);
    expect(dialog.isConnected).toBe(true);
    fireEvent.pointerDown(dialog);
    fireEvent.click(dialog);
    expect(dialog.isConnected).toBe(false);
    expect(document.activeElement).toBe(poster);
    expect((screen.getByLabelText("原始语言") as HTMLSelectElement).value).toBe("ko");
    click("加载更早的记录");
    await waitFor(() => expect(screen.queryByRole("button", { name: "加载更早的记录" })).toBeNull());
    click("刷新");
    setLabel("作品类型", "series");
    await screen.findByText("没有符合条件的采集记录。");
    click("关于");
    expect(screen.getByRole("heading", { name: "关于 Collect Metadata" })).toBeTruthy();
  });

  it("离开历史页后忽略延迟返回的快照错误", async () => {
    const calls = harness();
    render(<App />);
    click("采集历史");
    const poster = await screen.findByRole("button", { name: /寄生虫/ });

    const pending = Promise.withResolvers<Response>();
    calls.mockReturnValueOnce(pending.promise);
    fireEvent.click(poster);
    expect(calls).toHaveBeenLastCalledWith("/api/history/7", undefined);
    click("关于");
    await act(async () => pending.resolve(response({ error: "快照读取失败" }, 503)));
    expect(screen.getByRole("heading", { name: "关于 Collect Metadata" })).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("确认后清空全部采集历史，失败时可以重试", async () => {
    const calls = harness();
    render(<App />);
    click("采集历史");
    await screen.findByRole("button", { name: /寄生虫/ });
    await screen.findByRole("option", { name: languageName("ko") });
    setLabel("原始语言", "ko");
    setLabel("作品类型", "series");
    await screen.findByText("没有符合条件的采集记录。");

    click("清空历史");
    expect(document.activeElement).toBe(button("取消"));
    click("取消");
    expect(document.activeElement).toBe(button("清空历史"));
    expect(calls.mock.calls.some(([route]) => route === "/api/history/clear")).toBe(false);

    click("清空历史");
    calls.mockImplementationOnce(async () => response({ error: "无法清空历史。" }, 503));
    click("确认清空");
    const dialog = screen.getByRole("dialog", { name: "清空采集历史？" });
    expect((await within(dialog).findByRole("alert")).textContent).toContain("无法清空历史。");
    expect((screen.getByLabelText("原始语言") as HTMLSelectElement).value).toBe("ko");
    click("确认清空");

    await screen.findByText("已清空 50 条采集记录。");
    await screen.findByText("没有符合条件的采集记录。");
    expect(calls).toHaveBeenCalledWith("/api/history/clear", expect.objectContaining({
      method: "POST", body: "null",
    }));
    expect(dialog.open).toBe(false);
    expect((screen.getByLabelText("作品类型") as HTMLSelectElement).value).toBe("");
    expect((screen.getByLabelText("原始语言") as HTMLSelectElement).value).toBe("");
    expect(screen.queryByRole("option", { name: languageName("ko") })).toBeNull();

    click("清空历史");
    click("确认清空");
    await screen.findByText("采集历史已为空。");
  });
});

describe("设置", () => {
  it("多选元数据语言并保存首选顺序", async () => {
    const calls = harness();
    render(<App />);
    click("设置");
    fireEvent.click(screen.getByRole("tab", { name: "元数据语言" }));
    const chinese = await screen.findByRole("checkbox", { name: "简体中文（首选）" });
    expect((chinese as HTMLInputElement).checked).toBe(true);
    fireEvent.click(screen.getByRole("checkbox", { name: "日语" }));
    fireEvent.change(screen.getByRole("combobox", { name: "首选语言" }), { target: { value: "ja" } });
    click("保存语言");
    await screen.findByText("已保存，将用于后续采集和同步。");
    const sent = calls.mock.calls.find(([route, options]) => route === "/api/settings/languages" && options?.method === "POST");
    expect(JSON.parse(String(sent?.[1]?.body))).toEqual(["ja", "zh-CN"]);
  });

  it("在标签间切换并保存输出路径、命名和资料选项", async () => {
    const calls = harness();
    render(<App />);
    click("设置");
    await screen.findByLabelText("输出路径");
    setLabel("输出路径", "media");
    setLabel("作品目录名", "{title} ({year})");
    setLabel("资料文件名前缀", "{id}");
    fireEvent.click(screen.getByLabelText("演员", { exact: true }));
    fireEvent.click(screen.getByLabelText("背景图（Fanart）", { exact: true }));
    fireEvent.click(screen.getByLabelText("预告片与先导预告"));
    fireEvent.click(screen.getByLabelText("主题视频", { exact: true }));
    fireEvent.click(screen.getByLabelText("简介与宣传语", { exact: true }));
    click("剧名＋S01E03");
    expect(screen.getByText(/星际牛仔 S01E03-metadata\.json$/)).toBeTruthy();
    expect(screen.getByText("batch-3/寄生虫 (2019)-7/TMDB-movie-496243-metadata.json")).toBeTruthy();
    click("保存输出设置");
    await screen.findByText("已保存，设置应用于新的刮削任务。");
    const sent = calls.mock.calls.find(([route, options]) => route === "/api/settings/output" && options?.method === "POST");
    expect(JSON.parse(String(sent?.[1]?.body))).toMatchObject({
      directory: "media", directory_template: "{title} ({year})", filename_prefix: "{id}", portraits: ["actor"], backdrop: true, synopsis: false, trailers: true, theme_videos: true,
    });
    fireEvent.keyDown(screen.getByRole("tab", { name: "输出与命名" }), { key: "ArrowRight" });
    expect(screen.getByRole("tabpanel", { name: "TMDB" })).toBeTruthy();
    click("测试连接");
    await screen.findByText("TMDB 连接测试成功。");
    setLabel("TMDB API 凭据", "fixture");
    click("保存配置");
    await screen.findByText("已保存 TMDB 凭据");
    fireEvent.click(screen.getByRole("tab", { name: "Bangumi" }));
    const token = screen.getByLabelText("Bangumi 访问令牌") as HTMLInputElement;
    expect(token.type).toBe("password");
    setLabel("Bangumi 访问令牌", "fixture-token");
    click("测试连接");
    await screen.findByText("Bangumi 连接测试成功。");
    click("保存配置");
    await screen.findByText("已保存 Bangumi 凭据");
    expect(token.value).toBe("");
    expect(calls.mock.calls.find(([route, options]) =>
      route === "/api/settings/bangumi" && options?.method === "POST")?.[1]?.body)
      .toBe('{"credential":"fixture-token"}');
    fireEvent.click(screen.getByRole("tab", { name: "家庭 Emby" }));
    setLabel("Emby 服务地址", "https://emby.example.test");
    setLabel("Emby API 密钥", "fixture");
    fireEvent.click(screen.getByLabelText("优先读取 Emby 媒体库"));
    click("测试 Emby 连接");
    await screen.findByText("Emby 媒体库读取成功。");
    click("保存 Emby 设置");
    await screen.findByText("已保存 Emby 设置。");
    expect(screen.getByRole("link", { name: "打开 Emby 自动整理设置" }).getAttribute("href"))
      .toBe("https://emby.example.test/web/index.html#!/configurationpage?name=collectmetadata");
    click(/打开设置，PostgreSQL/);
    click("测试当前数据库");
    await screen.findByText("PostgreSQL 连接测试成功。");
    const tab = screen.getByRole("tab", { name: "PostgreSQL" });
    fireEvent.keyDown(tab, { key: "ArrowLeft" });
    expect(screen.getByRole("tabpanel", { name: "家庭 Emby" })).toBeTruthy();
    fireEvent.keyDown(tab, { key: "Home" });
    expect((screen.getByLabelText("输出路径") as HTMLInputElement).value).toBe("media");
    fireEvent.keyDown(tab, { key: "End" });
    const diagnostics = screen.getByRole("tabpanel", { name: "日志与排查" });
    expect(within(diagnostics).getByText("docker compose logs --since 30m")).toBeTruthy();
    expect(within(diagnostics).getByRole("button", { name: "下载排查手册" })).toBeTruthy();
    fireEvent.click(screen.getByRole("tab", { name: "元数据语言" }));
    expect(screen.getByRole("tabpanel", { name: "元数据语言" })).toBeTruthy();
    await screen.findByRole("checkbox", { name: "简体中文（首选）" });
  });
});

describe("后台批次", () => {
  const item: BatchRow = { id: 1, kind: "movie", query: title, stage: "success", message: null,
    candidates: null, has_result: true, title, original_languages: ["ko"], file_count: 101, cover_url: cover,
    output: { written: 2, directory: "/output/film", failed: 0, message: null } };
  it("在批次中查看海报、候选、关联路径并执行控制操作", async () => {
    harness([item, { ...item, id: 2, query: "选择条目", stage:"choice", candidates: [candidate], has_result: false, file_count: 0, output: null },
      { ...item, id: 3, query: "失败条目", stage: "failed", message: "来源连接超时。", has_result: false, file_count: 0, output: null }]);
    render(<App />);
    click("后台任务");
    await screen.findByText("/output/film");
    expect(screen.getByText("【错误码 BATCH_ITEM_FAILED】来源连接超时。")).toBeTruthy();
    details("101 个关联文件");
    await screen.findByText("媒体/0.mkv");
    click("显示更多文件");
    expect(screen.getByText("媒体/100.mkv")).toBeTruthy();
    const poster = button("打开 寄生虫 的详情");
    fireEvent.click(poster);
    const dialog = await screen.findByRole("dialog", { name: "作品详情" });
    expect(within(dialog).getByRole("heading", { name: title, level: 1 })).toBeTruthy();
    expect(document.activeElement).toBe(button("收起结果"));
    fireEvent(dialog, new Event("cancel", { cancelable: true }));
    expect(dialog.isConnected).toBe(false);
    expect(document.activeElement).toBe(poster);
    click(/重试全部失败条目/);
    await screen.findByText(/已重新排入/);
    setLabel("候选作品", "0");
    click("采集所选作品");
    await waitFor(() => expect(screen.queryByRole("button", { name: "采集所选作品" })).toBeNull());
    fireEvent.click(within(screen.getByRole("listitem", { name: "失败条目" })).getByRole("button", { name: "重试", exact: true }));
    await waitFor(() => expect(screen.queryByRole("button", { name: "重试", exact: true })).toBeNull());
  });

  it("预览部分写回中的失败文件，确认后能查看原件备份", async () => {
    const calls = harness([{ ...item, writeback: "failed" }]);
    render(<App />);
    click("后台任务");
    fireEvent.click(await screen.findByRole("button", { name: "查看失败并重试" }));
    const preview = await screen.findByRole("dialog", { name: "Emby 媒体写回" });
    await within(preview).findByText("替换并备份 ·", { exact: false });
    expect(calls.mock.calls.some(([route, options]) => route.endsWith("/writeback") && options?.method === "POST")).toBe(false);
    fireEvent.click(within(preview).getByRole("button", { name: "确认写回（1 项）" }));
    await screen.findByText("已排入 1 条写回任务。");
    const confirmation = calls.mock.calls.find(([route, options]) => route.endsWith("/writeback") && options?.method === "POST");
    expect(JSON.parse(String(confirmation?.[1]?.body))).toEqual({ row: 1, token: "approved" });
    fireEvent.click(await screen.findByRole("button", { name: "查看写回记录" }));
    await screen.findByText("/media/.collect-metadata-backups/old.bak");
    click("关闭");
    expect(screen.queryByRole("dialog", { name: "Emby 媒体写回" })).toBeNull();
  });

  it("Web 没有 PostgreSQL 时还能预览文件夹", async () => {
    const calls = harness([], false);
    const { container } = render(<App />);
    await screen.findByText("Web 文件夹刮削需要连接 PostgreSQL 后提交后台任务。");
    expect((button("选择媒体文件夹") as HTMLButtonElement).disabled).toBe(false);
    const file = new File([""], "movie.mkv");
    Object.defineProperty(file, "webkitRelativePath", { value: "电影/movie.mkv" });
    fireEvent.change(container.querySelector("input[type=file]")!, { target: { files: [file] } });
    await screen.findByRole("list", { name: "待刮削作品" });
    expect((button("开始刮削元数据") as HTMLButtonElement).disabled).toBe(true);
    expect(calls.mock.calls.some(([route]) => route === "/api/folder-batches")).toBe(false);
    click("后台任务");
    expect(screen.getByText("PostgreSQL 连接异常，无法读取后台任务。")).toBeTruthy();
    click("数据库设置");
    expect(screen.getByRole("heading", { name: "设置", level: 1 })).toBeTruthy();
  });

  it("搜索和勾选文件夹作品后提交完整分组，重新扫描时恢复全选", async () => {
    const calls = harness();
    const movie = "媒体/寄生虫 (2019).mkv";
    const episodes = ["媒体/暗黑/S01E01.mkv", "媒体/暗黑/S01E02.mkv"];
    const paths = [episodes[0], movie, episodes[1], "媒体/notes.txt"];
    const preview = {
      works: [
        { kind: "movie", query: "寄生虫", file_count: 1, source_files: [movie] },
        { kind: "series", query: "暗黑", file_count: 2, source_files: episodes },
      ],
      files: 3, skipped: 1, unrecognized: [],
    };
    const defaultRequest = calls.getMockImplementation()!;
    calls.mockImplementation((route, options) => route === "/api/folder-preview"
      ? Promise.resolve(response(preview)) : defaultRequest(route, options));

    const { container } = render(<App />);
    await screen.findByRole("button", { name: "选择媒体文件夹" });
    const picker = container.querySelector<HTMLInputElement>("input[type=file]")!;
    const files = paths.map((path) => {
      const file = new File([], path.split("/").at(-1)!);
      Object.defineProperty(file, "webkitRelativePath", { value: path });
      return file;
    });
    const check = (name: string) => screen.getByRole("checkbox", { name, exact: true }) as HTMLInputElement;
    fireEvent.change(picker, { target: { files } });
    await screen.findByRole("checkbox", { name: "暗黑" });
    expect(check("寄生虫").checked).toBe(true);
    expect(check("暗黑").checked).toBe(true);
    setLabel("搜索作品或文件名", "S01E02");
    expect(screen.queryByRole("checkbox", { name: "寄生虫" })).toBeNull();
    click("暗黑 的 2 个关联文件");
    const sourceFiles = screen.getByRole("list", { name: "暗黑 的关联文件" });
    expect(within(sourceFiles).getAllByRole("listitem").map((node) => node.textContent)).toEqual(episodes);
    click("仅选当前结果");
    click("取消选择当前结果");
    expect(button("开始刮削元数据")).toHaveProperty("disabled", true);
    click("选择当前结果");
    setLabel("搜索作品或文件名", "寄生虫");
    expect(check("寄生虫").checked).toBe(false);
    expect(screen.queryByRole("checkbox", { name: "暗黑" })).toBeNull();
    click("开始刮削元数据");
    const submissions = () => calls.mock.calls.filter(([route]) => route === "/api/folder-batches")
      .map(([, options]) => JSON.parse(String(options?.body)));
    await waitFor(() => expect(submissions()).toEqual([episodes]));

    await screen.findByRole("button", { name: "选择媒体文件夹" });
    fireEvent.change(picker, { target: { files } });
    await screen.findByRole("checkbox", { name: "暗黑" });
    fireEvent.click(check("寄生虫"));
    expect(check("寄生虫").checked).toBe(false);
    fireEvent.change(picker, { target: { files } });
    await waitFor(() => expect(check("寄生虫").checked).toBe(true));
    click("开始刮削元数据");
    await waitFor(() => expect(submissions()).toEqual([episodes, paths]));
  });

  it("浏览服务器挂载目录，预览后才提交共享文件", async () => {
    const calls = harness();
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "浏览服务器挂载目录" }));
    await screen.findByLabelText("子目录");
    setLabel("子目录", "NAS 电影");
    click("打开子目录");
    await screen.findByText("共享目录 / NAS 电影");
    click("上一级");
    await screen.findByLabelText("子目录");
    setLabel("子目录", "NAS 电影");
    click("打开子目录");
    await screen.findByText("共享目录 / NAS 电影");
    click("预览当前挂载目录");
    const posters = await screen.findByRole("list", { name: "待刮削作品" });
    expect(within(posters).getByTitle("NAS 作品")).toBeTruthy();
    expect(calls.mock.calls.some(([route]) => route === "/api/folder-batches")).toBe(false);
    click("开始刮削元数据");
    await screen.findByText(/已提交 1 部作品/);
    const submission = calls.mock.calls.find(([route]) => route === "/api/folder-batches");
    expect(JSON.parse(String(submission?.[1]?.body))).toEqual(["NAS 电影/Movie.mkv"]);
  });

  it("提交文件夹和手动列表，并处理暂停、继续、取消", async () => {
    const calls = harness([{ ...item, stage: "queued", has_result: false, file_count: 0, output: null }]);
    const defaultRequest = calls.getMockImplementation()!;
    calls.mockImplementation((route, options) => route === "/api/batches" && options?.method === "POST"
      ? Promise.resolve(response(10, 201))
      : defaultRequest(route, options));
    const { container } = render(<App />);
    click("后台任务");
    await screen.findByRole("button", { name: "暂停批次" });
    click("暂停批次");
    await screen.findByRole("button", { name: "继续批次" });
    click("继续批次");
    await screen.findByRole("button", { name: "取消批次" });
    click("取消批次");
    click("返回");
    click("取消批次");
    click("确认取消");
    await screen.findByText("已取消", { exact: true });
    click("刮削工作台");
    await screen.findByRole("button", { name: "选择媒体文件夹" });
    const files = container.querySelector<HTMLInputElement>("input[type=file]")!;
    const file = new File([""], "work.mkv");
    Object.defineProperty(file, "webkitRelativePath", { value: "媒体/work.mkv" });
    fireEvent.change(files, { target: { files: [file] } });
    const posters = await screen.findByRole("list", { name: "待刮削作品" });
    expect(within(posters).getByTitle("文件夹中的电影")).toBeTruthy();
    expect(screen.getByText("识别到 1 部作品，关联 1 个文件，跳过 1 个文件。")).toBeTruthy();
    expect(calls.mock.calls.some(([route]) => route === "/api/folder-batches")).toBe(false);
    details("查看未识别的视频");
    await screen.findByText("媒体/未知.mkv");
    click("取消预览");
    expect(screen.queryByRole("list", { name: "待刮削作品" })).toBeNull();
    expect(calls.mock.calls.some(([route]) => route === "/api/folder-batches")).toBe(false);
    fireEvent.change(files, { target: { files: [file] } });
    await screen.findByRole("list", { name: "待刮削作品" });
    click("开始刮削元数据");
    await screen.findByText(/已提交 1 部作品/);
    const submitted = calls.mock.calls.filter(([route]) => route === "/api/folder-batches");
    expect(submitted).toHaveLength(1);
    expect(JSON.parse(String(submitted[0][1]?.body))).toEqual(["媒体/work.mkv"]);
    expect(screen.queryByRole("list", { name: "批次作品海报" })).toBeNull();
    click("查看批次 #9");
    await screen.findByRole("list", { name: "批次作品海报" });
    click("刮削工作台");
    details("手动输入作品");
    setLabel("作品清单", "电影：片名\n剧集：剧名\nABC-123");
    setLabel("默认类型", "av");
    click("提交后台采集");
    fireEvent.click(await screen.findByRole("button", { name: "查看批次 #10" }));
    expect(await screen.findByText("批次 #10")).toBeTruthy();
  });

  it("在媒体库海报的条目信息中链接站点 ID", async () => {
    const show = { id: "31", kind: "series" as const, title: "『你们先走我断后』，于是10年后我成为了传说",
      year: 2026, original_title: null, overview: null, genres: [], rating: null,
      runtime_minutes: null, poster: "poster", backdrop: null, tmdb_id: "302051", bangumi_id: "590786" };
    const film = { ...show, id: "45", kind: "movie" as const, title: "IDPC-032", tmdb_id: null, bangumi_id: null };
    const showLinks = [
      { provider: "TMDB", url: "https://www.themoviedb.org/tv/302051-i-became-a-legend-after-my-10-year-long-last-stand" },
      { provider: "Bangumi", url: "https://bgm.tv/subject/590786" },
    ];
    const filmLinks = [
      { provider: "JavBus", url: "https://www.javbus.com/IDPC-032" },
      { provider: "JavDB", url: "https://javdb.com/v/Aq2xee" },
    ];
    const calls = harness([], true, [{ id: "13", name: "媒体库", works: [show, film] }]);
    const defaultRequest = calls.getMockImplementation()!;
    calls.mockImplementation((route, options) => {
      if (route === "/api/emby/items/31/sources") return Promise.resolve(response(showLinks));
      if (route === "/api/emby/items/45/sources") return Promise.resolve(response(filmLinks));
      return defaultRequest(route, options);
    });
    render(<App />);
    const poster = await screen.findByRole("button", { name: new RegExp(show.title) });
    expect(calls.mock.calls.some(([route]) => route.endsWith("/sources"))).toBe(false);
    fireEvent.click(poster);
    const showDetails = within(screen.getByRole("heading", { name: "条目信息" }).parentElement!);
    await waitFor(() => expect(showDetails.getByRole("link", { name: "302051" }).getAttribute("href")).toBe(showLinks[0].url));
    expect(showDetails.getByRole("link", { name: "590786" }).getAttribute("href")).toBe(showLinks[1].url);
    expect(screen.queryByRole("heading", { name: "刮削来源" })).toBeNull();
    click("关闭详情");
    click(/^IDPC-032/);
    const filmDetails = within((await screen.findByRole("heading", { name: "条目信息" })).parentElement!);
    expect(filmDetails.getByRole("link", { name: "IDPC-032" }).getAttribute("href")).toBe(filmLinks[0].url);
    expect(filmDetails.getByRole("link", { name: "Aq2xee" }).getAttribute("href")).toBe(filmLinks[1].url);
  });

  it("切换 Emby 媒体库和详情标签，读取演职员头像并锁定背景滚动",  async () => {
    const film = { id: "30", kind: "movie" as const, title: "Emby 电影", year: 2019,
      original_title: "Poster Movie", overview: "Emby 已有剧情简介", genres: ["悬疑"], rating: 8.5,
      imdb_rating: { value: 8.6, count: 12345 }, critic_rating: 96, official_rating: "R",
      tmdb_id: "496243", bangumi_id: "303162", tags: ["剧情"],
      runtime_minutes: 120, poster: "fixture", backdrop: "wide", logo: "transparent", landscape: "thumbnail" };
    const calls = harness([], true, [
      { id: "12", name: "电影馆", works: [film] },
      { id: "13", name: "剧集馆", works: [{ ...film, id: "31", title: "Emby 剧集", kind: "series", poster: null, backdrop: null, logo: null, landscape: null }] },
      { id: "14", name: "空媒体库", works: [] },
    ]);
    const episode: EmbyEpisodePreview = { id: "34", number: 1, last_number: null, title: "第一集",
      original_title: "First Episode", overview: "这是第一集的简介。", date: "2017-12-01",
      runtime_minutes: 43, rating: 9.2, image: "still" };
    const defaultRequest = calls.getMockImplementation()!;
    calls.mockImplementation((route, options) => route === "/api/emby/series/31"
      ? Promise.resolve(response({ partial: false, seasons: [
        { number: 1, title: "第一季", episodes: [episode] },
        { number: 2, title: "第二季", episodes: [{ ...episode, id: "35", title: "回归", overview: "这是第二季第一集的简介。" }] },
      ] }))
      : route === "/api/emby/credits/30"
        ? Promise.resolve(response([
          { id: "99", name: "测试导演", role: "director", detail: null, portrait: "director" },
          { id: "98", name: "测试声优", role: "voice", detail: "主角", portrait: "voice" },
        ]))
        : defaultRequest(route, options));
    const { container } = render(<App />);
    const filmButton = await screen.findByRole("button", { name: /^Emby 电影/ });
    const filmPanel = screen.getByRole("tabpanel", { name: "电影馆" });
    expect(filmPanel.hasAttribute("tabindex")).toBe(false);
    expect(within(filmPanel).getByRole("button", { name: /^Emby 电影/ })).toBe(filmButton);
    expect(filmButton.tabIndex).toBe(0);
    expect(screen.getByRole("radio", { name: "Emby Server" })).toHaveProperty("checked", true);
    expect(screen.getByRole("tab", { name: "剧集馆" }).getAttribute("aria-selected")).toBe("false");
    expect(screen.getByRole("tab", { name: "空媒体库" })).toBeTruthy();
    expect(screen.queryByRole("heading", { name: "剧集馆" })).toBeNull();
    expect(screen.queryByRole("button", { name: /^Emby 剧集/ })).toBeNull();
    expect(screen.getByText("3 个媒体库 · 2 部作品")).toBeTruthy();
    const poster = filmButton.closest("li")!.querySelector("img")!;
    expect(poster.getAttribute("src")).toBe("/api/emby/images/30/poster?v=fixture");
    expect(within(filmButton.closest("li")!).getByText("正在加载图片…")).toBeTruthy();
    fireEvent.error(poster);
    expect(within(filmButton.closest("li")!).getByText("图片加载失败")).toBeTruthy();
    expect(within(filmButton.closest("li")!).queryByText("无海报")).toBeNull();
    expect(calls.mock.calls.some(([route]) => route.startsWith("/api/emby/credits/"))).toBe(false);
    expect(calls.mock.calls.some(([route]) => route === "/api/emby/import-all")).toBe(false);

    fireEvent.click(filmButton);
    const detail = screen.getByRole("dialog", { name: "Emby 电影" });
    expect(within(detail).getByText("Emby 已有剧情简介")).toBeTruthy();
    expect(within(detail).getByText("社区评分").nextElementSibling?.textContent).toBe("8.5 / 10");
    expect(within(detail).getByText("原名").nextElementSibling?.textContent).toBe("Poster Movie");
    expect(within(detail).getByText("内容分级").nextElementSibling?.textContent).toBe("R");
    expect(within(detail).getByText("TMDB ID").nextElementSibling?.textContent).toBe("496243");
    expect(within(detail).getByText("8.6 / 10 · 12,345 人评价")).toBeTruthy();
    expect(within(detail).getByText("96 / 100")).toBeTruthy();
    expect(within(detail).getByText("303162")).toBeTruthy();
    expect(within(detail).getByText("剧情")).toBeTruthy();
    fireEvent.click(within(detail).getByRole("tab", { name: "图片" }));
    const pictures = within(detail).getByRole("tabpanel", { name: "图片" });
    expect(within(pictures).getByRole("img", { name: "《Emby 电影》海报" }).getAttribute("src")).toBe("/api/emby/images/30/poster?v=fixture");
    expect(within(pictures).getByRole("img", { name: "《Emby 电影》透明标题图" }).getAttribute("src")).toBe("/api/emby/images/30/logo?v=transparent");
    expect(within(pictures).getByRole("img", { name: "《Emby 电影》横版缩略图" }).getAttribute("src")).toBe("/api/emby/images/30/landscape?v=thumbnail");
    const backdrop = within(pictures).getByRole("img", { name: "《Emby 电影》背景图" });
    expect(backdrop.getAttribute("src")).toBe("/api/emby/images/30/backdrop?v=wide");
    fireEvent.error(backdrop);
    expect(within(pictures).getByText("图片加载失败")).toBeTruthy();
    expect(document.documentElement.style.overflow).toBe("hidden");
    fireEvent.click(within(detail).getByRole("tab", { name: "演职员" }));
    const director = await within(detail).findByText("测试导演");
    expect(director.closest("li")?.querySelector("img")?.getAttribute("src")).toBe("/api/emby/images/99/portrait?v=director");
    expect(within(detail).getByRole("heading", { name: "声优" })).toBeTruthy();
    expect(within(detail).getByText("测试声优")).toBeTruthy();
    expect(within(detail).queryByText("Emby 已有剧情简介")).toBeNull();
    click("关闭详情");
    expect(container.querySelector("dialog")).toBeNull();
    expect(document.documentElement.style.overflow).toBe("");
    expect(calls.mock.calls.some(([route]) => route.startsWith("/api/emby/series/"))).toBe(false);

    fireEvent.keyDown(screen.getByRole("tab", { name: "电影馆" }), { key: "ArrowRight" });
    expect(screen.queryByRole("button", { name: /^Emby 电影/ })).toBeNull();
    expect(button(/^Emby 剧集/).closest("li")!.querySelector("img")).toBeNull();
    click(/^Emby 剧集/);
    fireEvent.click(screen.getByRole("tab", { name: "图片" }));
    const emptyPictures = screen.getByRole("tabpanel", { name: "图片" });
    expect(within(emptyPictures).getByText("无海报")).toBeTruthy();
    expect(within(emptyPictures).getByText("无背景图")).toBeTruthy();
    expect(within(emptyPictures).getByText("无透明标题图")).toBeTruthy();
    expect(within(emptyPictures).getByText("无横版缩略图")).toBeTruthy();
    click("刮削此剧集");
    confirmScrape();
    await screen.findByText("Collect Metadata 已创建后台采集任务 #9。");
    expect(calls.mock.calls.find(([route]) => route === "/api/emby/items/31/scrape")?.[1]?.body).toBe('"series"');
    fireEvent.click(screen.getByRole("tab", { name: "季与分集" }));
    await screen.findByRole("heading", { name: "季与分集" });
    fireEvent.click(await screen.findByRole("button", { name: "第 2 季" }));
    const episodeButton = button(/回归/);
    fireEvent.click(episodeButton);
    const episodeDetail = screen.getByRole("dialog", { name: "回归" });
    expect(within(episodeDetail).getByText("这是第二季第一集的简介。")).toBeTruthy();
    expect(within(episodeDetail).getByText("2017-12-01")).toBeTruthy();
    expect(episodeDetail.querySelector(".episode-detail img")?.getAttribute("src")).toBe("/api/emby/images/35/episode?v=still");
    fireEvent.click(within(episodeDetail).getByRole("button", { name: "刮削此分集" }));
    confirmScrape();
    await within(episodeDetail.querySelector(".episode-detail")!).findByText("Collect Metadata 已创建后台采集任务 #9。");
    expect(calls.mock.calls.find(([route]) => route === "/api/emby/items/35/scrape")?.[1]?.body).toBe('"episode"');
    click(/返回分集/);
    expect(button("第 2 季").getAttribute("aria-pressed")).toBe("true");
    expect(document.activeElement).toBe(episodeButton);
    click("关闭详情");
    click("刮削全部媒体库");
    confirmScrape();
    await screen.findByText(/Collect Metadata 已为 Emby 的全部媒体库创建后台采集任务/);
    expect(calls.mock.calls.filter(([route]) => route === "/api/emby/import-all")).toHaveLength(1);
    expect(screen.getByRole("tab", { name: "电影馆" })).toBeTruthy();
    fireEvent.click(screen.getByRole("tab", { name: "空媒体库" }));
    expect(screen.getByRole("tabpanel", { name: "空媒体库" }).tabIndex).toBe(0);
  });

  it("单独筛选缺简介的分集，并从剧集海报定位到缺简介的季集", async () => {
    const series = { id: "30", kind: "series" as const, title: "已有作品简介", year: 2026,
      original_title: null, overview: "整部剧简介", genres: [], rating: null,
      runtime_minutes: null, poster: null, backdrop: null };
    const calls = harness([], true, [{ id: "7", name: "影片库", works: [
      series, { ...series, id: "31", title: "另一部剧集", overview: null },
    ] }]);
    const defaultRequest = calls.getMockImplementation()!;
    const missingRoute = "/api/emby/libraries/7/missing-episode-overviews";
    let attempt = 0;
    let overviewRequests = 0;
    calls.mockImplementation((route, options) => {
      if (route === missingRoute) return Promise.resolve(++attempt === 1
        ? response({ error: "分集资料暂不可用。" }, 400) : response({ "30": ["52"] }));
      if (route === "/api/emby/episodes/52/overview") {
        overviewRequests++;
        return Promise.resolve(response({ overview: "Bangumi 的简体中文简介", source: "Bangumi" }));
      }
      if (route === "/api/emby/series/30") return Promise.resolve(response({ partial: false, seasons: [
        { number: 1, title: null, episodes: [{ id: "51", number: 1, title: "有简介的一集", overview: "简介" }] },
        { number: 2, title: null, episodes: [{ id: "52", number: 1, title: "缺简介的一集", overview: null }] },
      ] }));
      return defaultRequest(route, options);
    });
    render(<App />);
    await screen.findByRole("button", { name: /^已有作品简介/ });
    expect(attempt).toBe(0);
    setLabel("资料完整性", "overview");
    expect(screen.queryByRole("button", { name: /^已有作品简介/ })).toBeNull();
    expect(button(/^另一部剧集/)).toBeTruthy();

    setLabel("资料完整性", "episode-overview");
    expect(screen.getByText("正在检查分集简介…")).toBeTruthy();
    await screen.findByText("【错误码 HTTP_400】分集资料暂不可用。");
    expect(screen.queryByText("没有符合筛选条件的作品。")).toBeNull();
    click("重试");
    const work = await screen.findByRole("button", { name: /^已有作品简介.*缺 1 集简介/ });
    expect(screen.getByText("显示 1 部 · 共缺 1 集简介")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /^另一部剧集/ })).toBeNull();
    fireEvent.click(work);
    const detail = screen.getByRole("dialog", { name: "已有作品简介" });
    expect(within(detail).getByRole("tab", { name: "季与分集" }).getAttribute("aria-selected")).toBe("true");
    const episode = await within(detail).findByRole("button", { name: /缺简介的一集/ });
    expect(overviewRequests).toBe(0);
    expect(within(detail).queryByRole("button", { name: "第 1 季" })).toBeNull();
    const filter = within(detail).getByRole("checkbox", { name: "仅看缺少简介的分集" });
    fireEvent.click(episode);
    await screen.findByText("Bangumi 的简体中文简介");
    expect(screen.getByText("简介来源 · Bangumi")).toBeTruthy();
    click("刮削此分集");
    confirmScrape();
    await waitFor(() => expect(overviewRequests).toBe(2));
    click(/返回分集/);
    fireEvent.click(filter);
    expect(within(detail).getByRole("button", { name: /有简介的一集/ })).toBeTruthy();
  });

  it("在 Emby 库中搜索、筛缺资料并保持跨筛选选择，支持普通和 AI 刮削", async () => {
    const film = { id: "30", kind: "movie" as const, title: "红辣椒", year: 2006,
      original_title: "Paprika", overview: "梦境", genres: [], rating: null,
      runtime_minutes: null, poster: null, backdrop: null };
    const series = { ...film, id: "31", kind: "series" as const, title: "暗黑",
      original_title: "Dark", overview: null, poster: "art", year: 2017 };
    const calls = harness([], true, [{ id: "7", name: "影片库", works: [film, series] }], true);
    render(<App />);
    await screen.findByRole("button", { name: /^红辣椒/ });
    expect(screen.queryByRole("checkbox", { name: "选择 红辣椒" })).toBeNull();
    expect(screen.queryByRole("button", { name: "刮削所选" })).toBeNull();
    click("选择");
    setLabel("资料完整性", "poster");
    expect(screen.queryByRole("checkbox", { name: "选择 暗黑" })).toBeNull();
    click("选择当前结果");
    expect(screen.getByRole("checkbox", { name: "选择 红辣椒" })).toHaveProperty("checked", true);
    setLabel("资料完整性", "overview");
    setLabel("搜索片名", "Ｄａｒｋ");
    fireEvent.click(screen.getByRole("checkbox", { name: "选择 暗黑" }));
    expect(screen.getByText("显示 1 部 · 已选 2 部")).toBeTruthy();
    click("刮削所选");
    confirmScrape("AI 刮削");
    await screen.findByText("Collect Metadata 已为所选 2 部作品创建 AI 刮削任务。");
    const requests = () => calls.mock.calls.filter(([route]) => route === "/api/emby/import-selection");
    expect(JSON.parse(String(requests()[0][1]?.body))).toEqual({
      items: [{ id: "30", scope: "movie" }, { id: "31", scope: "series" }], use_ai: true,
    });
    await waitFor(() => expect(screen.queryByRole("button", { name: "刮削所选" })).toBeNull());
    expect(screen.queryByRole("checkbox", { name: "选择 暗黑" })).toBeNull();
    click("选择");
    fireEvent.click(screen.getByRole("checkbox", { name: "选择 暗黑" }));
    click("刮削所选");
    confirmScrape();
    await waitFor(() => expect(requests()).toHaveLength(2));
    expect(JSON.parse(String(requests()[1][1]?.body))).toEqual({
      items: [{ id: "31", scope: "series" }], use_ai: false,
    });
  });

  it("没有 PostgreSQL 时，单部和多选刮削直接提交给 Emby", async () => {
    const film = { id: "30", kind: "movie" as const, title: "红辣椒", year: 2006,
      original_title: null, overview: null, genres: [], rating: null,
      runtime_minutes: null, poster: null, backdrop: null };
    const calls = harness([], false, [{ id: "7", name: "影片库", works: [film, {
      ...film, id: "31", title: "暗黑", kind: "series",
    }] }], true);
    const defaultRequest = calls.getMockImplementation()!;
    let failSeries = true;
    const id = "1234567890abcdef1234567890abcdef";
    calls.mockImplementation((route, options) => route === "/api/emby/refresh"
      ? Promise.resolve(failSeries && JSON.parse(String(options?.body)).id === "31"
        ? response({ code: "EMBY_REFRESH_FAILED", error: "无法连接 Emby。", diagnostic_id: id }, 400) : response(null, 204))
      : defaultRequest(route, options));
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: /^红辣椒/ }));
    click("刮削此影片");
    expect(screen.getByRole("radio", { name: "Emby 普通刮削" })).toHaveProperty("checked", true);
    expect(screen.queryByRole("radio", { name: "Collect Metadata 后台采集" })).toBeNull();
    confirmScrape();
    await screen.findByText("Emby 已接收刮削请求。由该媒体库的元数据下载器执行。");
    click("关闭详情");

    click("选择");
    click("选择当前结果");
    click("刮削所选");
    expect(screen.queryByRole("radio", { name: "Collect Metadata AI 刮削" })).toBeNull();
    confirmScrape();
    await screen.findByText(`1 部作品提交失败。【错误码 EMBY_REFRESH_FAILED】无法连接 Emby。（诊断编号 ${id}）`);
    expect(screen.getByRole("checkbox", { name: "选择 红辣椒" })).toHaveProperty("checked", false);
    expect(screen.getByRole("checkbox", { name: "选择 暗黑" })).toHaveProperty("checked", true);
    failSeries = false;
    click("刮削所选");
    confirmScrape();
    await waitFor(() => expect(screen.queryByRole("checkbox", { name: "选择 暗黑" })).toBeNull());
    expect(calls.mock.calls.filter(([route]) => route === "/api/emby/refresh")
      .map(([, options]) => JSON.parse(String(options?.body)).id)).toEqual(["30", "30", "31", "31"]);
    expect(calls.mock.calls.some(([route]) => route === "/api/emby/import-selection")).toBe(false);
  });

  it("在原批次条目搜索新匹配或直接按 TMDB ID 重新采集", async () => {
    const row: BatchRow = { id: 19, query: "原条目", title: null, kind: "movie", stage: "not_found",
      message: null, has_result: false, candidates: null, cover_url: null,
      original_languages: [], file_count: 1, output: null };
    const calls = harness([row]);
    render(<App />);
    click("后台任务");
    fireEvent.click(await screen.findByRole("button", { name: "纠正匹配" }));
    setLabel("片名或 TMDB ID", "寄生虫");
    click("搜索作品");
    await screen.findByRole("option", { name: /寄生虫 · 2019/ });
    setLabel("搜索结果", "0");
    click("重新采集并记住");
    await screen.findByText(/已提交纠正匹配/);
    const requests = () => calls.mock.calls.filter(([route]) => route === "/api/batches/9/rows/19/match");
    expect(JSON.parse(String(requests()[0][1]?.body))).toEqual({ provider: "tmdb", id: "496243" });
    click("纠正匹配");
    setLabel("片名或 TMDB ID", "tmdb:1234");
    click("重新采集并记住");
    await waitFor(() => expect(requests()).toHaveLength(2));
    expect(JSON.parse(String(requests()[1][1]?.body))).toEqual({ provider: "tmdb", id: "1234" });
  });

  it("按当前库或单部影片提交刮削，并在确认后单独向 Emby 提交覆盖", async () => {
    const film = { id: "30", kind: "movie" as const, title: "红辣椒", year: 2006,
      original_title: null, overview: null, genres: [], rating: null,
      runtime_minutes: null, poster: null, backdrop: null };
    const calls = harness([], true, [
      { id: "7", name: "动画电影", works: [film] },
      { id: "8", name: "私人影片", works: [{ ...film, id: "40", title: "家庭旅行", year: null }] },
    ]);
    const defaultRequest = calls.getMockImplementation()!;
    const overwriteRequests = () => calls.mock.calls.filter(([route]) => route === "/api/emby/overwrite");
    calls.mockImplementation((route, options) => route === "/api/emby/overwrite"
      ? Promise.resolve(response(null, 204))
      : defaultRequest(route, options));
    render(<App />);
    const animated = await screen.findByRole("tabpanel", { name: "动画电影" });
    expect(screen.getByRole("button", { name: "重新读取媒体库" })).toBeTruthy();
    expect(within(animated).getByLabelText("资料完整性")).toBeTruthy();
    const libraryScrape = within(animated).getByRole("button", { name: "刮削此媒体库" });
    fireEvent.click(libraryScrape);
    expect(calls.mock.calls.some(([route]) => route === "/api/emby/import")).toBe(false);
    expect(screen.getByRole("radio", { name: "Collect Metadata 后台采集" })).toHaveProperty("checked", true);
    click("取消");
    expect(document.activeElement).toBe(libraryScrape);

    fireEvent.click(libraryScrape);
    confirmScrape();
    await within(animated).findByText("Collect Metadata 已创建后台采集任务 #9。");
    expect(calls.mock.calls.find(([route]) => route === "/api/emby/import")?.[1]?.body).toBe('"7"');

    click(/^红辣椒/);
    const animatedFilm = screen.getByRole("dialog", { name: "红辣椒" });
    fireEvent.click(within(animatedFilm).getByRole("button", { name: "刮削此影片" }));
    confirmScrape();
    await within(animatedFilm).findByText("Collect Metadata 已创建后台采集任务 #9。");
    expect(calls.mock.calls.find(([route]) => route === "/api/emby/items/30/scrape")?.[1]?.body).toBe('"movie"');
    fireEvent.click(within(animatedFilm).getByRole("button", { name: "查看批次 #9" }));
    expect(animatedFilm.isConnected).toBe(false);
    expect(await screen.findByRole("combobox", { name: "已提交批次" })).toHaveProperty("value", "9");
    click("刮削工作台");
    await screen.findByRole("tab", { name: "私人影片" });

    fireEvent.click(screen.getByRole("tab", { name: "私人影片" }));
    const privateLibrary = screen.getByRole("tabpanel", { name: "私人影片" });
    fireEvent.click(within(privateLibrary).getByRole("button", { name: "刮削此媒体库" }));
    const libraryDialog = screen.getByRole("dialog", { name: "选择刮削方式" });
    expect(within(libraryDialog).getByText("媒体库 · 私人影片")).toBeTruthy();
    expect(within(libraryDialog).queryByRole("checkbox", { name: "同时替换已有图片" })).toBeNull();
    expect(overwriteRequests()).toHaveLength(0);
    confirmScrape("覆盖刮削");
    await within(privateLibrary).findByText("Emby 已接收覆盖刮削请求。由该媒体库的元数据下载器执行。");
    expect(JSON.parse(String(overwriteRequests()[0][1]?.body))).toEqual({
      target: { type: "library", id: "8" }, replace_images: false,
    });

    click(/^家庭旅行/);
    const video = screen.getByRole("dialog", { name: "家庭旅行" });
    const open = () => fireEvent.click(within(video).getByRole("button", { name: "刮削此影片" }));
    open();
    fireEvent.click(screen.getByRole("radio", { name: "Emby 覆盖刮削" }));
    click("取消");
    expect(overwriteRequests()).toHaveLength(1);

    open();
    fireEvent.click(screen.getByRole("radio", { name: "Emby 覆盖刮削" }));
    const replaceImages = screen.getByRole("checkbox", { name: "同时替换已有图片" });
    expect(replaceImages).toHaveProperty("checked", false);
    fireEvent.click(replaceImages);
    click("确认覆盖刮削");
    await within(video).findByText("Emby 已接收覆盖刮削请求。由该媒体库的元数据下载器执行。");
    expect(overwriteRequests()).toHaveLength(2);
    expect(JSON.parse(String(overwriteRequests()[1][1]?.body))).toEqual({
      target: { type: "item", id: "40", scope: "movie" }, replace_images: true,
    });
    click("关闭详情");

    click("选择");
    click("选择当前结果");
    click("刮削所选");
    confirmScrape("覆盖刮削");
    await screen.findByText("Emby 已接收 1 部作品的覆盖刮削请求。由该媒体库的元数据下载器执行。");
    expect(overwriteRequests()).toHaveLength(3);
    expect(JSON.parse(String(overwriteRequests()[2][1]?.body))).toEqual({
      target: { type: "item", id: "40", scope: "movie" }, replace_images: false,
    });
    expect(calls.mock.calls.some(([route]) => route === "/api/emby/import-all")).toBe(false);
  });
});

it("识别非法输入及旧版本接口失败", async () => {
  const calls = harness();
  expect(() => parseBatch("  ", "movie")).toThrow("至少输入");
  expect(() => parseBatch(Array(101).fill("item").join("\n"), "movie")).toThrow("最多");
  expect(terminal("cancelled")).toBe(true);
  expect(safeUrl("https://a:b@example.com/p.jpg")).toBeNull();
  expect(safeUrl("broken")).toBeNull();
  expect(languageName("1-invalid")).toBe("1-invalid");
  await expect(configureDatabase("none")).rejects.toThrow("服务端");
  const id = "1234567890abcdef1234567890abcdef";
  calls.mockResolvedValueOnce(new Response(JSON.stringify({ error: "数据库不可用" }), {
    status: 503, headers: { "x-request-id": id },
  }));
  await expect(getBatchView(100)).rejects.toThrow(`【错误码 HTTP_503】数据库不可用（诊断编号 ${id}）`);
  calls.mockRejectedValueOnce(new TypeError("failed to fetch"));
  await expect(getBatchView(100)).rejects.toThrow("【错误码 NETWORK_UNREACHABLE】无法连接 Collect Metadata Web");
  calls.mockResolvedValueOnce(new Response("broken", { status: 503 }));
  await expect(getBatchView(100)).rejects.toThrow("【错误码 HTTP_503】服务请求失败（HTTP 503）");
});

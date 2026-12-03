import { useCallback, useEffect, useRef, useState } from "react";
import { clearHistory, getHistory, getHistoryLanguages, loadSnapshot } from "./api";
import { LanguageSelect, languageText, PosterCard } from "./Catalog";
import { DetailDialog } from "./DetailDialog";
import { errorText, mediaLabels, type LookupResponse, type MediaType, type Snapshot, type StorageStatus } from "./types";

export function History({ storage, onStorage, onShowDetail, onError }: {
  storage: StorageStatus;
  onStorage: (status: StorageStatus) => void;
  onShowDetail: () => void;
  onError: (message: string) => void;
}) {
  const [current, setCurrent] = useState<{ response: LookupResponse; opener: HTMLButtonElement } | null>(null);
  const [items, setItems] = useState<Snapshot[]>([]);
  const [more, setMore] = useState(false);
  const [busy, setBusy] = useState(false);
  const [opening, setOpening] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [kind, setKind] = useState<MediaType | "">("");
  const [language, setLanguage] = useState("");
  const [codes, setCodes] = useState<string[]>([]);
  const [languageError, setLanguageError] = useState<string | null>(null);
  const [clearing, setClearing] = useState(false);
  const [clearError, setClearError] = useState<string | null>(null);
  const [clearedCount, setClearedCount] = useState<number | null>(null);
  const [historyVersion, setHistoryVersion] = useState(0);
  const sequence = useRef(0);
  const openingSequence = useRef(0);
  const clearDialog = useRef<HTMLDialogElement>(null);
  const clearButton = useRef<HTMLButtonElement>(null);
  const cancelClearButton = useRef<HTMLButtonElement>(null);
  const canRead = storage !== "none" && storage !== "pending";

  const refresh = useCallback(async (before: number | null = null) => {
    const request = ++sequence.current;
    setBusy(true);
    setError(null);
    if (before === null) {
      setItems([]);
      setMore(false);
    }
    try {
      const page = await getHistory(before, kind || null, language || null);
      if (request !== sequence.current) return;
      setItems((previous) => before === null ? page : [...previous, ...page]);
      setMore(page.length === 50);
      onStorage("ready");
    } catch (error) {
      if (request !== sequence.current) return;
      setError(errorText(error));
      onStorage("failed");
    } finally {
      if (request === sequence.current) setBusy(false);
    }
  }, [onStorage, kind, language]);

  useEffect(() => {
    if (canRead) refresh();
    return () => { sequence.current += 1; };
  }, [canRead, historyVersion, refresh]);

  useEffect(() => {
    let active = true;
    if (canRead) getHistoryLanguages().then(
      (codes) => { if (active) { setCodes(codes); setLanguageError(null); } },
      (error) => { if (active) setLanguageError(errorText(error)); },
    );
    return () => { active = false; openingSequence.current += 1; };
  }, [canRead, historyVersion]);

  function closeClearDialog() {
    clearDialog.current?.close();
    clearButton.current?.focus();
  }

  async function confirmClear() {
    if (clearing) return;
    setClearing(true);
    setClearError(null);
    try {
      const count = await clearHistory();
      sequence.current += 1;
      setItems([]);
      setMore(false);
      setKind("");
      setLanguage("");
      setClearedCount(count);
      setHistoryVersion((version) => version + 1);
      closeClearDialog();
    } catch (error) {
      setClearError(errorText(error));
    } finally {
      setClearing(false);
    }
  }

  async function open(id: number, opener: HTMLButtonElement) {
    const request = ++openingSequence.current;
    setOpening(true);
    try {
      const snapshot = await loadSnapshot(id);
      if (request !== openingSequence.current) return;
      setCurrent({ response: snapshot, opener });
      onShowDetail();
      if (snapshot.storage_error) onStorage("failed");
      else if (snapshot.saved) onStorage("ready");
    } catch (error) {
      if (request === openingSequence.current) onError(errorText(error));
    } finally {
      if (request === openingSequence.current) setOpening(false);
    }
  }

  const status = error ? "" : storage === "none" ? "连接 PostgreSQL 后即可查看采集历史。" :
    busy || storage === "pending" ? "正在读取采集历史…" : !items.length ? "没有符合条件的采集记录。" : "";

  return (
    <>
      <section aria-labelledby="history-title">
        <div className="page-heading">
          <h1 id="history-title">采集历史</h1>
          <p>按作品类型或原始语言筛选已保存的记录，打开海报查看详情。</p>
        </div>
        <div className="panel mb-4 grid gap-3 sm:flex sm:flex-wrap sm:items-center [&_.field]:flex-1">
          <label className="filter">作品类型
            <select className="field" value={kind} onChange={(event) => setKind(event.target.value as MediaType | "")} disabled={!canRead}>
              <option value="">全部类型</option>
              {(Object.keys(mediaLabels) as MediaType[]).map((type) => <option key={type} value={type}>{mediaLabels[type]}</option>)}
            </select>
          </label>
          <LanguageSelect codes={codes} value={language} onChange={setLanguage} disabled={!canRead} />
          <div className="flex flex-wrap gap-2 sm:ms-auto">
            <button type="button" className="secondary" onClick={() => refresh()} disabled={busy || !canRead}>刷新</button>
            <button type="button" className="secondary text-danger" ref={clearButton} disabled={storage !== "ready" || opening}
              onClick={() => {
                setClearError(null);
                clearDialog.current?.showModal();
                cancelClearButton.current?.focus();
              }}>清空历史</button>
          </div>
        </div>
        <dialog className="work-preview max-w-[30rem]" ref={clearDialog} aria-labelledby="clear-history-title"
          aria-describedby="clear-history-description" onCancel={(event) => {
            event.preventDefault();
            if (!clearing) closeClearDialog();
          }}>
          <div className="space-y-4 p-4 sm:p-6">
            <h2 id="clear-history-title">清空采集历史？</h2>
            <p id="clear-history-description">
              此操作将清空所有采集历史，包括当前筛选条件之外的记录，且无法撤销。后台任务仍可查看结果并写回文件。
            </p>
            {clearError && <p className="batch-error" role="alert">{clearError}</p>}
            <div className="flex flex-wrap justify-end gap-2">
              <button type="button" className="secondary" ref={cancelClearButton} disabled={clearing} onClick={closeClearDialog}>取消</button>
              <button type="button" className="secondary border-danger text-danger enabled:hover:border-danger enabled:hover:bg-danger/10"
                disabled={clearing} onClick={() => void confirmClear()}>{clearing ? "正在清空…" : "确认清空"}</button>
            </div>
          </div>
        </dialog>
        {languageError && <p className="batch-error" role="alert">{languageError}</p>}
        {error && <p className="batch-error" role="alert">{error}</p>}
        {clearedCount !== null && <p className="mb-3 text-sm text-accent" role="status">
          {clearedCount === 0 ? "采集历史已为空。" : `已清空 ${clearedCount} 条采集记录。`}
        </p>}
        {status && <p className="catalog-empty" role="status">{status}</p>}
        <div className="poster-grid">
          {items.map((item) => <PosterCard key={item.id} title={item.title || item.code}
            cover={item.cover_url} disabled={opening} onOpen={(opener) => open(item.id, opener)}
            caption={[item.year, item.scope === "episode" ? "分集" : mediaLabels[item.media_type], languageText(item.original_languages)].filter(Boolean).join(" · ")} />)}
        </div>
        {more && <button type="button" className="secondary mt-3" onClick={() => refresh(items.at(-1)?.id ?? null)}
          disabled={busy}>加载更早的记录</button>}
      </section>
      {current && <DetailDialog response={current.response}
        opener={current.opener} closeLabel="返回采集历史" onDismiss={() => setCurrent(null)} />}
    </>
  );
}

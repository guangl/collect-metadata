import { useMemo, useState } from "react";
import { mediaLabels } from "../types";
import type { FolderPreview } from "./engine";

type Works = FolderPreview["works"];

function WorkRow({ work, checked, busy, onChange }: {
  work: Works[number];
  checked: boolean;
  busy: boolean;
  onChange: (checked: boolean) => void;
}) {
  const [expanded, setExpanded] = useState(false);
  return <li className="px-3 sm:px-4">
    <div className="flex flex-wrap items-center justify-between gap-x-3">
      <label className="flex min-h-12 min-w-0 flex-1 cursor-pointer items-center gap-3 py-2">
        <input type="checkbox" className="size-4 shrink-0" checked={checked} disabled={busy}
          aria-label={work.query} onChange={(event) => onChange(event.target.checked)} />
        <span className="min-w-0 text-sm [overflow-wrap:anywhere]">
          <strong title={work.query}>{work.query}</strong>
          <span className="ms-2 text-xs text-muted">{mediaLabels[work.kind]}</span>
        </span>
      </label>
      {work.source_files?.length
        ? <button type="button" className="min-h-11 px-1 text-sm text-accent hover:underline" aria-expanded={expanded}
            aria-label={`${work.query} 的 ${work.file_count} 个关联文件`} onClick={() => setExpanded(!expanded)}>
            <span aria-hidden="true">{expanded ? "▾" : "▸"}</span> {work.file_count} 个文件
          </button>
        : <span className="muted">{work.file_count} 个文件</span>}
    </div>
    {expanded && <ul className="mb-3 max-h-64 overflow-auto rounded-md bg-canvas p-3 font-mono text-xs leading-relaxed text-muted [overflow-wrap:anywhere]"
      aria-label={`${work.query} 的关联文件`}>
      {work.source_files?.map((path) => <li key={path}>{path}</li>)}
    </ul>}
  </li>;
}

function normalize(value: string) {
  return value.normalize("NFKC").toLowerCase();
}

export function FolderWorkPicker({ preview, selectedWorks, onSelectionChange, busy, disabled, actionLabel, onStart }: {
  preview: FolderPreview;
  selectedWorks: Works;
  onSelectionChange: (works: Works) => void;
  busy: boolean;
  disabled?: boolean;
  actionLabel: string;
  onStart: (works: Works) => void;
}) {
  const [query, setQuery] = useState("");
  const term = normalize(query.trim());
  const matches = useMemo(() => term ? preview.works.filter((work) =>
    normalize(work.query).includes(term) || work.source_files?.some((path) => normalize(path).includes(term))
  ) : preview.works, [preview.works, term]);
  const selected = new Set(selectedWorks);
  const selectedMatches = matches.filter((work) => selected.has(work)).length;
  const allMatchesSelected = matches.length > 0 && selectedMatches === matches.length;
  const outside = selectedWorks.length - selectedMatches;
  const fileCount = selectedWorks.reduce((count, work) => count + work.file_count, 0);

  function changeSelection(works: Works, checked: boolean) {
    const next = new Set(selected);
    for (const work of works) {
      if (checked) next.add(work);
      else next.delete(work);
    }
    onSelectionChange(preview.works.filter((work) => next.has(work)));
  }

  return <div className="space-y-3">
    <p className="muted">{`识别到 ${preview.works.length} 部作品，关联 ${preview.files} 个文件，跳过 ${preview.skipped} 个文件。`}</p>
    {preview.works.length > 0 ? <>
      <div className="flex flex-wrap items-end gap-2">
        <label className="grid w-full min-w-0 gap-1 text-sm text-muted sm:w-72">
          搜索作品或文件名
          <input type="search" className="field" value={query} disabled={busy}
            onChange={(event) => setQuery(event.target.value)} />
        </label>
        <button type="button" className="secondary" disabled={busy || !matches.length}
          onClick={() => changeSelection(matches, !allMatchesSelected)}>
          {allMatchesSelected ? "取消选择当前结果" : "选择当前结果"}
        </button>
        {term && matches.length > 0 && outside > 0 && <button type="button" className="secondary" disabled={busy}
          onClick={() => onSelectionChange(matches)}>仅选当前结果</button>}
      </div>
      <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-line bg-surface px-3 py-2">
        <p className="text-sm" role="status">
          <strong>已选 {selectedWorks.length} 部作品</strong> · {fileCount} 个文件
          {term && <span className="block text-xs text-muted">找到 {matches.length} 部{outside > 0 && `，另有 ${outside} 部已选作品在搜索结果之外`}</span>}
        </p>
        <button type="button" className="primary" disabled={busy || disabled || !selectedWorks.length}
          onClick={() => onStart(selectedWorks)}>{actionLabel}</button>
      </div>
      {matches.length > 0
        ? <ul className="divide-y divide-line rounded-lg border border-line bg-surface" role="list" aria-label="待刮削作品">
            {matches.map((work) => <WorkRow key={work.kind + ":" + work.query} work={work}
              checked={selected.has(work)} busy={busy} onChange={(checked) => changeSelection([work], checked)} />)}
          </ul>
        : <p className="catalog-empty">没有匹配的作品或文件。请更换搜索词。</p>}
    </> : <p className="catalog-empty">未识别到可刮削的作品。请检查视频扩展名、片名或季集编号，也可以更换文件夹。</p>}
  </div>;
}

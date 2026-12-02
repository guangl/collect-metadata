import type { ReactNode } from "react";
import { PosterArt } from "../Catalog";
import { mediaLabels } from "../types";
import type { FolderPreview } from "./engine";

export function FolderPreviewPanel({ preview, disabled, onStart, actionLabel, progress, children }: {
  preview: FolderPreview;
  disabled: boolean;
  onStart: () => void;
  actionLabel: string;
  progress?: string;
  children?: ReactNode;
}) {
  return <section className="mt-5 min-w-0" aria-labelledby="folder-preview-heading">
    <div className="section-heading items-center">
      <h2 id="folder-preview-heading">文件夹作品</h2>
      <button className="primary" type="button" disabled={disabled || !preview.works.length}
        onClick={onStart}>{actionLabel}</button>
    </div>
    <p className="muted" role="status">{progress ??
      `识别到 ${preview.works.length} 部作品，关联 ${preview.files} 个文件，跳过 ${preview.skipped} 个文件。`}</p>
    {children || (preview.works.length ? <ul className="poster-grid" role="list" aria-label="待刮削作品">
      {preview.works.map((work) => <li className="poster-card" key={work.kind + ":" + work.query}>
        <PosterArt />
        <div className="poster-caption">
          <strong title={work.query}>{work.query}</strong>
          <span>{mediaLabels[work.kind]} · {work.file_count} 个文件</span>
        </div>
      </li>)}
    </ul> : <p className="catalog-empty">未识别到可刮削的作品。请检查视频扩展名、片名或季集编号。</p>)}
  </section>;
}

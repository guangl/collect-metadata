import { useEffect, useState } from "react";
import { getStorageStatus } from "./api";
import { BackgroundTasks } from "./batch/BackgroundTasks";
import { Batch } from "./batch/Batch";
import type { FolderSelection } from "./batch/engine";
import { ExternalLink } from "./Catalog";
import { History } from "./History";
import { Settings, type SettingsSection } from "./Settings";
import { errorText, type StorageStatus } from "./types";
import { WorkspaceHeader, type View } from "./WorkspaceHeader";

function About({ onError }: { onError: (message: string) => void }) {
  return (
    <section className="max-w-form-page" aria-labelledby="about-title">
      <div className="page-heading">
        <h1 id="about-title">关于 Collect Metadata</h1>
        <p>为媒体库批量采集、整理并导出元数据。</p>
      </div>
      <div className="source-card max-w-2xl">
        <ExternalLink value="https://www.themoviedb.org/" onError={onError}>
          <img src="./tmdb-logo.svg" width="112" height="15" alt="TMDB" />
        </ExternalLink>
        <p lang="en">This product uses the TMDB API but is not endorsed or certified by TMDB.</p>
      </div>
    </section>
  );
}

export function App() {
  const [view, setView] = useState<View>("batch");
  const [storage, setStorage] = useState<StorageStatus>("pending");
  const [notice, setNotice] = useState<{ message: string; kind?: "error"; batch?: number } | null>(null);
  const [selectedBatch, setSelectedBatch] = useState<number | null>(null);
  const [databaseVersion, setDatabaseVersion] = useState(0);
  const [folderSelection, setFolderSelection] = useState<FolderSelection | null>(null);
  const [settingsSection, setSettingsSection] = useState<SettingsSection>("output");
  const noticeBatch = notice?.batch;

  const showInfo = (message: string) => setNotice({ message });
  const showError = (message: string) => setNotice({ message, kind: "error" });

  useEffect(() => {
    getStorageStatus().then(setStorage, (error) => {
      setStorage("failed");
      setNotice({ message: errorText(error), kind: "error" });
    });
  }, []);

  function navigate(next: View) {
    if (next === view) return;
    setNotice(null);
    setView(next);
    window.scrollTo(0, 0);
  }

  function batchCreated(id: number, message: string) {
    setSelectedBatch(id);
    setNotice({ message, batch: id });
  }

  function openBatch(id: number) {
    setSelectedBatch(id);
    navigate("tasks");
  }

  function openSettings(section: SettingsSection) {
    setSettingsSection(section);
    navigate("settings");
  }

  return (
    <div className="workspace-shell">
      <WorkspaceHeader view={view} setView={navigate} storage={storage} openStorage={() => openSettings("storage")} />
      <main className="min-w-0">
        {notice && <div className="mx-auto max-w-workspace px-gutter pt-3 text-sm text-accent [overflow-wrap:anywhere] data-[kind=error]:text-danger" role={notice.kind === "error" ? "alert" : "status"} data-kind={notice.kind}>
          {notice.message}
          {noticeBatch !== undefined && view !== "tasks" && <button type="button" className="ms-2 underline"
            onClick={() => openBatch(noticeBatch)}>查看批次 #{noticeBatch}</button>}
          {notice.kind === "error" && <button type="button" className="ms-2 underline" onClick={() => openSettings("diagnostics")}>日志与排查</button>}
        </div>}
        <div className="mx-auto max-w-workspace px-gutter pb-14 pt-5 sm:pt-7 lg:pt-9">
          <div hidden={view !== "batch"}><Batch key={databaseVersion} active={view === "batch"} storage={storage}
            folderSelection={folderSelection} setFolderSelection={setFolderSelection} onConfigure={() => openSettings("storage")}
            onConfigureEmby={() => openSettings("emby")}
            onNotice={showInfo} onBatchCreated={batchCreated} onOpenBatch={openBatch} /></div>
          <div hidden={view !== "tasks"}><BackgroundTasks key={databaseVersion} active={view === "tasks"} storage={storage}
            selected={selectedBatch} setSelected={setSelectedBatch} onConfigure={() => openSettings("storage")}
            onNotice={showInfo} onError={showError} /></div>
          {view === "settings" && (
            <Settings section={settingsSection} onSection={setSettingsSection} storage={storage}
              onStorage={setStorage} onError={showError} onConnected={() => {
                setStorage("ready");
                setSelectedBatch(null);
                setDatabaseVersion((version) => version + 1);
              }} />
          )}
          {view === "about" && <About onError={showError} />}
          {view === "history" && (
            <History storage={storage} onStorage={setStorage} onShowDetail={() => setNotice(null)} onError={showError} />
          )}
        </div>
      </main>
    </div>
  );
}

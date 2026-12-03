import { themeChoices, useTheme, type Theme } from "./theme";
import { storageLabels, type StorageStatus } from "./types";

const entries = [
  { name: "batch", label: "刮削工作台", icon: "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z" },
  { name: "tasks", label: "后台任务", icon: "M9 5H5v14h14V5h-4M9 4h6v3H9zM8 11h8m-8 4h8" },
  { name: "history", label: "采集历史", icon: "M4 9h16v10H4zM3 5h18v4H3zM10 13h4" },
  { name: "settings", label: "设置", icon: "M4 7h5m4 0h7M4 12h10m4 0h2M4 17h2m4 0h10M9 5v4m5 1v4m-8 1v4" },
  { name: "about", label: "关于", icon: "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0ZM12 11v5m0-8h.01" },
] as const;

export type View = typeof entries[number]["name"];

const shortStatus: Record<StorageStatus, string> = {
  pending: "检查中", ready: "已连接", failed: "连接异常", none: "未配置",
};

export function WorkspaceHeader({ view, setView, storage, openStorage }: {
  view: View; setView: (view: View) => void; storage: StorageStatus; openStorage: () => void;
}) {
  const [theme, setTheme] = useTheme();
  return (
    <header className="border-b border-line bg-header">
      <div className="mx-auto grid max-w-workspace grid-cols-[minmax(0,1fr)_auto] items-center gap-2 px-gutter py-3 lg:grid-cols-[1fr_auto_1fr] lg:gap-4">
        <button className="inline-flex min-h-11 min-w-0 items-center gap-2 justify-self-start text-start text-sm leading-tight" type="button" onClick={() => setView("batch")}>
          <img className="size-7 shrink-0 rounded-lg sm:size-[34px]" src="./icon.png" alt="" width="34" height="34" />
          <span>Collect <strong>Metadata</strong></span>
        </button>
        <nav className="col-span-full row-start-2 flex flex-wrap gap-1 lg:col-auto lg:row-auto lg:flex-nowrap" aria-label="工作区">
          {entries.map(({ name, label, icon }) => (
            <button type="button" className="nav-button grow whitespace-nowrap px-1 text-[13px] sm:px-3 sm:text-sm lg:grow-0" aria-current={view === name ? "page" : undefined}
              key={name} onClick={() => setView(name)}>
              <svg className="nav-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.65"
                strokeLinecap="round" strokeLinejoin="round" aria-hidden="true"><path d={icon} /></svg>{label}
            </button>
          ))}
        </nav>
        <div className="flex items-center justify-self-end gap-2">
          <button type="button" className="storage" data-status={storage} title={storageLabels[storage]}
            aria-label={"打开设置，" + storageLabels[storage]} onClick={openStorage}>
            <span className="storage-dot" aria-hidden="true" />
            <span className="sm:hidden">{shortStatus[storage]}</span>
            <span className="hidden sm:inline">{storageLabels[storage]}</span>
          </button>
          <label className="theme-control">
            <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.65"
              strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
              <path d={theme === "light" ? "M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.5 1.5m11 11L19 19M5 19l1.5-1.5m11-11L19 5M16 12a4 4 0 1 1-8 0 4 4 0 0 1 8 0Z" :
                theme === "dark" ? "M20.8 14.2A9 9 0 0 1 9.8 3.2a9 9 0 1 0 11 11Z" : "M3 5h18v12H3zM12 17v3m-4 0h8"} />
            </svg>
            <select className="field" aria-label="外观主题" value={theme} onChange={(event) => setTheme(event.target.value as Theme)}>
              {themeChoices.map(([value, label]) => <option key={value} value={value}>{label}</option>)}
            </select>
          </label>
        </div>
      </div>
    </header>
  );
}

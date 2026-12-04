import { useRef, useState } from "react";
import type { OutputOptions } from "./types";

const episodePreset = "${title} S${seasonFormat}E${episodeFormat}";
const fields = [
  ["directory_template", "作品目录名", "work-{row}"],
  ["filename_prefix", "资料文件名前缀", "例如 ${title}"],
  ["episode_template", "单集资料文件名前缀", episodePreset],
] as const;
type Field = typeof fields[number][0];

const common = [["title", "片名 / 剧名"], ["year", "年份"], ["id", "来源 ID"], ["type", "作品类型"], ["row", "条目编号"]];
const episode = [["seasonFormat", "两位季号"], ["episodeFormat", "两位集号"],
  ["season", "季号"], ["episode", "集号"], ["series", "剧名"], ["episodeTitle", "单集标题"]];

function exampleName(template: string, sample: Record<string, string>) {
  return template.trim().replace(/\$?\{([A-Za-z]+)\}/g, (placeholder, key: string) => sample[key] ?? placeholder)
    .replace(/[\/\\:<>|"?*]/g, "_").replace(/^[. _-]+|[. _-]+$/g, "");
}

const movie = { title: "寄生虫", year: "2019", id: "TMDB-movie-496243", type: "movie", row: "7" };
const show = { title: "星际牛仔", episodeTitle: "Honky Tonk Women", series: "星际牛仔", year: "1998",
  id: "Emby-320", type: "series", row: "8", season: "1", episode: "3", seasonFormat: "01", episodeFormat: "03" };

function examplePath(options: OutputOptions, single: boolean) {
  const data = single ? { ...show, title: show.episodeTitle } : movie;
  let directory = exampleName(options.directory_template, data);
  if (directory && options.directory_template.trim() !== "work-{row}") directory += `-${data.row}`;
  const override = single ? options.episode_template?.trim() : "";
  const prefix = exampleName(override || options.filename_prefix, override ? show : data);
  return `batch-3/${directory || `work-${data.row}`}/${prefix ? prefix + "-" : ""}metadata.json`;
}

export function NamingEditor({ options, disabled, onChange }: {
  options: OutputOptions; disabled: boolean; onChange: (key: Field, value: string) => void;
}) {
  const [active, setActive] = useState<Field>("directory_template");
  const inputs = useRef<Partial<Record<Field, HTMLInputElement | null>>>({});

  function insert(value: string) {
    const input = inputs.current[active];
    if (!input) return;
    const start = input.selectionStart ?? input.value.length;
    const end = input.selectionEnd ?? start;
    const replacement = input.value.slice(0, start) + value + input.value.slice(end);
    if (replacement.length > 160) return;
    onChange(active, replacement);
    requestAnimationFrame(() => {
      input.focus();
      input.setSelectionRange(start + value.length, start + value.length);
    });
  }

  return <fieldset className="output-naming" disabled={disabled}>
    <legend>命名模板</legend>
    <p className="muted">沿用 ani-rss 风格的 <code>{"${变量}"}</code>，旧的 <code>{"{变量}"}</code> 仍然可用。</p>
    <div className="grid gap-4 md:grid-cols-2">
      <div className="grid gap-2">
        {fields.map(([id, label, placeholder]) => <label key={id} className="batch-input grid gap-1">
          <span>{label}</span>
          <input className="field w-full" maxLength={160} ref={(node) => { inputs.current[id] = node; }}
            value={options[id] ?? ""} placeholder={placeholder} onFocus={() => setActive(id)}
            onChange={(event) => onChange(id, event.target.value)} />
        </label>)}
        <div className="flex flex-wrap gap-2" aria-label="命名示例">
          <button type="button" className="secondary" onClick={() => { onChange("directory_template", "${title} (${year})"); inputs.current.directory_template?.focus(); }}>片名＋年份</button>
          <button type="button" className="secondary" onClick={() => { onChange("episode_template", episodePreset); inputs.current.episode_template?.focus(); }}>剧名＋S01E03</button>
        </div>
      </div>
      <div className="rounded-md bg-canvas p-3">
        <p>插入变量 <span className="muted">· {fields.find(([id]) => id === active)?.[1]}</span></p>
        <div className="mt-2 flex flex-wrap gap-2">
          {(active === "episode_template" ? [...common, ...episode] : common).map(([key, label]) => {
            const token = "${" + key + "}";
            return <button className="secondary text-xs" type="button" key={key} title={label}
              aria-label={`插入 ${token}：${label}`} onClick={() => insert(token)}><code>{token}</code></button>;
          })}
        </div>
      </div>
    </div>
    <output className="naming-preview" aria-label="输出路径预览">
      <span>电影</span><code>{examplePath(options, false)}</code>
      <span>单集</span><code>{examplePath(options, true)}</code>
    </output>
    <p className="muted">单集模板留空时沿用通用前缀。原视频不会改名，NFO 仍按源视频文件名生成。</p>
  </fieldset>;
}

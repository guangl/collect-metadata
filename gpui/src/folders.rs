use super::*;
#[cfg(target_family = "wasm")]
use wasm_bindgen::prelude::*;

#[cfg(target_family = "wasm")]
#[wasm_bindgen(inline_js = r#"
export function chooseFiles() {
    return new Promise((resolve, reject) => {
        const picker = document.createElement('input');
        picker.type = 'file'; picker.webkitdirectory = true; picker.multiple = true;
        picker.oncancel = () => resolve('[]');
        picker.onchange = () => {
            if (picker.files.length > 30000) { reject(new Error('文件夹超过 30,000 个文件')); return; }
            resolve(JSON.stringify(Array.from(picker.files, f => f.webkitRelativePath || f.name)));
        };
        picker.click();
    });
}
"#)]
extern "C" {
    #[wasm_bindgen(js_name=chooseFiles)]
    fn choose_files() -> js_sys::Promise;
}

#[cfg(not(target_family = "wasm"))]
#[derive(Default)]
pub(super) struct FolderBrowser {
    segments: Vec<String>,
    offset: usize,
}

impl Workspace {
    #[cfg(not(target_family = "wasm"))]
    fn browse_local(&mut self, cx: &mut Context<Self>) -> Div {
        let mut out =
            column().child(self.action("open-browser", "打开浏览目录", cx, |s, _, cx| {
                if s.busy {
                    return;
                }
                let picked = cx.prompt_for_paths(PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some("打开浏览目录".into()),
                });
                let backend = s.backend.clone();
                s.execute(
                    async move {
                        match picked
                            .await
                            .map_err(|e| e.to_string())?
                            .map_err(|e| e.to_string())?
                            .and_then(|mut p| p.pop())
                        {
                            Some(path) => backend.remember_directory(path).await,
                            None => Ok(Value::Null),
                        }
                    },
                    Box::new(|s, v, _| {
                        if !v.is_null() {
                            s.browser = Default::default();
                            s.refresh();
                            s.known.insert("local-browser/list/[]".into(), Rc::new(v));
                        }
                    }),
                    cx,
                );
            }));
        let args = json!(self.browser.segments);
        let path = format!("local-browser/list/{args}");
        let Some(listing) = self.fetch(&path, cx) else {
            return out.child(self.message(&path));
        };
        if listing.is_null() {
            return out;
        }
        let root = label(&listing, "root");
        out = out.child(format!("{}/{}", root, self.browser.segments.join("/")));
        let mut controls = row();
        if !self.browser.segments.is_empty() {
            controls = controls.child(self.action("browser-up", "上一级", cx, |s, _, _| {
                s.browser.segments.pop();
                s.browser.offset = 0;
            }));
        }
        controls = controls.child(self.action(
            "browser-preview",
            "预览刮削此文件夹",
            cx,
            move |s, _, cx| {
                let backend = s.backend.clone();
                let path = format!("local-browser/preview/{args}");
                s.execute(
                    async move { backend.request(path, None).await },
                    Box::new(|s, v, _| s.install_folder(v)),
                    cx,
                );
            },
        ));
        let entries = arr(&listing["entries"]);
        if self.browser.offset > 0 {
            controls = controls.child(self.action("browser-prev", "上一页", cx, |s, _, _| {
                s.browser.offset = s.browser.offset.saturating_sub(36)
            }));
        }
        if self.browser.offset + 36 < entries.len() {
            controls = controls.child(self.action("browser-next", "下一页", cx, |s, _, _| {
                s.browser.offset += 36
            }));
        }
        out = out.child(controls);
        for (index, entry) in entries
            .iter()
            .enumerate()
            .skip(self.browser.offset)
            .take(36)
        {
            let name = label(entry, "name");
            let directory = entry["directory"] == true;
            let mut parts = self.browser.segments.clone();
            parts.push(name.clone());
            let kind = if directory {
                "directory-art"
            } else {
                "file-art"
            };
            let path = format!("local-browser/{kind}/{}", json!(parts));
            let mut line = row();
            if let Some(image) = self.cached_image(format!("{root}:{path}"), path, cx) {
                line = line.child(
                    img(image)
                        .w(px(40.))
                        .h(px(52.))
                        .object_fit(ObjectFit::Cover),
                );
            }
            if directory {
                line = line.child(self.action(
                    format!("browse-dir-{index}"),
                    name,
                    cx,
                    move |s, _, _| {
                        s.browser.segments = parts.clone();
                        s.browser.offset = 0;
                    },
                ));
            } else {
                line = line.child(name);
            }
            out = out.child(line);
        }
        out
    }

    fn install_folder(&mut self, v: Value) {
        if !v.is_null() {
            self.folder_selection = vec![true; arr(&v["preview"]["works"]).len()];
            self.selection = v;
            self.local_results.clear();
            self.offset = 0;
        }
    }

    fn choose_folder(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let backend = self.backend.clone();
        #[cfg(not(target_family = "wasm"))]
        let task = {
            let dialog = cx.prompt_for_paths(PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some("选择媒体文件夹".into()),
            });
            async move {
                let selected = dialog
                    .await
                    .map_err(|e| e.to_string())?
                    .map_err(|e| e.to_string())?;
                match selected.and_then(|mut paths| paths.pop()) {
                    Some(path) => backend.scan(path).await,
                    None => Ok(Value::Null),
                }
            }
        };
        #[cfg(target_family = "wasm")]
        let task = {
            let picked = choose_files();
            async move {
                let result = wasm_bindgen_futures::JsFuture::from(picked)
                    .await
                    .map_err(|e| format!("{e:?}"))?;
                let paths: Vec<String> =
                    serde_json::from_str(&result.as_string().unwrap_or_default())
                        .map_err(|e| e.to_string())?;
                if paths.is_empty() {
                    return Ok(Value::Null);
                }
                let name = paths[0].split('/').next().unwrap_or_default().to_owned();
                let preview = backend
                    .request("/api/folder-preview".into(), Some(json!(paths)))
                    .await?;
                Ok(json!({"folder":name,"paths":paths,"preview":preview}))
            }
        };
        self.execute(task, Box::new(|s, v, _| s.install_folder(v)), cx);
    }

    #[cfg(not(target_family = "wasm"))]
    fn run_local(&mut self, choice: Option<(usize, Value)>, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let works = arr(&self.selection["preview"]["works"]);
        if works.is_empty() {
            return;
        }
        let jobs: Vec<_> = works
            .iter()
            .enumerate()
            .filter(|(i, _)| {
                choice
                    .as_ref()
                    .map_or(self.folder_selection[*i], |(n, _)| n == i)
            })
            .map(|(i, v)| {
                (
                    i,
                    arr(&v["source_files"])
                        .iter()
                        .filter_map(|p| p.as_str().map(str::to_owned))
                        .collect(),
                )
            })
            .collect();
        if jobs.is_empty() {
            return;
        }
        if choice.is_none() {
            self.local_batch = -(std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_micros() as i64);
            self.local_results = vec![Value::Null; works.len()];
        }
        let batch = self.local_batch;
        let backend = self.backend.clone();
        self.busy = true;
        cx.spawn(async move |this, cx| {
            for (i, files) in jobs {
                let result = backend
                    .scrape(
                        batch,
                        i as i64 + 1,
                        files,
                        choice.as_ref().map(|(_, v)| v.clone()),
                    )
                    .await
                    .unwrap_or_else(|e| json!({"stage":"failed","message":e}));
                if this
                    .update(cx, |s, cx| {
                        s.local_results[i] = result;
                        cx.notify()
                    })
                    .is_err()
                {
                    return;
                }
            }
            this.update(cx, |s, cx| {
                s.busy = false;
                cx.notify()
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn folders(&mut self, cx: &mut Context<Self>) -> Div {
        let mut out = column().child(heading("文件夹刮削")).child(self.action(
            "choose-folder",
            "选择媒体文件夹",
            cx,
            |s, _, cx| s.choose_folder(cx),
        ));
        #[cfg(not(target_family = "wasm"))]
        {
            out = out.child(self.browse_local(cx));
        }
        #[cfg(target_family = "wasm")]
        {
            let path = format!("/api/media-folders?path={}", segment(&self.mount));
            if let Some(children) = self.fetch(&path, cx) {
                let mut mounts = row().child("服务器挂载目录").child(self.mount.clone());
                if !self.mount.is_empty() {
                    mounts =
                        mounts.child(self.action("parent-folder", "上一级", cx, |s, _, _| {
                            s.mount = s
                                .mount
                                .rsplit_once('/')
                                .map(|(p, _)| p.to_string())
                                .unwrap_or_default();
                        }))
                }
                for v in arr(&children) {
                    if let Some(name) = v.as_str() {
                        let target = if self.mount.is_empty() {
                            name.into()
                        } else {
                            format!("{}/{name}", self.mount)
                        };
                        mounts = mounts.child(self.action(
                            format!("dir-{target}"),
                            name.to_string(),
                            cx,
                            move |s, _, _| s.mount = target.clone(),
                        ));
                    }
                }
                mounts = mounts.child(self.action(
                    "preview-dir",
                    "预览当前目录",
                    cx,
                    |s, _, cx| {
                        let b = s.backend.clone();
                        let path = s.mount.clone();
                        s.execute(
                            async move {
                                b.request("/api/media-folders".into(), Some(json!(path)))
                                    .await
                            },
                            Box::new(|s, v, _| s.install_folder(v)),
                            cx,
                        )
                    },
                ));
                out = out.child(mounts);
            }
        }
        let has_queue = self.queue_ready(cx);
        if has_queue {
            self.fetch("/api/settings/ai", cx);
        }
        if self.selection.is_null() {
            return if has_queue {
                out.child(self.manual_entry(cx))
            } else {
                out
            };
        }
        let preview = &self.selection["preview"];
        let works = arr(&preview["works"]);
        out = out.child(label(&self.selection, "folder")).child(format!(
            "识别到 {} 部作品，关联 {} 个文件，跳过 {} 个文件",
            works.len(),
            preview["files"],
            preview["skipped"]
        ));
        let selected_count = self.folder_selection.iter().filter(|&&v| v).count();
        let mut actions = row().child(format!("已选 {selected_count} 部作品"));
        #[cfg(not(target_family = "wasm"))]
        if selected_count > 0 {
            actions = actions.child(self.action("local", "在本机刮削", cx, |s, _, cx| {
                s.run_local(None, cx)
            }));
        }
        if has_queue && selected_count > 0 {
            let paths: Vec<_> = works
                .iter()
                .zip(&self.folder_selection)
                .filter(|(_, selected)| **selected)
                .flat_map(|(work, _)| arr(&work["source_files"]))
                .collect();
            actions = actions.child(self.submit(
                "queue-folder",
                "提交后台刮削",
                "/api/folder-batches".into(),
                json!(paths),
                cx,
            ));
        }
        out = out.child(actions).child(self.list_pages(works.len(), cx));
        for (i, work) in works.iter().enumerate().skip(self.offset).take(36) {
            let mut card = column()
                .gap_1()
                .p_2()
                .rounded_md()
                .bg(rgb(0xffffff))
                .child(label(work, "query"))
                .child(self.action(
                    format!("toggle-work-{i}"),
                    if self.folder_selection[i] {
                        "取消选择"
                    } else {
                        "选择作品"
                    },
                    cx,
                    move |s, _, _| {
                        if !s.busy {
                            s.folder_selection[i] = !s.folder_selection[i];
                        }
                    },
                ))
                .child(hint(format!("{} 个媒体文件", work["file_count"])));
            if let Some(result) = self.local_results.get(i).filter(|v| !v.is_null()) {
                card = card.child(format!(
                    "{}  {}",
                    label(result, "stage"),
                    label(result, "message")
                ));
                if let Some(dir) = result["output"]["directory"].as_str() {
                    card = card.child(dir.to_owned())
                }
                let value = result["result"].clone();
                if !value.is_null() {
                    card = card.child(self.action(
                        format!("result-{i}"),
                        "查看资料",
                        cx,
                        move |s, _, _| s.detail = Some(value.clone()),
                    ))
                }
                #[cfg(not(target_family = "wasm"))]
                for (j, c) in arr(&result["candidates"]).iter().enumerate() {
                    let candidate = json!({"id":c["id"],"provider":c["provider"]});
                    card = card.child(self.action(
                        format!("candidate-{i}-{j}"),
                        format!("选择 {}", label(c, "title")),
                        cx,
                        move |s, _, cx| s.run_local(Some((i, candidate.clone())), cx),
                    ));
                }
            }
            out = out.child(card);
        }
        if has_queue {
            out = out.child(self.manual_entry(cx));
        }
        out
    }
}

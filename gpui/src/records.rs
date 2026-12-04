use super::*;

pub(super) fn document(v: &Value) -> Div {
    fn append(lines: &mut Vec<String>, key: &str, v: &Value) {
        match v {
            Value::Null => {}
            Value::Array(values) => {
                for val in values {
                    append(lines, key, val)
                }
            }
            Value::Object(fields) => {
                for (k, val) in fields {
                    append(lines, k, val)
                }
            }
            Value::String(text) if !text.is_empty() => lines.push(if key.is_empty() {
                text.clone()
            } else {
                format!("{key} · {text}")
            }),
            Value::String(_) => {}
            other => lines.push(format!("{key} · {other}")),
        }
    }
    let mut lines = Vec::new();
    append(&mut lines, "", v);
    column().gap_1().children(lines.into_iter().map(hint))
}
impl Workspace {
    fn writeback(&self, batch: i64, row: Option<i64>, cx: &Context<Self>) -> Button {
        let title = if row.is_some() {
            "预览此条目写回"
        } else {
            "预览批次写回"
        };
        self.action(
            format!("writeback-{batch}-{row:?}"),
            title,
            cx,
            move |s, _, cx| {
                let backend = s.backend.clone();
                let path = format!("/api/batches/{batch}/writeback");
                let preview = row.map_or_else(|| path.clone(), |id| format!("{path}?row={id}"));
                s.execute(
                    async move { backend.request(preview, None).await },
                    Box::new(move |s, value, _| {
                        s.confirm = None;
                        if let Some(token) = value["token"]
                            .as_str()
                            .filter(|_| value["writable"].as_u64().unwrap_or(0) > 0)
                        {
                            s.confirm = Some(PendingAction {
                                label: "写回预览中的文件".into(),
                                path,
                                body: json!({"token":token,"row":row}),
                            });
                        }
                        s.detail = Some(value);
                    }),
                    cx,
                );
            },
        )
    }

    pub(super) fn records(&mut self, cx: &mut Context<Self>) -> Div {
        let (title, mut path) = match self.page {
            Page::Tasks => ("后台任务", "/api/batches".to_string()),
            Page::Batch(n) => ("批次详情", format!("/api/batches/{n}/state")),
            _ => ("采集历史", "/api/history".to_string()),
        };
        let mut out = column().child(heading(title));
        let history = self.page == Page::History;
        if history || self.page == Page::Tasks {
            let cursors = if history {
                self.history_before.clone()
            } else {
                self.batch_before.clone()
            };
            let mut args = Vec::new();
            if let Some(id) = cursors.last() {
                args.push(format!("before={id}"));
            }
            if history && !self.history_kind.is_empty() {
                args.push(format!("kind={}", self.history_kind));
            }
            if history && !self.history_language.is_empty() {
                args.push(format!("language={}", segment(&self.history_language)));
            }
            if !args.is_empty() {
                path.push('?');
                path.push_str(&args.join("&"));
            }
            if history {
                let mut filters = row();
                for (kind, title) in [
                    ("", "全部类型"),
                    ("movie", "电影"),
                    ("series", "剧集"),
                    ("av", "番号"),
                ] {
                    filters = filters.child(self.action(
                        format!("filter-{kind}"),
                        title,
                        cx,
                        move |s, _, _| {
                            s.history_kind = kind.into();
                            s.history_before.clear();
                            s.offset = 0;
                        },
                    ));
                }
                if let Some(langs) = self.fetch("/api/history/languages", cx) {
                    filters = filters.child(self.action(
                        "all-languages",
                        "全部语言",
                        cx,
                        |s, _, _| {
                            s.history_language.clear();
                            s.history_before.clear();
                            s.offset = 0;
                        },
                    ));
                    for lang in arr(&langs).iter().filter_map(Value::as_str) {
                        let code = lang.to_owned();
                        filters = filters.child(self.action(
                            format!("language-{lang}"),
                            code.clone(),
                            cx,
                            move |s, _, _| {
                                s.history_language = code.clone();
                                s.history_before.clear();
                                s.offset = 0;
                            },
                        ));
                    }
                }
                out = out.child(filters.child(self.submit(
                    "clear-history",
                    "清空采集历史",
                    "/api/history/clear".into(),
                    Value::Null,
                    cx,
                )));
            }
            if !cursors.is_empty() {
                out = out.child(self.action("newer", "更新的记录", cx, move |s, _, _| {
                    if history {
                        s.history_before.pop();
                    } else {
                        s.batch_before.pop();
                    }
                    s.offset = 0;
                }));
            }
        }
        let Some(data) = self.fetch(&path, cx) else {
            return out.child(self.message(&path));
        };
        let rows = if let Page::Batch(n) = self.page {
            let mut controls = row();
            for (code, title) in [
                ("pause", "暂停"),
                ("resume", "恢复"),
                ("retry_failed", "重试失败条目"),
                ("cancel", "取消批次"),
            ] {
                controls = controls.child(self.submit(
                    code,
                    title,
                    format!("/api/batches/{n}/control"),
                    json!(code),
                    cx,
                ));
            }
            controls = controls.child(self.writeback(n, None, cx));
            out = out.child(controls);
            arr(&data["rows"])
        } else {
            arr(&data)
        };
        if rows.is_empty() {
            return out.child("暂无记录");
        }
        out = out.child(self.list_pages(rows.len(), cx));
        if !matches!(self.page, Page::Batch(_)) && rows.len() == 50 {
            if let Some(before) = rows.last().and_then(|v| v["id"].as_i64()) {
                out = out.child(self.action("older", "更早的记录", cx, move |s, _, _| {
                    if history {
                        s.history_before.push(before)
                    } else {
                        s.batch_before.push(before)
                    }
                    s.offset = 0;
                }));
            }
        }
        for v in rows.iter().skip(self.offset).take(36) {
            let id = v["id"].as_i64().unwrap_or_default();
            match self.page {
                Page::Tasks => {
                    let title = format!(
                        "批次 #{id} · {} · {} / {}",
                        label(v, "folder_name"),
                        v["finished"],
                        v["total"]
                    );
                    out = out.child(self.action(
                        format!("batch-{id}"),
                        title,
                        cx,
                        move |s, _, _| s.go(Page::Batch(id)),
                    ));
                }
                Page::Batch(batch) => {
                    let prefix = format!("/api/batches/{batch}/rows/{id}");
                    let mut line = row().child(label(v, "query")).child(label(v, "stage"));
                    if v["has_result"] == true {
                        line = line.child(self.show_data(
                            format!("result-{id}"),
                            "查看结果".into(),
                            format!("{prefix}/result"),
                            cx,
                        ))
                    }
                    if v["has_result"] == true && v["file_count"].as_i64().unwrap_or(0) > 0 {
                        line = line.child(self.writeback(batch, Some(id), cx));
                    }
                    if v["file_count"].as_i64().unwrap_or(0) > 0 {
                        line = line.child(self.show_data(
                            format!("files-{id}"),
                            "关联文件".into(),
                            format!("{prefix}/files"),
                            cx,
                        ))
                    }
                    if v["stage"] == "failed" {
                        line = line.child(self.submit(
                            format!("retry-{id}"),
                            "重试",
                            format!("{prefix}/retry"),
                            json!({}),
                            cx,
                        ))
                    }
                    for (i, c) in arr(&v["candidates"]).iter().enumerate() {
                        line = line.child(self.submit(
                            format!("choice-{id}-{i}"),
                            &format!("选择 {}", label(c, "title")),
                            format!("{prefix}/candidate"),
                            json!({"id":c["id"],"provider":c["provider"]}),
                            cx,
                        ))
                    }
                    if let Some(kind) = v["kind"]
                        .as_str()
                        .filter(|k| *k == "movie" || *k == "series")
                    {
                        let kind = kind.to_string();
                        let query = label(v, "query");
                        line = line.child(self.action(
                            format!("edit-match-{id}"),
                            "修正匹配",
                            cx,
                            move |s, w, cx| {
                                s.edit_match(batch, id, kind.clone(), query.clone(), w, cx)
                            },
                        ));
                    }
                    if let Some(message) = v["message"].as_str() {
                        line = line.child(hint(message.to_string()));
                    }
                    out = out.child(line);
                }
                _ => {
                    out = out.child(self.show_data(
                        format!("history-{id}"),
                        format!("{}  {}", label(v, "title"), label(v, "collected_at")),
                        format!("/api/history/{id}"),
                        cx,
                    ));
                }
            }
        }
        out
    }
}

impl Workspace {
    pub(super) fn export(&mut self, cx: &mut Context<Self>) {
        let Some(data) = self.detail.as_ref() else {
            return;
        };
        let data = data.get("record").unwrap_or(data);
        let Ok(text) = serde_json::to_string_pretty(data) else {
            return;
        };
        #[cfg(target_family = "wasm")]
        {
            super::web::download_json(&text);
            let _ = cx;
        }
        #[cfg(not(target_family = "wasm"))]
        {
            let directory = directories::UserDirs::new()
                .and_then(|d| d.download_dir().map(std::path::Path::to_owned))
                .unwrap_or_default();
            let picked = cx.prompt_for_new_path(&directory, Some("metadata.json"));
            self.execute(
                async move {
                    let Some(path) = picked
                        .await
                        .map_err(|e| e.to_string())?
                        .map_err(|e| e.to_string())?
                    else {
                        return Ok(Value::Null);
                    };
                    std::fs::write(&path, text).map_err(|e| e.to_string())?;
                    Ok(json!(path))
                },
                Box::new(|s, v, _| {
                    if let Some(path) = v.as_str() {
                        s.notice = format!("已导出到 {path}")
                    }
                }),
                cx,
            );
        }
    }
}

impl Workspace {
    pub(super) fn result_view(&self, data: &Value, cx: &Context<Self>) -> Div {
        let Some(record) = data.get("record") else {
            return document(data);
        };
        let langs = arr(&record["metadata_languages"]);
        let lang = if langs.contains(&json!(self.detail_language)) {
            self.detail_language.as_str()
        } else {
            langs.first().and_then(Value::as_str).unwrap_or("")
        };
        let variant = &record["localized_metadata"][lang];
        let mut fields = record["fields"].clone();
        for key in ["title", "description", "tagline"] {
            if let Some(value) = variant[key].as_str() {
                fields[key] = json!(value);
            }
        }
        let mut tabs = row();
        for code in langs.iter().filter_map(Value::as_str) {
            let code = code.to_owned();
            tabs = tabs.child(self.action(
                format!("detail-language-{code}"),
                code.clone(),
                cx,
                move |s, _, _| s.detail_language = code.clone(),
            ));
        }
        let mut out = column().child(heading(label(&fields, "title"))).child(tabs);
        if let Some(text) = fields["description"].as_str() {
            out = out.child(text.to_string());
        }
        if let Some(map) = fields.as_object() {
            for (key, v) in map {
                if !matches!(key.as_str(), "title" | "description") && !v.is_null() {
                    out = out.child(hint(key.clone())).child(document(v));
                }
            }
        }
        if let Some(episodes) = record["episodes"].as_array() {
            for (i, e) in episodes.iter().enumerate() {
                let mut e = e.clone();
                for key in ["title", "overview"] {
                    if let Some(t) = variant[format!("episodes/{i}/{key}")].as_str() {
                        e[key] = json!(t);
                    }
                }
                out = out.child(document(&e));
            }
        }
        if !record["sources"].is_null() {
            out = out
                .child(heading("资料来源"))
                .child(document(&record["sources"]));
        }
        out
    }
}

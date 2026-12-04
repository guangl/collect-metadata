use super::*;
const CATALOG: &str = "/api/emby/catalog";
const PAGE: usize = 36;
impl Workspace {
    fn art(
        &mut self,
        id: &str,
        kind: &str,
        tag: &str,
        cx: &mut Context<Self>,
    ) -> Option<Arc<Image>> {
        if tag.is_empty() {
            return None;
        }
        let key = format!("/api/emby/images/{}/{kind}?v={}", segment(id), segment(tag));
        self.cached_image(key.clone(), key, cx)
    }

    pub(super) fn cached_image(
        &mut self,
        key: String,
        path: String,
        cx: &mut Context<Self>,
    ) -> Option<Arc<Image>> {
        if let Some(image) = self.posters.get(&key) {
            return image.clone();
        }
        if self.posters.len() > 256 {
            self.posters.retain(|_, v| v.is_none());
        }
        self.posters.insert(key.clone(), None);
        let backend = self.backend.clone();
        let slots = self.image_slots.clone();
        cx.spawn(async move |this, cx| {
            let _slot = slots.acquire().await;
            if let Ok(bytes) = backend.bytes(path, None).await {
                let format = if bytes.starts_with(b"\x89PNG") {
                    ImageFormat::Png
                } else if bytes.starts_with(b"RIFF") {
                    ImageFormat::Webp
                } else {
                    ImageFormat::Jpeg
                };
                let image = Arc::new(Image::from_bytes(format, bytes));
                this.update(cx, |s, cx| {
                    s.posters.insert(key, Some(image));
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
        None
    }
    pub(super) fn catalog(&mut self, w: &Window, cx: &mut Context<Self>) -> Div {
        let mut out = column();
        let Some(all) = self.fetch(CATALOG, cx) else {
            return out
                .child(heading("Emby 媒体库"))
                .child(self.message(CATALOG));
        };
        let libraries = arr(&all);
        if libraries.is_empty() {
            return out
                .child(heading("Emby 媒体库"))
                .child("尚无可读取的媒体库")
                .child(self.action("setup", "配置 Emby", cx, |s, _, _| {
                    s.setting = "emby".into();
                    s.fields.clear();
                    s.draft = Value::Null;
                    s.go(Page::Settings);
                }));
        }
        let count = libraries
            .iter()
            .flat_map(|l| arr(&l["works"]))
            .filter_map(|v| v["id"].as_str())
            .collect::<HashSet<_>>()
            .len();
        out = out.child(
            column()
                .gap_1()
                .px_4()
                .py_3()
                .rounded_lg()
                .bg(rgb(0x294337))
                .text_color(rgb(0xf1f5ec))
                .child(heading("Emby 媒体库"))
                .child(hint(format!(
                    "{} 个媒体库 · {count} 部作品",
                    libraries.len()
                ))),
        );
        self.library = self.library.min(libraries.len() - 1);
        let mut tabs = row();
        for (i, l) in libraries.iter().enumerate() {
            let title = format!("{} · {}", label(l, "name"), arr(&l["works"]).len());
            tabs = tabs.child(self.action(format!("lib-{i}"), title, cx, move |s, _, _| {
                s.select_library(i);
            }));
        }
        let lib = &libraries[self.library];
        let lid = label(lib, "id");
        let missing_path = format!(
            "/api/emby/libraries/{}/missing-episode-overviews",
            segment(&lid)
        );
        let missing = if self.missing {
            self.fetch(&missing_path, cx)
        } else {
            None
        };
        let queue = self.queue_ready(cx);
        let ai = self
            .fetch("/api/settings/ai", cx)
            .is_some_and(|v| *v == true);
        let mut tools = row()
            .child(div().w(px(216.)).child(Input::new(&self.query)))
            .child(self.action(
                "missing",
                if self.missing {
                    "显示全部作品"
                } else {
                    "缺分集简介"
                },
                cx,
                |s, _, _| {
                    s.missing = !s.missing;
                    s.offset = 0;
                },
            ));
        let (lib_route, lib_body) = if queue {
            ("/api/emby/import", json!(lid))
        } else {
            ("/api/emby/refresh", json!({"type":"library","id":lid}))
        };
        tools = tools
            .child(self.submit("lib-run", "刮削当前媒体库", lib_route.into(), lib_body, cx))
            .child(self.action(
                "quality",
                ["完整性：全部", "缺海报", "缺作品简介", "缺海报或简介"][self.quality as usize],
                cx,
                |s, _, _| {
                    s.quality = (s.quality + 1) % 4;
                    s.offset = 0;
                },
            ))
            .child(self.action(
                "selection-mode",
                if self.selection_mode {
                    "退出多选"
                } else {
                    "多选作品"
                },
                cx,
                |s, _, _| {
                    s.selection_mode = !s.selection_mode;
                    s.selected.clear();
                },
            ));
        if queue {
            tools = tools
                .child(self.submit(
                    "unfinished",
                    "刮削未完成作品",
                    "/api/emby/import-unfinished".into(),
                    Value::Null,
                    cx,
                ))
                .child(self.submit(
                    "all-libraries",
                    "刮削全部媒体库",
                    "/api/emby/import-all".into(),
                    Value::Null,
                    cx,
                ));
        }
        if !self.selected.is_empty() {
            let items: Vec<_> = arr(&lib["works"])
                .iter()
                .filter(|v| self.selected.contains(&label(v, "id")))
                .map(|v| json!({"id":v["id"],"scope":v["kind"]}))
                .collect();
            if queue && ai {
                tools = tools.child(self.submit(
                    "ai-selected",
                    "AI 刮削所选",
                    "/api/emby/import-selection".into(),
                    json!({"items":items,"use_ai":true}),
                    cx,
                ));
            }
            let (route, body) = if queue {
                (
                    "/api/emby/import-selection",
                    json!({"items":items,"use_ai":false}),
                )
            } else {
                ("emby:refresh-selection", json!(items))
            };
            tools = tools
                .child(self.submit(
                    "selected-run",
                    &format!("刮削所选 {} 部", items.len()),
                    route.into(),
                    body,
                    cx,
                ))
                .child(self.action("clear-selection", "清除选择", cx, |s, _, _| {
                    s.selected.clear()
                }));
        }
        out = out
            .when(w.viewport_size().width < px(900.), |d| d.child(tabs))
            .child(tools);
        if self.missing && missing.is_none() {
            return out.child(self.message(&missing_path));
        }
        let matches: Vec<_> = arr(&lib["works"])
            .iter()
            .filter(|v| {
                (self.search.is_empty()
                    || ["title", "original_title", "year"]
                        .iter()
                        .any(|key| v[key].to_string().to_lowercase().contains(&self.search)))
                    && match self.quality {
                        1 => v["poster"].is_null(),
                        2 => label(v, "overview").trim().is_empty(),
                        3 => v["poster"].is_null() || label(v, "overview").trim().is_empty(),
                        _ => true,
                    }
                    && missing
                        .as_ref()
                        .is_none_or(|m| !arr(&m[label(v, "id")]).is_empty())
            })
            .collect();
        self.offset = self
            .offset
            .min(matches.len().saturating_sub(1) / PAGE * PAGE);
        let mut pager = row().child(format!("{} · {} 部作品", label(lib, "name"), matches.len()));
        if self.offset > 0 {
            pager = pager.child(self.action("prev", "上一页", cx, |s, _, _| {
                s.offset = s.offset.saturating_sub(PAGE)
            }))
        }
        if matches.len() > self.offset + PAGE {
            pager = pager.child(self.action("next", "下一页", cx, |s, _, _| s.offset += PAGE))
        }
        if matches.len() > PAGE {
            pager = pager.child(format!(
                "第 {} / {} 页",
                self.offset / PAGE + 1,
                matches.len().div_ceil(PAGE)
            ))
        }
        let width = f32::from(w.viewport_size().width);
        let rem = f32::from(w.rem_size());
        let usable = (width - if width >= 900. { 13.0 * rem } else { 2.0 * rem }).max(160.);
        let cols = ((usable / (f32::from(w.rem_size()) * 8.5)).floor() as usize).clamp(2, 12);
        let mut grid = div().grid().grid_cols(cols as u16).gap_2().w_full();
        for work in matches.iter().skip(self.offset).take(PAGE) {
            let id = label(work, "id");
            let open = id.clone();
            let select = id.clone();
            let title = label(work, "title");
            let mut poster = div()
                .w_full()
                .aspect_ratio(1.0 / 1.42)
                .overflow_hidden()
                .rounded_md()
                .bg(rgb(0xe2e9dc))
                .flex()
                .items_center()
                .justify_center();
            if let Some(image) = self.art(&id, "poster", &label(work, "poster"), cx) {
                poster = poster.child(img(image).size_full().object_fit(ObjectFit::Cover))
            } else {
                poster = poster.child(hint("海报"));
            }
            let selected = self.selected.contains(&id);
            let mut tile = column()
                .gap_1()
                .w_full()
                .child(
                    div()
                        .id(SharedString::from(format!("poster-{id}")))
                        .cursor_pointer()
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.go(Page::Work(open.clone()));
                            cx.notify()
                        }))
                        .child(poster),
                )
                .child(
                    self.action(format!("work-{id}"), title, cx, move |s, _, _| {
                        s.go(Page::Work(id.clone()))
                    })
                    .ghost(),
                );
            if let Some(done) = work["scraped"].as_bool() {
                tile = tile.child(hint(if done { "已刮削" } else { "部分完成" }));
            }
            let missing_count = missing
                .as_ref()
                .map(|m| arr(&m[&select]).len())
                .unwrap_or(0);
            if missing_count > 0 {
                tile = tile.child(hint(format!("缺 {missing_count} 集简介")))
            }
            if self.selection_mode {
                tile = tile.child(self.action(
                    format!("select-{select}"),
                    if selected { "已选择" } else { "选择" },
                    cx,
                    move |s, _, _| {
                        if !s.selected.remove(&select) && s.selected.len() < 500 {
                            s.selected.insert(select.clone());
                        }
                    },
                ));
            }
            grid = grid.child(tile);
        }
        out.child(pager).child(grid)
    }

    pub(super) fn work(&mut self, id: &str, cx: &mut Context<Self>) -> Div {
        let Some(libs) = self.fetch(CATALOG, cx) else {
            return self.message(CATALOG);
        };
        let Some(work) = arr(&libs)
            .iter()
            .flat_map(|l| arr(&l["works"]))
            .find(|v| v["id"] == id)
        else {
            return hint("媒体库中已找不到该作品");
        };
        let item = segment(id);
        let scope = label(work, "kind");
        let mut out = column()
            .child(heading(label(work, "title")))
            .child(hint(format!(
                "{}  ·  {}",
                work["year"],
                if scope == "series" {
                    "剧集"
                } else {
                    "电影"
                }
            )))
            .child(label(work, "overview"));
        if let Some(image) = self.art(id, "poster", &label(work, "poster"), cx) {
            out = row()
                .items_start()
                .child(
                    img(image)
                        .w(px(118.))
                        .h(px(176.))
                        .object_fit(ObjectFit::Cover),
                )
                .child(div().flex_1().min_w_0().child(out));
            out = column().child(out);
        }
        let target = json!({"type":"item","id":id,"scope":scope});
        out = out.child(
            row()
                .when(self.queue_ready(cx), |d| {
                    d.child(self.submit(
                        "queue",
                        "提交后台采集",
                        format!("/api/emby/items/{item}/scrape"),
                        json!(scope),
                        cx,
                    ))
                })
                .child(self.submit(
                    "refresh-item",
                    "由 Emby 刷新",
                    "/api/emby/refresh".into(),
                    target.clone(),
                    cx,
                ))
                .child(self.submit(
                    "overwrite",
                    "覆盖已有元数据",
                    "/api/emby/overwrite".into(),
                    json!({"target":target,"replace_images":false}),
                    cx,
                ))
                .child(self.submit(
                    "overwrite-images",
                    "覆盖元数据和图片",
                    "/api/emby/overwrite".into(),
                    json!({"target":target,"replace_images":true}),
                    cx,
                )),
        );
        let credits = format!("/api/emby/credits/{item}");
        let sources = format!("/api/emby/items/{item}/sources");
        let mut sections = row();
        for (key, title) in [
            ("series", "季与分集"),
            ("credits", "演职员"),
            ("sources", "资料来源"),
        ] {
            if key == "series" && scope != "series" {
                continue;
            }
            sections = sections.child(self.action(key, title, cx, move |s, _, _| {
                s.last_tab = key.into();
                s.offset = 0
            }));
        }
        out = out.child(sections);
        let path = match self.last_tab.as_str() {
            "credits" => credits,
            "sources" => sources,
            _ if scope == "series" => format!("/api/emby/series/{item}"),
            _ => credits,
        };
        let Some(data) = self.fetch(&path, cx) else {
            return out.child(self.message(&path));
        };
        if let Some(seasons) = data["seasons"].as_array() {
            let missing_path = format!(
                "/api/emby/libraries/{}/missing-episode-overviews",
                segment(&label(
                    &arr(&libs)[self.library.min(arr(&libs).len() - 1)],
                    "id"
                ))
            );
            let missing = self
                .known
                .get(&missing_path)
                .and_then(|m| m.get(id))
                .map(|v| arr(v).to_vec());
            if seasons.len() > 1 {
                let mut choices =
                    row().child(self.action("all-seasons", "全部季", cx, |s, _, _| {
                        s.season = None;
                        s.offset = 0;
                    }));
                for (i, season) in seasons.iter().enumerate() {
                    let title = season["title"]
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("第 {} 季", season["number"]));
                    choices = choices.child(self.action(
                        format!("season-{i}"),
                        title,
                        cx,
                        move |s, _, _| {
                            s.season = Some(i);
                            s.offset = 0;
                        },
                    ));
                }
                out = out.child(choices);
            }
            let list: Vec<_> = seasons
                .iter()
                .enumerate()
                .filter_map(|(i, season)| self.season.is_none_or(|j| j == i).then_some(season))
                .flat_map(|s| arr(&s["episodes"]).iter().map(move |e| (s, e)))
                .filter(|(_, e)| {
                    !self.missing || missing.as_ref().is_none_or(|ids| ids.contains(&e["id"]))
                })
                .collect();
            out = out.child(self.list_pages(list.len(), cx));
            for (s, e) in list.into_iter().skip(self.offset).take(PAGE) {
                let path = format!("/api/emby/episodes/{}/overview", segment(&label(e, "id")));
                let name = format!(
                    "{} · E{}  {}",
                    label(s, "title"),
                    e["number"],
                    label(e, "title")
                );
                let eid = label(e, "id");
                let action = if self.queue_ready(cx) {
                    self.submit(
                        format!("scrape-{eid}"),
                        "刮削分集",
                        format!("/api/emby/items/{}/scrape", segment(&eid)),
                        json!("episode"),
                        cx,
                    )
                } else {
                    self.submit(
                        format!("scrape-{eid}"),
                        "刮削分集",
                        "/api/emby/refresh".into(),
                        json!({"type":"item","id":eid,"scope":"episode"}),
                        cx,
                    )
                };
                let mut episode = row().child(self.show_data(eid, name, path, cx));
                if e["scraped"] == true {
                    episode = episode.child(hint("已刮削"));
                } else {
                    episode = episode.child(action);
                }
                out = out.child(episode);
            }
        } else if path.ends_with("/sources") {
            for (i, source) in arr(&data).iter().enumerate() {
                let url = label(source, "url");
                if url.starts_with("https://") || url.starts_with("http://") {
                    out = out.child(self.action(
                        format!("source-{i}"),
                        format!("打开 {}", label(source, "provider")),
                        cx,
                        move |_, _, cx| cx.open_url(&url),
                    ));
                }
            }
        } else {
            let mut people = row().items_start();
            for person in arr(&data).iter().skip(self.offset).take(PAGE) {
                let mut card = column().w(px(110.)).gap_1();
                if let Some(image) = self.art(
                    &label(person, "id"),
                    "portrait",
                    &label(person, "portrait"),
                    cx,
                ) {
                    card = card.child(
                        img(image)
                            .w(px(90.))
                            .h(px(112.))
                            .object_fit(ObjectFit::Cover),
                    );
                }
                card = card
                    .child(label(person, "name"))
                    .child(hint(label(person, "detail")));
                people = people.child(card);
            }
            out = out
                .child(self.list_pages(arr(&data).len(), cx))
                .child(people);
        }
        out
    }
    pub(super) fn list_pages(&self, count: usize, cx: &Context<Self>) -> Div {
        row()
            .child(format!("共 {count} 项"))
            .when(self.offset > 0, |d| {
                d.child(self.action("prev-page", "上一页", cx, |s, _, _| {
                    s.offset = s.offset.saturating_sub(PAGE)
                }))
            })
            .when(self.offset + PAGE < count, |d| {
                d.child(self.action("next-page", "下一页", cx, |s, _, _| s.offset += PAGE))
            })
    }
    pub(super) fn show_data(
        &self,
        id: String,
        name: String,
        path: String,
        cx: &Context<Self>,
    ) -> Button {
        self.action(id, name, cx, move |s, _, cx| {
            let backend = s.backend.clone();
            let path = path.clone();
            s.execute(
                async move { backend.request(path, None).await },
                Box::new(|s, v, _| s.detail = Some(v)),
                cx,
            );
        })
    }
}

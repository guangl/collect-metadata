use super::*;
use gpui_kit::component::Selectable;

impl Workspace {
    fn field(
        &mut self,
        key: &str,
        title: &str,
        value: &str,
        private: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let input = self.fields.entry(key.into()).or_insert_with(|| {
            cx.new(|cx| {
                InputState::new(w, cx)
                    .default_value(value.to_owned())
                    .masked(private)
            })
        });
        column()
            .gap_1()
            .child(title.to_string())
            .child(Input::new(input))
    }
    fn field_value(&self, key: &str, cx: &App) -> String {
        self.fields
            .get(key)
            .map(|v| v.read(cx).value().to_string())
            .unwrap_or_default()
    }
    fn settings_body(&self, cx: &App) -> Value {
        match self.setting.as_str() {
            "postgres" => json!(self.field_value("database-url", cx)),
            "emby" => {
                json!({"enabled":self.draft["enabled"],"server":self.field_value("server",cx),"api_key":self.field_value("api_key",cx)})
            }
            "languages" => json!(
                self.field_value("languages", cx)
                    .split([',', '，'])
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
            ),
            "output" => {
                let mut v = self.draft.clone();
                for key in [
                    "directory",
                    "filename_prefix",
                    "directory_template",
                    "episode_template",
                ] {
                    v[key] = json!(self.field_value(key, cx));
                }
                if let Some(paths) = v["emby_paths"].as_array_mut() {
                    for (i, path) in paths.iter_mut().enumerate() {
                        for key in ["server", "local"] {
                            if let Some(f) = self.fields.get(&format!("mapping-{i}-{key}")) {
                                path[key] = json!(f.read(cx).value().to_string());
                            }
                        }
                    }
                }
                v
            }
            _ => json!({"credential":self.field_value("credential",cx)}),
        }
    }
    pub(super) fn settings(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let mut tabs = row();
        for (key, title) in [
            ("emby", "Emby Server"),
            ("output", "输出与命名"),
            ("tmdb", "TMDB"),
            ("bangumi", "Bangumi"),
            ("languages", "元数据语言"),
            ("postgres", "PostgreSQL"),
            ("ai", "AI"),
            ("appearance", "外观"),
        ] {
            tabs = tabs.child(self.action(key, title, cx, move |s, _, _| {
                s.setting = key.into();
                s.fields.clear();
                s.draft = Value::Null;
            }));
        }
        let mut out = column().child(heading("设置")).child(tabs);
        if self.setting == "appearance" {
            let modes = ["跟随系统", "浅色", "深色"];
            let mut choices = row();
            for (i, title) in modes.into_iter().enumerate() {
                choices = choices.child(
                    self.action(title, title, cx, move |s, _, _| {
                        s.theme_mode = i as u8;
                        s.backend.theme(Some(s.theme_mode));
                    })
                    .selected(self.theme_mode == i as u8),
                );
            }
            return out.child(heading("外观")).child(choices);
        }
        let path = format!("/api/settings/{}", self.setting);
        let Some(v) = self.fetch(&path, cx) else {
            return out.child(self.message(&path));
        };
        if self.draft.is_null() {
            self.draft = if self.setting == "output" {
                v["options"].clone()
            } else {
                (*v).clone()
            }
        }
        match self.setting.as_str() {
            "emby" => {
                let server = label(&v, "server");
                out = out
                    .child(self.flag("enabled", "连接 Emby", cx))
                    .child(self.field("server", "服务器地址", &server, false, w, cx))
                    .child(self.field(
                        "api_key",
                        "API 密钥（留空保留已保存的密钥）",
                        "",
                        true,
                        w,
                        cx,
                    ));
            }
            "tmdb" | "bangumi" => {
                out = out
                    .child(hint(if v["configured"] == true {
                        "凭证已配置"
                    } else {
                        "尚未配置凭证"
                    }))
                    .child(self.field("credential", "访问令牌", "", true, w, cx));
            }
            "output" => {
                for (key, title) in [
                    ("enabled", "写出到输出目录"),
                    ("metadata", "元数据 JSON"),
                    ("emby_nfo", "Emby NFO"),
                    ("poster", "海报"),
                    ("backdrop", "背景图"),
                    ("synopsis", "简介"),
                    ("credits", "演职员"),
                    ("ratings", "评分"),
                    ("episodes", "分集"),
                    ("stills", "剧照"),
                    ("trailers", "预告片"),
                    ("extras", "花絮"),
                    ("theme_videos", "主题视频"),
                    ("theme_music", "主题音乐"),
                    ("raw", "原始数据"),
                ] {
                    out = out.child(self.flag(key, title, cx));
                }
                for (key, title) in [
                    ("directory", "输出目录"),
                    ("directory_template", "作品目录名"),
                    ("filename_prefix", "文件名前缀"),
                    (
                        "episode_template",
                        "单集前缀 · 例如 ${title} S${seasonFormat}E${episodeFormat}",
                    ),
                ] {
                    let text = label(&self.draft, key);
                    out = out.child(self.field(key, title, &text, false, w, cx));
                }
                #[cfg(not(target_family = "wasm"))]
                {
                    out = out.child(self.action(
                        "pick-output",
                        "选择输出目录",
                        cx,
                        |_, w, cx| {
                            let chosen = cx.prompt_for_paths(PathPromptOptions {
                                files: false,
                                directories: true,
                                multiple: false,
                                prompt: Some("选择输出目录".into()),
                            });
                            cx.spawn_in(w, async move |this, cx| {
                                if let Ok(Ok(Some(paths))) = chosen.await
                                    && let Some(path) = paths.first()
                                {
                                    let _ = cx.update(|w, cx| {
                                        this.update(cx, |s, cx| {
                                            if s.setting == "output"
                                                && let Some(f) = s.fields.get("directory")
                                            {
                                                f.update(cx, |input, cx| {
                                                    input.set_value(
                                                        path.display().to_string(),
                                                        w,
                                                        cx,
                                                    )
                                                });
                                            }
                                        })
                                    });
                                }
                            })
                            .detach();
                        },
                    ));
                }
                let mut roles = row().child("写出演职员头像");
                for (role, title) in [
                    ("actor", "演员"),
                    ("voice", "配音"),
                    ("director", "导演"),
                    ("writer", "编剧"),
                    ("crew", "其他职员"),
                ] {
                    let enabled = arr(&self.draft["portraits"]).contains(&json!(role));
                    roles = roles.child(self.action(
                        format!("portrait-{role}"),
                        format!("{} {title}", if enabled { "✓" } else { "○" }),
                        cx,
                        move |s, _, _| {
                            let mut values = arr(&s.draft["portraits"]).to_vec();
                            if enabled {
                                values.retain(|v| v != role)
                            } else {
                                values.push(json!(role))
                            }
                            s.draft["portraits"] = json!(values);
                        },
                    ));
                }
                out = out.child(roles);
                for (i, mapping) in arr(&self.draft["emby_paths"]).to_vec().iter().enumerate() {
                    for (key, title) in [("server", "Emby 端目录"), ("local", "本地目录")] {
                        out = out.child(self.field(
                            &format!("mapping-{i}-{key}"),
                            title,
                            &label(mapping, key),
                            false,
                            w,
                            cx,
                        ));
                    }
                    out = out.child(self.action(
                        format!("remove-mapping-{i}"),
                        "移除映射",
                        cx,
                        move |s, _, cx| {
                            s.draft = s.settings_body(cx);
                            if let Some(paths) = s.draft["emby_paths"].as_array_mut() {
                                paths.remove(i);
                            }
                            s.fields.retain(|k, _| !k.starts_with("mapping-"));
                        },
                    ));
                }
                if arr(&self.draft["emby_paths"]).len() < 32 {
                    out = out.child(self.action(
                        "add-mapping",
                        "添加路径映射",
                        cx,
                        |s, _, cx| {
                            s.draft = s.settings_body(cx);
                            if let Some(paths) = s.draft["emby_paths"].as_array_mut() {
                                paths.push(json!({"server":"","local":""}));
                            }
                        },
                    ));
                }
            }
            "languages" => {
                let langs = arr(&v["languages"])
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ");
                out = out.child(self.field(
                    "languages",
                    "首选语言（按优先级，用逗号分隔）",
                    &langs,
                    false,
                    w,
                    cx,
                ));
            }
            "postgres" => {
                out = out.child(if *v == "none" {
                    "未配置 PostgreSQL"
                } else {
                    "已连接 PostgreSQL"
                });
                #[cfg(not(target_family = "wasm"))]
                {
                    out = out.child(self.field(
                        "database-url",
                        "PostgreSQL 连接地址",
                        "",
                        true,
                        w,
                        cx,
                    ));
                }
                #[cfg(target_family = "wasm")]
                return out;
            }
            "ai" => {
                return out.child(if *v == true {
                    "AI 已配置"
                } else {
                    "AI 未配置"
                });
            }
            _ => return out,
        }
        let mut actions = row();
        if matches!(self.setting.as_str(), "emby" | "tmdb" | "bangumi") {
            let test = format!("{path}/test");
            actions =
                actions.child(
                    self.action("test-setting", "测试连接", cx, move |s, _, cx| {
                        let body = s.settings_body(cx);
                        s.send("测试连接".into(), test.clone(), body, cx);
                    }),
                );
        }
        out.child(actions.child(self.action(
            "save-setting",
            "保存设置",
            cx,
            move |s, _, cx| {
                s.confirm = Some(PendingAction {
                    label: "保存设置".into(),
                    path: path.clone(),
                    body: s.settings_body(cx),
                });
            },
        )))
    }
    fn flag(&self, key: &'static str, title: &str, cx: &Context<Self>) -> Button {
        self.action(
            key,
            format!(
                "{}  {title}",
                if self.draft[key] == true {
                    "☑"
                } else {
                    "☐"
                }
            ),
            cx,
            move |s, _, _| {
                s.draft[key] = json!(s.draft[key] != true);
            },
        )
    }
}

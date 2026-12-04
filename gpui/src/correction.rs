use super::*;
pub(super) struct Correction {
    pub batch: i64,
    pub row: i64,
    kind: String,
    input: Entity<InputState>,
    candidates: Option<Value>,
}
impl Workspace {
    pub(super) fn edit_match(
        &mut self,
        batch: i64,
        row: i64,
        kind: String,
        query: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| {
            InputState::new(w, cx)
                .default_value(query)
                .placeholder("片名或 TMDB ID")
        });
        self.correction = Some(Correction {
            batch,
            row,
            kind,
            input,
            candidates: None,
        });
    }
    pub(super) fn match_form(&self, cx: &mut Context<Self>) -> Div {
        let Some(form) = &self.correction else {
            return column();
        };
        let path = format!("/api/batches/{}/rows/{}/match", form.batch, form.row);
        let (batch, row_id) = (form.batch, form.row);
        let mut out = column()
            .child(heading("修正作品匹配"))
            .child(Input::new(&form.input));
        let actions = row()
            .child(self.action("close-match", "返回批次", cx, |s, _, _| {
                s.correction = None
            }))
            .child(
                self.action("search-match", "搜索候选作品", cx, move |s, _, cx| {
                    let Some(form) = &s.correction else { return };
                    let query = form.input.read(cx).value().trim().to_string();
                    if query.is_empty() {
                        return;
                    }
                    let b = s.backend.clone();
                    let body = json!({"kind":form.kind,"query":query});
                    s.execute(
                        async move { b.request("/api/search".into(), Some(body)).await },
                        Box::new(move |s, v, _| {
                            if let Some(f) = &mut s.correction
                                && (f.batch, f.row) == (batch, row_id)
                            {
                                f.candidates = Some(v);
                            }
                        }),
                        cx,
                    );
                }),
            );
        let direct = path.clone();
        out = out.child(actions.child(self.action(
            "tmdb-match",
            "按 TMDB ID 重新采集",
            cx,
            move |s, _, cx| {
                let Some(form) = &s.correction else { return };
                let id = form.input.read(cx).value().trim().to_string();
                if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
                    s.notice = "请输入数字形式的 TMDB ID。".into();
                    return;
                }
                s.confirm = Some(PendingAction {
                    label: "重新采集并记住此匹配".into(),
                    path: direct.clone(),
                    body: json!({"provider":"tmdb","id":id}),
                });
            },
        )));
        if let Some(v) = &form.candidates {
            if arr(&v["candidates"]).is_empty() {
                out = out.child("没有找到候选作品");
            }
            for (i, c) in arr(&v["candidates"]).iter().enumerate() {
                let title = format!(
                    "重新匹配 · {} · {}",
                    label(c, "title"),
                    label(c, "provider")
                );
                out = out.child(self.submit(
                    format!("match-{i}"),
                    &title,
                    path.clone(),
                    json!({"provider":c["provider"],"id":c["id"]}),
                    cx,
                ));
            }
        }
        out
    }
}

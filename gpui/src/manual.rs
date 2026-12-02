use super::*;
use gpui_kit::component::input::Textarea;

impl Workspace {
    pub(super) fn manual_entry(&self, cx: &Context<Self>) -> Div {
        let mut actions = row();
        for (kind, title) in [("movie", "电影"), ("series", "剧集"), ("av", "番号")] {
            let name = if self.manual_kind == kind {
                format!("✓ {title}")
            } else {
                title.into()
            };
            actions = actions
                .child(self.action(kind, name, cx, move |s, _, _| s.manual_kind = kind.into()));
        }
        for (ai, title) in [(false, "提交后台采集"), (true, "提交 AI 刮削")] {
            if ai
                && self
                    .known
                    .get("/api/settings/ai")
                    .is_none_or(|v| **v != true)
            {
                continue;
            }
            actions =
                actions.child(
                    self.action(format!("manual-{ai}"), title, cx, move |s, _, cx| {
                        let text = s.manual.read(cx).value();
                        let items: Vec<_> = text
                            .lines()
                            .map(str::trim)
                            .filter(|l| !l.is_empty())
                            .map(|line| {
                                let (kind, name) = line
                                    .split_once([':', '：'])
                                    .and_then(|(p, n)| match p.trim() {
                                        "电影" => Some(("movie", n)),
                                        "剧集" => Some(("series", n)),
                                        "番号" | "有码番号" | "无码番号" | "FC2番号"
                                        | "素人番号" | "欧美番号" | "国产番号" | "动漫里番"
                                        | "mywife" => Some(("av", n)),
                                        _ => None,
                                    })
                                    .unwrap_or((&s.manual_kind, line));
                                json!({"kind":kind,"query":name.trim()})
                            })
                            .collect();
                        if !(1..=100).contains(&items.len()) {
                            s.notice = "请每行输入一部作品，每批 1 至 100 部。".into();
                            return;
                        }
                        let (path, body) = if ai {
                            ("/api/batches/ai", json!({"items":items}))
                        } else {
                            ("/api/batches", json!(items))
                        };
                        s.confirm = Some(PendingAction {
                            label: format!("提交 {} 部作品", items.len()),
                            path: path.into(),
                            body,
                        });
                    }),
                );
        }
        column()
            .child(heading("手动输入作品"))
            .child(Textarea::new(&self.manual))
            .child(actions)
    }
}

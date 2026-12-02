use gpui::{prelude::*, *};
use gpui_kit::component::{
    button::{Button, ButtonCustomVariant, ButtonVariants},
    input::{Input, InputEvent, InputState},
};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
};

#[cfg(not(target_family = "wasm"))]
mod desktop;
#[cfg(not(target_family = "wasm"))]
use desktop::Backend;
#[cfg(target_family = "wasm")]
mod web;
#[cfg(target_family = "wasm")]
use web::Backend;
mod catalog;
mod correction;
mod folders;
mod manual;
mod records;
mod settings;
#[cfg(any(target_os = "windows", target_os = "macos"))]
mod tray;

fn response_error(status: u16, bytes: &[u8]) -> String {
    let message = serde_json::from_slice::<Value>(bytes)
        .ok()
        .and_then(|v| v["error"].as_str().map(str::to_owned));
    message.unwrap_or_else(|| format!("请求失败（HTTP {status}）"))
}

impl Backend {
    async fn request(&self, path: String, body: Option<Value>) -> Result<Value, String> {
        if path == "emby:refresh-selection" {
            let mut errors = Vec::new();
            let mut sent = 0;
            for item in arr(&body.unwrap_or_default()) {
                match self
                    .bytes(
                        "/api/emby/refresh".into(),
                        Some(json!({"type":"item","id":item["id"],"scope":item["scope"]})),
                    )
                    .await
                {
                    Ok(_) => sent += 1,
                    Err(e) => errors.push(e),
                }
            }
            if !errors.is_empty() {
                return Err(format!(
                    "已提交 {sent} 部，{} 部失败：{}",
                    errors.len(),
                    errors[0]
                ));
            }
            return Ok(json!(sent));
        }
        let bytes = self.bytes(path, body).await?;
        if bytes.is_empty() {
            Ok(Value::Null)
        } else {
            serde_json::from_slice(&bytes).map_err(|e| e.to_string())
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
enum Page {
    Catalog,
    Work(String),
    Folder,
    Tasks,
    Batch(i64),
    History,
    Settings,
    About,
}
fn label(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().into()
}
fn arr(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn segment(id: &str) -> String {
    percent_encoding::utf8_percent_encode(id, percent_encoding::NON_ALPHANUMERIC).to_string()
}
fn column() -> Div {
    div().flex().flex_col().gap_3().min_w_0()
}
fn row() -> Div {
    div().flex().flex_wrap().items_center().gap_2().min_w_0()
}
fn heading(s: impl Into<SharedString>) -> Div {
    div()
        .text_xl()
        .font_weight(FontWeight::SEMIBOLD)
        .child(s.into())
}
fn hint(s: impl Into<SharedString>) -> Div {
    div().text_sm().child(s.into())
}

type Change = Box<dyn FnOnce(&mut Workspace, Value, &mut Context<Workspace>)>;
struct PendingAction {
    label: String,
    path: String,
    body: Value,
}
struct Workspace {
    backend: Backend,
    page: Page,
    back: Vec<Page>,
    library: usize,
    season: Option<usize>,
    offset: usize,
    missing: bool,
    selection_mode: bool,
    quality: u8,
    query: Entity<InputState>,
    search: String,
    known: HashMap<String, Rc<Value>>,
    loading: HashSet<String>,
    failures: HashMap<String, String>,
    posters: HashMap<String, Option<Arc<Image>>>,
    image_slots: Rc<async_lock::Semaphore>,
    busy: bool,
    notice: String,
    confirm: Option<PendingAction>,
    detail: Option<Value>,
    selection: Value,
    local_results: Vec<Value>,
    #[cfg(not(target_family = "wasm"))]
    local_batch: i64,
    #[cfg(target_family = "wasm")]
    mount: String,
    correction: Option<correction::Correction>,
    detail_language: String,
    setting: String,
    fields: HashMap<String, Entity<InputState>>,
    draft: Value,
    selected: HashSet<String>,
    last_tab: String,
    generation: u64,
    theme_mode: u8,
    manual: Entity<gpui_kit::component::input::TextareaState>,
    manual_kind: String,
    history_kind: String,
    history_language: String,
    history_before: Vec<i64>,
    batch_before: Vec<i64>,
}
impl Workspace {
    fn new(backend: Backend, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(w, cx).placeholder("搜索片名或年份"));
        cx.subscribe(&query, |s: &mut Self, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                s.search = input.read(cx).value().to_lowercase();
                s.offset = 0;
                cx.notify();
            }
        })
        .detach();
        let manual = cx.new(|cx| {
            gpui_kit::component::input::TextareaState::new(w, cx)
                .rows(3)
                .placeholder("每行一部作品，可用「电影：」或「剧集：」指定类型")
        });
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(5))
                    .await;
                if this
                    .update(cx, |s: &mut Self, cx| {
                        if s.busy
                            || s.confirm.is_some()
                            || s.detail.is_some()
                            || s.correction.is_some()
                        {
                            return;
                        }
                        let path = match s.page {
                            Page::Tasks => s.batch_before.last().map_or_else(
                                || "/api/batches".to_owned(),
                                |id| format!("/api/batches?before={id}"),
                            ),
                            Page::Batch(id) => format!("/api/batches/{id}/state"),
                            _ => return,
                        };
                        if s.known.contains_key(&path) {
                            s.load(&path, cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let theme_mode = backend.theme(None);
        Self {
            backend,
            page: Page::Catalog,
            back: vec![],
            library: 0,
            season: None,
            offset: 0,
            missing: false,
            selection_mode: false,
            quality: 0,
            query,
            search: String::new(),
            known: HashMap::new(),
            loading: HashSet::new(),
            failures: HashMap::new(),
            posters: HashMap::new(),
            image_slots: Rc::new(async_lock::Semaphore::new(6)),
            busy: false,
            notice: String::new(),
            confirm: None,
            detail: None,
            selection: Value::Null,
            local_results: vec![],
            #[cfg(not(target_family = "wasm"))]
            local_batch: 0,
            #[cfg(target_family = "wasm")]
            mount: String::new(),
            correction: None,
            detail_language: String::new(),
            setting: "emby".into(),
            fields: HashMap::new(),
            draft: Value::Null,
            selected: HashSet::new(),
            last_tab: String::new(),
            generation: 0,
            theme_mode,
            manual,
            manual_kind: "movie".into(),
            history_kind: String::new(),
            history_language: String::new(),
            history_before: vec![],
            batch_before: vec![],
        }
    }
    fn go(&mut self, page: Page) {
        if self.page != page {
            self.back.push(self.page.clone());
            self.page = page;
        }
        self.detail = None;
        self.correction = None;
        self.confirm = None;
        self.last_tab.clear();
        self.season = None;
        self.notice.clear();
        self.offset = 0;
    }
    fn action(
        &self,
        id: impl Into<SharedString>,
        name: impl Into<SharedString>,
        cx: &Context<Self>,
        handler: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Button {
        Button::new(id.into())
            .label(name)
            .on_click(cx.listener(move |s, _, w, cx| {
                handler(s, w, cx);
                cx.notify()
            }))
    }
    fn nav(&self, id: &'static str, title: &'static str, page: Page, cx: &Context<Self>) -> Button {
        let active = self.page == page
            || matches!(
                (&self.page, &page),
                (Page::Work(_), Page::Catalog) | (Page::Batch(_), Page::Tasks)
            );
        let (bg, fg) = if active {
            (0xd1eaa9, 0xf7ffeb)
        } else {
            (0x1c3026, 0xd9e6d9)
        };
        self.action(id, title, cx, move |s, _, _| s.go(page.clone()))
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(rgb(bg).into())
                    .foreground(rgb(fg).into())
                    .hover(rgb(0x38533c).into())
                    .active(rgb(0x37533f).into())
                    .hover_foreground(rgb(0xffffff).into())
                    .shadow(false),
            )
    }
    fn fetch(&mut self, path: &str, cx: &mut Context<Self>) -> Option<Rc<Value>> {
        if let Some(value) = self.known.get(path) {
            return Some(value.clone());
        }
        if !self.failures.contains_key(path) {
            self.load(path, cx);
        }
        None
    }
    fn load(&mut self, path: &str, cx: &mut Context<Self>) {
        if !self.loading.insert(path.into()) {
            return;
        }
        let generation = self.generation;
        let path = path.to_string();
        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            let result = backend.request(path.clone(), None).await;
            this.update(cx, |s, cx| {
                if s.generation != generation {
                    return;
                }
                s.loading.remove(&path);
                match result {
                    Ok(v) => {
                        s.failures.remove(&path);
                        s.known.insert(path, Rc::new(v));
                    }
                    Err(e) => {
                        s.failures.insert(path, e);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
    fn message(&self, path: &str) -> Div {
        hint(
            self.failures
                .get(path)
                .cloned()
                .unwrap_or_else(|| "正在读取…".into()),
        )
    }
    fn refresh(&mut self) {
        self.generation += 1;
        self.loading.clear();
        self.known.clear();
        self.failures.clear();
        self.fields.clear();
        self.draft = Value::Null;
    }
    fn execute<F>(&mut self, task: F, done: Change, cx: &mut Context<Self>)
    where
        F: std::future::Future<Output = Result<Value, String>> + 'static,
    {
        if self.busy {
            return;
        }
        self.busy = true;
        self.notice.clear();
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |s, cx| {
                s.busy = false;
                match result {
                    Ok(v) => done(s, v, cx),
                    Err(e) => s.notice = e,
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
    fn queue_ready(&mut self, cx: &mut Context<Self>) -> bool {
        self.fetch("/api/settings/postgres", cx)
            .is_some_and(|v| v.is_null())
    }

    fn send(&mut self, label: String, path: String, body: Value, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        self.execute(
            async move { backend.request(path, Some(body)).await },
            Box::new(move |s, v, _| {
                s.refresh();
                s.detail = None;
                s.notice = match v.as_i64() {
                    Some(id) => format!("{label} · {id}"),
                    None => format!("{label} · 已完成"),
                };
            }),
            cx,
        )
    }
    fn submit(
        &self,
        id: impl Into<SharedString>,
        title: &str,
        path: String,
        body: Value,
        cx: &Context<Self>,
    ) -> Button {
        let text = title.to_owned();
        self.action(id, text.clone(), cx, move |s, _, _| {
            if !s.busy {
                s.confirm = Some(PendingAction {
                    label: text.clone(),
                    path: path.clone(),
                    body: body.clone(),
                });
            }
        })
    }
}
impl Render for Workspace {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let font_px = (8.0 + f32::from(w.viewport_size().width) * 0.005).clamp(16.0, 24.0);
        if w.rem_size() != px(font_px) {
            w.set_rem_size(px(font_px));
        }
        let wide = w.viewport_size().width >= px(900.);
        let dark = matches!(self.theme_mode, 2)
            || self.theme_mode == 0
                && matches!(
                    w.appearance(),
                    WindowAppearance::Dark | WindowAppearance::VibrantDark
                );
        let mode = if dark {
            gpui_kit::component::ThemeMode::Dark
        } else {
            gpui_kit::component::ThemeMode::Light
        };
        if gpui_kit::component::Theme::global(cx).mode != mode {
            gpui_kit::component::Theme::change(mode, Some(w), cx);
        }
        let nav = row()
            .when(wide, |d| {
                d.flex_col()
                    .items_start()
                    .w(rems(11.0))
                    .flex_shrink_0()
                    .h_full()
            })
            .p_3()
            .bg(rgb(0x1c3026))
            .child(
                div()
                    .text_color(rgb(0xeaf3e9))
                    .font_weight(FontWeight::BOLD)
                    .child("Collect Metadata"),
            )
            .child(self.nav("catalog", "Emby 媒体库", Page::Catalog, cx))
            .child(self.nav("folder", "文件夹", Page::Folder, cx))
            .child(self.nav("tasks", "后台任务", Page::Tasks, cx))
            .child(self.nav("history", "采集历史", Page::History, cx))
            .child(self.nav("settings", "设置", Page::Settings, cx))
            .child(self.nav("about", "关于", Page::About, cx))
            .child(self.action(
                "theme",
                ["跟随系统", "浅色外观", "深色外观"][self.theme_mode as usize],
                cx,
                |s, _, _| {
                    s.theme_mode = (s.theme_mode + 1) % 3;
                    s.backend.theme(Some(s.theme_mode));
                },
            ));
        let pane = match self.page.clone() {
            Page::Catalog => self.catalog(w, cx),
            Page::Work(id) => self.work(&id, cx),
            Page::Folder => self.folders(cx),
            Page::Tasks | Page::History | Page::Batch(_) => self.records(cx),
            Page::Settings => self.settings(w, cx),
            Page::About => {
                let panel = column()
                    .child(heading("关于"))
                    .child(concat!("Collect Metadata · ", env!("CARGO_PKG_VERSION")))
                    .child("Emby 媒体库与本地文件夹元数据采集")
                    .child(
                        "This product uses the TMDB API but is not endorsed or certified by TMDB.",
                    );
                #[cfg(not(target_family = "wasm"))]
                let panel =
                    panel.child(self.action("logs", "打开诊断日志目录", cx, |s, _, cx| {
                        match collect_metadata::diagnostics::desktop_log_directory() {
                            Ok(dir) => cx.reveal_path(dir),
                            Err(e) => s.notice = e.to_string(),
                        }
                    }));
                panel
            }
        };
        let top = row()
            .when(!self.back.is_empty(), |d| {
                d.child(self.action("back", "返回", cx, |s, _, _| {
                    if let Some(p) = s.back.pop() {
                        s.page = p;
                        s.confirm = None;
                        s.detail = None;
                        s.correction = None;
                        s.offset = 0;
                    }
                }))
            })
            .child(self.action("refresh", "重新读取", cx, |s, _, _| s.refresh()));
        let mut content = column().p_4().child(top);
        if self.busy {
            content = content.child(hint("正在处理…"))
        }
        if !self.notice.is_empty() {
            content = content.child(hint(self.notice.clone()))
        }
        if let Some(a) = &self.confirm {
            content = content.child(
                row()
                    .child(format!("确认{}？", a.label))
                    .child(self.action("confirm", "确认执行", cx, |s, _, cx| {
                        if let Some(a) = s.confirm.take() {
                            s.send(a.label, a.path, a.body, cx)
                        }
                    }))
                    .child(self.action("cancel", "取消", cx, |s, _, _| s.confirm = None)),
            )
        }
        if let Some(v) = self.detail.clone() {
            content = content
                .child(self.action("close-detail", "关闭详情", cx, |s, _, _| {
                    s.detail = None;
                    s.confirm = None;
                }))
                .child(self.action("export-json", "导出 JSON", cx, |s, _, cx| s.export(cx)))
                .child(self.result_view(&v, cx))
        } else if self.correction.is_some() {
            content = content.child(self.match_form(cx))
        } else {
            content = content.child(pane)
        }
        div()
            .font_family("Collect Metadata Sans")
            .size_full()
            .flex()
            .when(!wide, |d| d.flex_col())
            .bg(rgb(if dark { 0x171e1b } else { 0xf5f7f1 }))
            .text_color(rgb(if dark { 0xecf3eb } else { 0x203529 }))
            .child(nav)
            .child(
                div()
                    .id("content")
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .overflow_y_scroll()
                    .child(content),
            )
    }
}
fn launch(application: Application, backend: Backend) {
    #[cfg(not(target_family = "wasm"))]
    let assets = gpui_kit::assets::Assets;
    #[cfg(target_family = "wasm")]
    let assets = gpui_kit::assets::Assets::default();
    application.with_assets(assets).run(move |cx| {
        cx.text_system()
            .add_fonts(vec![
                std::borrow::Cow::Borrowed(include_bytes!(concat!(
                    env!("OUT_DIR"),
                    "/Regular.ttf"
                ))),
                std::borrow::Cow::Borrowed(include_bytes!(concat!(
                    env!("OUT_DIR"),
                    "/Semibold.ttf"
                ))),
                std::borrow::Cow::Borrowed(include_bytes!("../fonts/IBMPlexSans-Regular.ttf")),
            ])
            .expect("load interface font");
        gpui_kit::init(cx);
        gpui_kit::component::Theme::update(cx, |theme| {
            theme.font_family = "Collect Metadata Sans".into();
            theme.mono_font_family = "IBM Plex Sans".into();
        });
        let mut options = WindowOptions::default();
        options.titlebar = Some(TitlebarOptions {
            title: Some("Collect Metadata".into()),
            ..Default::default()
        });
        #[cfg(not(target_family = "wasm"))]
        {
            options.window_bounds = Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1180.), px(820.)),
                cx,
            )));
        }
        let (handle, _) = gpui_kit::open_window(options, cx, move |w, cx| {
            #[cfg(not(target_family = "wasm"))]
            {
                let service = backend.clone();
                w.on_window_should_close(cx, move |w, cx| {
                    if service.has_database() {
                        w.minimize_window();
                        false
                    } else {
                        cx.quit();
                        true
                    }
                });
            }
            cx.new(|cx| Workspace::new(backend, w, cx))
        })
        .expect("open workspace");
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        if let Err(e) = tray::install(handle, cx) {
            eprintln!("无法初始化系统托盘：{e}");
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        let _ = handle;
        cx.activate(true);
    });
}
#[cfg(not(target_family = "wasm"))]
pub fn run() {
    launch(
        gpui_platform::application(),
        Backend::new().expect("load desktop configuration"),
    )
}
#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    gpui_platform::web_init();
    launch(gpui_platform::single_threaded_web(), Backend)
}

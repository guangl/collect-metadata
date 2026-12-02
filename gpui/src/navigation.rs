use super::*;

struct Destination {
    page: Page,
    title: &'static str,
    icon: &'static [u8],
}

const PAGES: [Destination; 6] = [
    Destination {
        page: Page::Catalog,
        title: "Emby 媒体库",
        icon: include_bytes!("../icons/library.svg"),
    },
    Destination {
        page: Page::Folder,
        title: "文件夹刮削",
        icon: include_bytes!("../icons/folder-open.svg"),
    },
    Destination {
        page: Page::Tasks,
        title: "后台任务",
        icon: include_bytes!("../icons/list-checks.svg"),
    },
    Destination {
        page: Page::History,
        title: "采集历史",
        icon: include_bytes!("../icons/clock.svg"),
    },
    Destination {
        page: Page::Settings,
        title: "设置",
        icon: include_bytes!("../icons/settings.svg"),
    },
    Destination {
        page: Page::About,
        title: "关于",
        icon: include_bytes!("../icons/info.svg"),
    },
];

impl Workspace {
    pub(super) fn select_library(&mut self, index: usize) {
        self.go(Page::Catalog);
        self.library = index;
        self.selected.clear();
    }

    fn navigation_link(
        &self,
        id: SharedString,
        label: SharedString,
        active: bool,
        cx: &Context<Self>,
        open: impl Fn(&mut Self) + 'static,
    ) -> Stateful<Div> {
        let open = Rc::new(open);
        div()
            .id(id)
            .role(Role::Link)
            .aria_label(if active {
                format!("{label}，当前").into()
            } else {
                label
            })
            .focusable()
            .tab_stop(true)
            .w_full()
            .flex()
            .items_center()
            .cursor_pointer()
            .border_l_2()
            .border_color(rgb(if active { 0xb9df9d } else { 0x1c3026 }))
            .text_color(rgb(if active { 0xf8fff2 } else { 0xd9e6db }))
            .when(active, |d| {
                d.bg(rgb(0x354f40)).font_weight(FontWeight::SEMIBOLD)
            })
            .hover(|d| d.bg(rgb(0x304a3b)))
            .focus_visible(|d| d.border_1().border_color(rgb(0xd6edb6)))
            .on_click(cx.listener({
                let open = open.clone();
                move |s, _, _, cx| {
                    open(s);
                    cx.notify();
                }
            }))
            .on_key_down(cx.listener(move |s, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "enter" || event.keystroke.key == "space" {
                    open(s);
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
    }

    fn destination(&self, dest: &Destination, cx: &Context<Self>) -> Stateful<Div> {
        let page = dest.page.clone();
        let active = self.page == page
            || matches!(
                (&self.page, &page),
                (Page::Work(_), Page::Catalog) | (Page::Batch(_), Page::Tasks)
            );
        self.navigation_link(dest.title.into(), dest.title.into(), active, cx, move |s| {
            s.go(page.clone())
        })
        .px_3()
        .gap_3()
        .min_h(px(44.))
        .h(rems(2.65))
        .child(
            svg()
                .data(dest.icon)
                .size(rems(1.12))
                .flex_shrink_0()
                .text_color(rgb(if active { 0xd3edbb } else { 0xbdcfc1 })),
        )
        .child(dest.title)
    }

    pub(super) fn navigation(&mut self, wide: bool, w: &Window, cx: &mut Context<Self>) -> Div {
        if wide {
            self.menu_open = false;
        }
        let brand = div()
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(0xf1f6ed))
            .child("Collect Metadata");
        let mut shell = div()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .bg(rgb(0x1c3026))
            .when(wide, |d| d.w(rems(11.0)).h_full());
        let mut header = div()
            .flex()
            .items_center()
            .justify_between()
            .px_3()
            .h(rems(3.3))
            .flex_shrink_0()
            .child(brand);
        if !wide {
            header = header.child(
                self.action(
                    "menu-toggle",
                    if self.menu_open {
                        "收起导航"
                    } else {
                        "导航菜单"
                    },
                    cx,
                    |s, _, _| s.menu_open = !s.menu_open,
                )
                .custom(
                    ButtonCustomVariant::new(cx)
                        .color(rgb(0x48634e).into())
                        .foreground(rgb(0xf1f6ed).into())
                        .hover(rgb(0x38533c).into())
                        .hover_foreground(rgb(0xffffff).into()),
                ),
            );
        }
        shell = shell.child(header);
        if !wide && !self.menu_open {
            return shell;
        }
        let mut primary = div()
            .id("navigation-pages")
            .flex()
            .flex_col()
            .gap_1()
            .px_2()
            .min_h_0()
            .overflow_y_scroll()
            .when(wide, |d| d.flex_1())
            .when(!wide, |d| d.max_h(w.viewport_size().height * 0.45));
        for dest in &PAGES[..4] {
            primary = primary.child(self.destination(dest, cx));
            if wide
                && dest.page == Page::Catalog
                && matches!(self.page, Page::Catalog | Page::Work(_))
                && let Some(libraries) = self.known.get("/api/emby/catalog")
            {
                let mut children = div()
                    .flex()
                    .flex_col()
                    .ml_4()
                    .border_l_1()
                    .border_color(rgb(0x496251));
                for (i, lib) in arr(libraries).iter().enumerate() {
                    let name = label(lib, "name");
                    children = children.child(
                        self.navigation_link(
                            format!("library-{}", label(lib, "id")).into(),
                            name.clone().into(),
                            i == self.library,
                            cx,
                            move |s| s.select_library(i),
                        )
                        .h(rems(2.0))
                        .gap_1()
                        .px_2()
                        .text_sm()
                        .child(div().flex_1().min_w_0().truncate().child(name))
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(0xbcd1c0))
                                .child(arr(&lib["works"]).len().to_string()),
                        ),
                    );
                }
                primary = primary.child(children);
            }
        }
        let mut utilities = div()
            .flex()
            .flex_col()
            .px_2()
            .py_1()
            .border_t_1()
            .border_color(rgb(0x435b4b));
        for dest in &PAGES[4..] {
            utilities = utilities.child(self.destination(dest, cx));
        }
        shell.child(primary).child(utilities)
    }
}

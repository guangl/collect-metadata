use gpui::*;
use tray_icon::{
    TrayIcon, TrayIconBuilder,
    menu::{Menu, MenuEvent, MenuItem},
};

struct Tray {
    _icon: TrayIcon,
}
impl Global for Tray {}

pub(super) fn install(
    window: AnyWindowHandle,
    cx: &mut App,
) -> Result<(), Box<dyn std::error::Error>> {
    let menu = Menu::new();
    let open = MenuItem::with_id("open", "打开 Collect Metadata", true, None);
    let quit = MenuItem::with_id("quit", "退出 Collect Metadata", true, None);
    menu.append_items(&[&open, &quit])?;
    let image = image::load_from_memory(include_bytes!("../../icons/icon.png"))?.to_rgba8();
    let (width, height) = image.dimensions();
    let icon = tray_icon::Icon::from_rgba(image.into_raw(), width, height)?;
    let tray = TrayIconBuilder::new()
        .with_tooltip("Collect Metadata")
        .with_icon(icon)
        .with_menu(Box::new(menu))
        .build()?;
    cx.set_global(Tray { _icon: tray });
    let (tx, rx) = async_channel::unbounded();
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        let _ = tx.try_send(event.id);
    }));
    cx.spawn(async move |cx| {
        while let Ok(id) = rx.recv().await {
            if id == "quit" {
                cx.update(|cx| cx.quit());
                break;
            }
            if id == "open" {
                cx.update(|cx| {
                    cx.activate(true);
                    window.update(cx, |_, w, _| w.activate_window()).ok();
                });
            }
        }
    })
    .detach();
    Ok(())
}

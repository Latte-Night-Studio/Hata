//! `hata [project.json]`: the editor. Without a path it starts empty and saves to
//! `hata-project.json` in the current folder.

mod editor;

use std::path::PathBuf;

use gpui::{App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use gpui_platform::application;

use editor::Editor;

/// Where an editor started without a path saves.
const DEFAULT_PATH: &str = "hata-project.json";

fn main() {
    let path = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| DEFAULT_PATH.into());
    application().run(move |cx: &mut App| {
        editor::bind_keys(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(1280.), px(820.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("Hata".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let path = path.clone();
        let opened = cx.open_window(options, move |window, cx| {
            cx.new(|cx| Editor::new(path, window, cx))
        });
        cx.spawn(async move |cx| {
            if let Err(e) = opened.await {
                eprintln!("hata: cannot open a window: {e:#}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.activate(true);
    });
}

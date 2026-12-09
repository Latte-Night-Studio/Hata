//! `hata [project.json]`: the editor. Without a path it starts empty and saves to
//! `hata-project.json` in the current folder.

mod editor;

use std::path::PathBuf;

use gpui::{App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use gpui_platform::application;

use editor::Editor;

/// The window's size when the screen has room for it, in logical pixels.
const WINDOW: (f32, f32) = (1280.0, 820.0);
/// The share of the screen's free area (without taskbar or dock) a window may take.
const SCREEN_SHARE: f32 = 0.92;

/// [`WINDOW`], shrunk to fit the primary screen: with display scaling a fixed size can be
/// taller than the screen (125 % on a 1080p laptop left the status line under the taskbar).
fn window_size(cx: &App) -> gpui::Size<gpui::Pixels> {
    let (mut width, mut height) = WINDOW;
    if let Some(display) = cx.primary_display() {
        let free = display.visible_bounds().size;
        width = width.min(free.width.as_f32() * SCREEN_SHARE);
        height = height.min(free.height.as_f32() * SCREEN_SHARE);
    }
    size(px(width), px(height))
}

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
        let bounds = Bounds::centered(None, window_size(cx), cx);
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

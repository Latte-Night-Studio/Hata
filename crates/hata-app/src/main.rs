#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

//! `hata [project.json] [--bench FRAMES [--blocks N]] [--house] [--here]`: the editor. Without a path it starts
//! empty and saves to `hata-project.json` in the current folder. `--bench` times frames while
//! the camera turns, prints JSON and quits (`--blocks N` shows a field of N cubes instead).

mod editor;
mod updates;

use std::path::PathBuf;

use gpui::{App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use gpui_platform::application;
use hata_update::launch::{self, Decision};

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

/// The project path and the benchmark, from the command line.
fn parse_args(
    args: impl Iterator<Item = String>,
) -> Result<(PathBuf, Option<editor::Bench>, bool), String> {
    let (mut path, mut frames, mut blocks, mut house) = (None, None, None, false);
    let mut args = args.peekable();
    while let Some(arg) = args.next() {
        let mut number = |flag: &str| -> Result<usize, String> {
            let value = args.next().ok_or(format!("{flag} needs a number"))?;
            value
                .parse()
                .map_err(|_| format!("{flag}: {value:?} is not a number"))
        };
        match arg.as_str() {
            "--bench" => frames = Some(number("--bench")?),
            "--blocks" => blocks = Some(number("--blocks")?),
            launch::HERE_FLAG => {}
            "--house" => house = true,
            flag if flag.starts_with("--") => return Err(format!("unknown option {flag}")),
            _ if path.is_none() => path = Some(PathBuf::from(arg)),
            _ => return Err(format!("unexpected argument {arg:?}")),
        }
    }
    let bench = frames.map(|f| editor::Bench::new(f, blocks));
    Ok((path.unwrap_or_else(|| DEFAULT_PATH.into()), bench, house))
}

fn main() {
    // Every copy is a launcher: an older or downloaded copy starts the version chosen as
    // current, if it is another one and whole on disk (docs/updates.md).
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let version = semver::Version::parse(hata_update::VERSION).expect("Cargo.toml holds semver");
    if let Decision::Forward(program) = launch::decide_for_this_process(&version, &raw) {
        let args: Vec<String> = raw
            .iter()
            .filter(|a| *a != launch::HERE_FLAG)
            .cloned()
            .collect();
        // A current version that cannot start must not leave the editor unopenable.
        if let Some(code) = launch::forward(&program, &args) {
            std::process::exit(code);
        }
    }
    let (path, bench, house) = match parse_args(std::env::args().skip(1)) {
        Ok(parsed) => parsed,
        Err(e) => {
            eprintln!(
                "hata: {e}\nusage: hata [project.json] [--bench FRAMES [--blocks N]] [--house]"
            );
            std::process::exit(2);
        }
    };
    let mut bench = Some(bench);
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
            cx.new(|cx| {
                let mut editor = Editor::new(path, bench.take().flatten(), window, cx);
                if house {
                    editor.show(editor::View::House);
                }
                editor
            })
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

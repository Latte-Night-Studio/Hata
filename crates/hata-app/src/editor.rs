//! The editor window: a tool panel, the 3D view and a status line.
//!
//! The view is drawn by `hata-render` offscreen and painted here as an image (`ROADMAP.md`,
//! M1). Every change of the town goes through `hata_core::Document`, so what the window does
//! the command line and the tests can do too.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use gpui::{
    Bounds, ClickEvent, Context, Corners, DispatchPhase, FocusHandle, KeyBinding, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, RenderImage, ScrollDelta,
    ScrollEvent, SharedString, Stateful, Window, actions, canvas, div, prelude::*, px, rgb,
};
use hata_core::{
    Document, Hit, Plan, Project, Ray, Stroke, Tool, pick, pick_at_level, plane_cell, style,
};
use hata_render::{Camera, Ghost, Renderer, block_field, frame_scene};

actions!(
    hata,
    [ToolBuild, ToolErase, Undo, Redo, Save, FrameAll, Cancel]
);

/// The key context the editor's bindings are scoped to.
pub const KEY_CONTEXT: &str = "Editor";

/// The editor's keys. One list, used by the application and by the tests.
pub fn bind_keys(cx: &mut gpui::App) {
    let context = Some(KEY_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("b", ToolBuild, context),
        KeyBinding::new("1", ToolBuild, context),
        KeyBinding::new("e", ToolErase, context),
        KeyBinding::new("2", ToolErase, context),
        KeyBinding::new("ctrl-z", Undo, context),
        KeyBinding::new("ctrl-shift-z", Redo, context),
        KeyBinding::new("ctrl-y", Redo, context),
        KeyBinding::new("ctrl-s", Save, context),
        KeyBinding::new("f", FrameAll, context),
        KeyBinding::new("home", FrameAll, context),
        KeyBinding::new("escape", Cancel, context),
    ]);
}

/// Pixels of a wheel line, for wheels that report lines.
const LINE_HEIGHT: f32 = 20.0;
/// Pixels of scroll per zoom step, for touchpads that report pixels.
const PIXELS_PER_ZOOM_STEP: f32 = 60.0;
const PANEL_WIDTH: f32 = 260.0;

/// The colours of the window chrome.
struct Theme;

impl Theme {
    const PANEL: u32 = 0x1c2025;
    const VIEW_BG: u32 = 0x9fb8cf;
    const STATUS: u32 = 0x15181c;
    const TEXT: u32 = 0xe8e2d6;
    const MUTED: u32 = 0x8b939d;
    const BUTTON: u32 = 0x2a3038;
    const BUTTON_HOVER: u32 = 0x353d47;
    const BUILD: u32 = 0x58e0b0;
    const ERASE: u32 = 0xff6a5f;
    const ON_ACCENT: u32 = 0x10241d;
    const WARN: u32 = 0xffc46b;
}

/// `--bench`: the camera turns a little every frame, the frames are timed, and the editor
/// prints the timings as JSON and quits. Timings include GPUI's own work: the interval is from
/// one frame to the next, the draw is the 3D frame and its readback.
pub struct Bench {
    frames: usize,
    /// Show this many unit cubes (`hata_render::block_field`) instead of the project.
    blocks: Option<usize>,
    intervals: Vec<f64>,
    draws: Vec<f64>,
    last: Option<Instant>,
}

impl Bench {
    pub fn new(frames: usize, blocks: Option<usize>) -> Self {
        Bench {
            frames,
            blocks,
            intervals: Vec::new(),
            draws: Vec::new(),
            last: None,
        }
    }

    /// Record one frame; `true` when enough were timed.
    fn tick(&mut self, draw_ms: f32) -> bool {
        let now = Instant::now();
        if let Some(last) = self.last {
            self.intervals
                .push(now.duration_since(last).as_secs_f64() * 1000.0);
            self.draws.push(draw_ms as f64);
        }
        self.last = Some(now);
        self.intervals.len() >= self.frames
    }

    fn report(&self, scene: &str, adapter: &str) -> String {
        let stats = |v: &[f64]| {
            let mut v = v.to_vec();
            v.sort_by(f64::total_cmp);
            let at = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
            (at(0.5), at(0.95))
        };
        let (im, ip) = stats(&self.intervals);
        let (dm, dp) = stats(&self.draws);
        format!(
            "{{\"ui\":\"gpui\",\"scene\":\"{scene}\",\"adapter\":\"{adapter}\",\"frames\":{},\"interval_median_ms\":{im:.2},\"interval_p95_ms\":{ip:.2},\"draw_median_ms\":{dm:.2},\"draw_p95_ms\":{dp:.2}}}",
            self.intervals.len()
        )
    }
}

/// A drag that moves the camera.
#[derive(Clone, Copy)]
struct CameraDrag {
    button: MouseButton,
    last: Point<Pixels>,
}

/// What a rendered frame shows; the same key needs no new frame.
#[derive(Clone, Copy, PartialEq)]
struct FrameKey {
    revision: u64,
    camera: Camera,
    width: u32,
    height: u32,
}

pub struct Editor {
    focus: FocusHandle,
    doc: Document,
    path: PathBuf,
    /// Why the file at `path` could not be opened; saving is refused so it is not overwritten.
    open_error: Option<String>,
    tool: Tool,
    camera: Camera,
    stroke: Option<Stroke>,
    ghost: Option<Ghost>,
    camera_drag: Option<CameraDrag>,
    /// The view's bounds in the window, as last laid out.
    viewport: Bounds<Pixels>,
    renderer: Result<Renderer, String>,
    frame: Option<Arc<RenderImage>>,
    frame_key: Option<FrameKey>,
    /// Bumped whenever what the view shows changes, apart from the camera.
    revision: u64,
    /// Bumped whenever the document changes; compared with `saved` for the unsaved mark.
    doc_revision: u64,
    saved: u64,
    render_ms: f32,
    message: Option<SharedString>,
    bench: Option<Bench>,
}

impl Editor {
    pub fn new(
        path: PathBuf,
        bench: Option<Bench>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let (doc, open_error) = match std::fs::read_to_string(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                (Document::new(&style::MEDIEVAL), None)
            }
            Err(e) => (Document::new(&style::MEDIEVAL), Some(e.to_string())),
            Ok(text) => match Project::from_json(&text).and_then(|p| Document::from_project(&p)) {
                Ok(doc) => (doc, None),
                Err(e) => (Document::new(&style::MEDIEVAL), Some(e.to_string())),
            },
        };
        let mut camera = Camera::default();
        if let Some(n) = bench.as_ref().and_then(|b| b.blocks) {
            camera = block_field(n).1;
        } else if !doc.plan().is_empty() {
            camera.frame(doc.plan(), doc.style());
        }
        let message = open_error.as_ref().map(|e| {
            SharedString::from(format!(
                "Не відкрито {}: {e}. Збереження вимкнено.",
                path.display()
            ))
        });
        Editor {
            focus,
            doc,
            path,
            open_error,
            tool: Tool::Build,
            camera,
            stroke: None,
            ghost: None,
            camera_drag: None,
            viewport: Bounds::default(),
            renderer: Renderer::new().map_err(|e| e.to_string()),
            frame: None,
            frame_key: None,
            revision: 0,
            doc_revision: 0,
            saved: 0,
            render_ms: 0.0,
            message,
            bench,
        }
    }

    fn changed(&mut self) {
        self.revision += 1;
    }

    fn doc_changed(&mut self) {
        self.revision += 1;
        self.doc_revision += 1;
    }

    fn ray_at(&self, position: Point<Pixels>) -> Ray {
        let local = position - self.viewport.origin;
        let size = self.viewport.size;
        self.camera.ray(
            local.x.as_f32(),
            local.y.as_f32(),
            size.width.as_f32(),
            size.height.as_f32(),
        )
    }

    /// The plan the view shows: the document's, with the stroke in progress applied.
    fn shown_plan(&self) -> Plan {
        match &self.stroke {
            Some(stroke) => stroke.preview(self.doc.plan()),
            None => self.doc.plan().clone(),
        }
    }

    /// What the brush would do under the pointer.
    fn ghost_at(&self, position: Point<Pixels>) -> Option<Ghost> {
        if !self.viewport.contains(&position) {
            return None;
        }
        let (plan, style) = (self.doc.plan(), self.doc.style());
        let hit = pick(plan, style, self.ray_at(position))?;
        match self.tool {
            Tool::Build => {
                let cell = hit.build_target()?;
                let free = !plan.contains(cell) && (0..=style.max_level).contains(&cell.y);
                free.then_some(Ghost::Build(cell))
            }
            Tool::Erase => match hit {
                Hit::Module { cell, .. } => Some(Ghost::Erase(cell)),
                Hit::Ground { .. } => None,
            },
        }
    }

    fn set_tool(&mut self, tool: Tool, cx: &mut Context<Self>) {
        if self.stroke.is_none() {
            self.tool = tool;
            self.ghost = None;
            self.changed();
            cx.notify();
        }
    }

    fn commit_stroke(&mut self) {
        let Some(stroke) = self.stroke.take() else {
            return;
        };
        match self.doc.execute(stroke.command()) {
            Ok(()) => self.message = None,
            Err(e) => self.message = Some(format!("Штрих не застосовано: {e}").into()),
        }
        self.doc_changed();
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        match event.button {
            MouseButton::Left if self.camera_drag.is_none() => {
                let (plan, style) = (self.doc.plan(), self.doc.style());
                if let Some(hit) = pick(plan, style, self.ray_at(event.position)) {
                    self.stroke = Stroke::begin(self.tool, plan, style, hit);
                    self.ghost = None;
                    self.changed();
                }
            }
            MouseButton::Right | MouseButton::Middle if self.stroke.is_none() => {
                self.camera_drag = Some(CameraDrag {
                    button: event.button,
                    last: event.position,
                });
            }
            _ => {}
        }
        cx.notify();
    }

    fn mouse_moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if let Some(drag) = self.camera_drag {
            if event.pressed_button != Some(drag.button) {
                self.camera_drag = None;
            } else {
                let delta = event.position - drag.last;
                let (dx, dy) = (delta.x.as_f32(), delta.y.as_f32());
                if drag.button == MouseButton::Middle || event.modifiers.shift {
                    self.camera.pan(dx, dy, self.viewport.size.height.as_f32());
                } else {
                    self.camera.orbit(dx, dy);
                }
                self.camera_drag = Some(CameraDrag {
                    last: event.position,
                    ..drag
                });
                cx.notify();
                return;
            }
        }
        if self.stroke.is_some() {
            // A release outside the window is never reported; the next move tells.
            if event.pressed_button != Some(MouseButton::Left) {
                self.commit_stroke();
                cx.notify();
                return;
            }
            let ray = self.ray_at(event.position);
            let (plan, style) = (self.doc.plan(), self.doc.style());
            let stroke = self.stroke.as_mut().expect("checked above");
            let cell = match stroke.tool() {
                Tool::Build => plane_cell(style, ray, stroke.level()),
                Tool::Erase => pick_at_level(plan, style, ray, stroke.level()),
            };
            if let Some(cell) = cell
                && stroke.drag_to(plan, cell) > 0
            {
                self.revision += 1;
                cx.notify();
            }
            return;
        }
        let ghost = self.ghost_at(event.position);
        if ghost != self.ghost {
            self.ghost = ghost;
            self.changed();
            cx.notify();
        }
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        if event.button == MouseButton::Left && self.stroke.is_some() {
            self.commit_stroke();
            self.ghost = self.ghost_at(event.position);
            cx.notify();
        }
        if self.camera_drag.is_some_and(|d| d.button == event.button) {
            self.camera_drag = None;
        }
    }

    fn scrolled(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let steps = match event.delta {
            ScrollDelta::Lines(lines) => lines.y,
            ScrollDelta::Pixels(_) => {
                event.delta.pixel_delta(px(LINE_HEIGHT)).y.as_f32() / PIXELS_PER_ZOOM_STEP
            }
        };
        if steps != 0.0 {
            self.camera.zoom(steps);
            self.ghost = self.ghost_at(event.position);
            cx.notify();
        }
    }

    fn save(&mut self) {
        if let Some(e) = &self.open_error {
            self.message = Some(format!("Не збережено: файл не відкрився ({e}).").into());
            return;
        }
        let text = self.doc.to_project().to_json();
        match std::fs::write(&self.path, text) {
            Ok(()) => {
                self.saved = self.doc_revision;
                self.message = Some(format!("Збережено: {}", self.path.display()).into());
            }
            Err(e) => {
                self.message = Some(format!("Не збережено {}: {e}", self.path.display()).into())
            }
        }
    }

    /// The frame for the view at `bounds`: the last one if nothing changed, a new one otherwise.
    fn frame_for(
        &mut self,
        bounds: Bounds<Pixels>,
        window: &mut Window,
    ) -> Option<Arc<RenderImage>> {
        self.viewport = bounds;
        let scale = window.scale_factor();
        let width = (bounds.size.width.as_f32() * scale).round().max(1.0) as u32;
        let height = (bounds.size.height.as_f32() * scale).round().max(1.0) as u32;
        let key = FrameKey {
            revision: self.revision,
            camera: self.camera,
            width,
            height,
        };
        if self.frame_key == Some(key) {
            return self.frame.clone();
        }
        let style = self.doc.style();
        // The scene is built and uploaded only when it changed; a camera move just draws.
        let scene = (self.frame_key.map(|k| k.revision) != Some(self.revision)).then(|| {
            if let Some(n) = self.bench.as_ref().and_then(|b| b.blocks) {
                return block_field(n).0;
            }
            let plan = self.shown_plan();
            frame_scene(&plan, style, &hata_gen::measure(&plan), self.ghost)
        });
        let Ok(renderer) = &mut self.renderer else {
            return None;
        };
        let started = Instant::now();
        if let Some(scene) = &scene {
            renderer.set_scene(scene);
        }
        let image = match renderer.draw(&self.camera, style.module_width as f32, width, height) {
            Ok(image) => image,
            Err(e) => {
                self.message = Some(format!("Кадр не намальовано: {e}").into());
                return self.frame.clone();
            }
        };
        self.render_ms = started.elapsed().as_secs_f32() * 1000.0;
        let buffer = image::RgbaImage::from_raw(width, height, image.bgra)
            .expect("the renderer returns width × height × 4 bytes");
        let frame = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
        if let Some(old) = self.frame.replace(frame.clone()) {
            let _ = window.drop_image(old);
        }
        self.frame_key = Some(key);
        Some(frame)
    }

    fn viewport(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        let paint_this = this.clone();
        let error = self.renderer.as_ref().err().cloned();
        div()
            .id("viewport")
            .flex_1()
            .relative()
            .overflow_hidden()
            .bg(rgb(Theme::VIEW_BG))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::mouse_down))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| this.scrolled(event, cx)))
            .child(
                canvas(
                    move |bounds, window, cx| {
                        this.update(cx, |editor, _| editor.frame_for(bounds, window))
                    },
                    move |bounds, frame, window, _| {
                        if let Some(frame) = frame {
                            let _ = window.paint_image(
                                bounds,
                                bounds,
                                Corners::default(),
                                frame,
                                0,
                                false,
                            );
                        }
                        // Moves and releases anywhere in the window, so a drag that leaves the
                        // view keeps going and ends where it is released.
                        let moves = paint_this.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble {
                                moves.update(cx, |editor, cx| editor.mouse_moved(event, cx));
                            }
                        });
                        let releases = paint_this.clone();
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble {
                                releases.update(cx, |editor, cx| editor.mouse_up(event, cx));
                            }
                        });
                    },
                )
                .size_full(),
            )
            .children(error.map(|e| {
                div()
                    .absolute()
                    .top_4()
                    .left_4()
                    .p_3()
                    .rounded_md()
                    .bg(rgb(Theme::PANEL))
                    .text_color(rgb(Theme::WARN))
                    .child(format!("3D-вікно недоступне: {e}"))
            }))
    }

    fn panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let style = self.doc.style();
        let heading = |text: &'static str| {
            div()
                .mt_3()
                .text_xs()
                .text_color(rgb(Theme::MUTED))
                .child(text)
        };
        let hint = |keys: &'static str, what: &'static str| {
            div()
                .flex()
                .justify_between()
                .gap_2()
                .child(div().text_color(rgb(Theme::TEXT)).child(keys))
                .child(div().text_color(rgb(Theme::MUTED)).child(what))
        };
        div()
            .w(px(PANEL_WIDTH))
            .h_full()
            .flex()
            .flex_col()
            .gap_1p5()
            .p_4()
            .bg(rgb(Theme::PANEL))
            .text_color(rgb(Theme::TEXT))
            .text_sm()
            .child(div().text_xl().child("Hata"))
            .child(
                div()
                    .text_color(rgb(Theme::MUTED))
                    .child(format!("Стиль: {}", style_name(style.id))),
            )
            .child(heading("ПЕНЗЕЛЬ"))
            .child(
                tool_button(
                    "tool-build",
                    "Будівельник",
                    "B",
                    self.tool == Tool::Build,
                    Theme::BUILD,
                )
                .on_click(
                    cx.listener(|this, _: &ClickEvent, _, cx| this.set_tool(Tool::Build, cx)),
                ),
            )
            .child(
                tool_button(
                    "tool-erase",
                    "Гумка",
                    "E",
                    self.tool == Tool::Erase,
                    Theme::ERASE,
                )
                .on_click(
                    cx.listener(|this, _: &ClickEvent, _, cx| this.set_tool(Tool::Erase, cx)),
                ),
            )
            .child(div().text_xs().text_color(rgb(Theme::MUTED)).child(format!(
                "Модуль {w}×{w}×{h}. Верхній модуль стосу — з дахом (+{r}).",
                w = style.module_width,
                h = style.module_height,
                r = style.roof.rise
            )))
            .child(heading("ІСТОРІЯ"))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        plain_button("undo", "Скасувати", self.doc.can_undo())
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.undo(cx))),
                    )
                    .child(
                        plain_button("redo", "Повернути", self.doc.can_redo())
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.redo(cx))),
                    ),
            )
            .child(
                plain_button("save", "Зберегти", self.open_error.is_none()).on_click(cx.listener(
                    |this, _: &ClickEvent, _, cx| {
                        this.save();
                        cx.notify();
                    },
                )),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(Theme::MUTED))
                    .child(self.path.display().to_string()),
            )
            .child(heading("КЕРУВАННЯ"))
            .child(hint("ЛКМ", "поставити / стерти"))
            .child(hint("ЛКМ, протяг", "ряд на тому ж рівні"))
            .child(hint("ПКМ, протяг", "обертати"))
            .child(hint("СКМ / Shift+ПКМ", "зсунути"))
            .child(hint("Коліщатко", "наблизити"))
            .child(hint("F", "показати все"))
            .child(hint("Ctrl+Z", "скасувати"))
            .child(hint("Ctrl+Y", "повернути"))
            .child(hint("Ctrl+S", "зберегти"))
    }

    fn status(&self) -> impl IntoElement {
        let frames = hata_gen::measure(self.doc.plan());
        let tops = frames.iter().filter(|f| f.top).count();
        let houses = frames.iter().map(|f| f.house + 1).max().unwrap_or(0);
        let levels = self.doc.plan().iter().map(|c| c.y + 1).max().unwrap_or(0);
        let unsaved = if self.doc_revision != self.saved {
            " · не збережено"
        } else {
            ""
        };
        let gpu = self
            .renderer
            .as_ref()
            .map(|r| r.adapter().to_owned())
            .unwrap_or_default();
        let left = format!(
            "Будинків {houses} · модулів {} (верхніх {tops}) · рівнів {levels} · кадр {:.1} мс{unsaved}",
            self.doc.plan().len(),
            self.render_ms
        );
        div()
            .h(px(28.))
            .px_3()
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .bg(rgb(Theme::STATUS))
            .text_xs()
            .text_color(rgb(Theme::MUTED))
            .child(match &self.message {
                Some(m) => div().text_color(rgb(Theme::WARN)).child(m.clone()),
                None => div().child(left),
            })
            .child(div().child(gpu))
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        self.stroke = None;
        if self.doc.undo() {
            self.doc_changed();
        }
        cx.notify();
    }

    fn redo(&mut self, cx: &mut Context<Self>) {
        self.stroke = None;
        if self.doc.redo() {
            self.doc_changed();
        }
        cx.notify();
    }
}

fn style_name(id: &str) -> &str {
    match id {
        "medieval" => "Medieval",
        other => other,
    }
}

fn tool_button(
    id: &'static str,
    label: &'static str,
    key: &'static str,
    active: bool,
    accent: u32,
) -> Stateful<gpui::Div> {
    let (bg, fg) = if active {
        (accent, Theme::ON_ACCENT)
    } else {
        (Theme::BUTTON, Theme::TEXT)
    };
    div()
        .id(id)
        .flex()
        .justify_between()
        .px_3()
        .py_1p5()
        .rounded_md()
        .cursor_pointer()
        .bg(rgb(bg))
        .text_color(rgb(fg))
        .when(!active, |d| d.hover(|s| s.bg(rgb(Theme::BUTTON_HOVER))))
        .child(label)
        .child(key)
}

fn plain_button(id: &'static str, label: &'static str, enabled: bool) -> Stateful<gpui::Div> {
    div()
        .id(id)
        .px_3()
        .py_1p5()
        .rounded_md()
        .bg(rgb(Theme::BUTTON))
        .text_color(rgb(if enabled { Theme::TEXT } else { Theme::MUTED }))
        .when(enabled, |d| {
            d.cursor_pointer().hover(|s| s.bg(rgb(Theme::BUTTON_HOVER)))
        })
        .child(label)
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(bench) = &mut self.bench {
            if bench.tick(self.render_ms) {
                let scene = match bench.blocks {
                    Some(n) => format!("{n} blocks"),
                    None => format!("{} modules", self.doc.plan().len()),
                };
                let adapter = self
                    .renderer
                    .as_ref()
                    .map(|r| r.adapter())
                    .unwrap_or("none");
                println!("{}", bench.report(&scene, adapter));
                cx.quit();
            }
            self.camera.orbit(3.0, 0.0);
            window.request_animation_frame();
        }
        div()
            .size_full()
            .flex()
            .flex_row()
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &ToolBuild, _, cx| this.set_tool(Tool::Build, cx)))
            .on_action(cx.listener(|this, _: &ToolErase, _, cx| this.set_tool(Tool::Erase, cx)))
            .on_action(cx.listener(|this, _: &Undo, _, cx| this.undo(cx)))
            .on_action(cx.listener(|this, _: &Redo, _, cx| this.redo(cx)))
            .on_action(cx.listener(|this, _: &Save, _, cx| {
                this.save();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &FrameAll, _, cx| {
                this.camera.frame(this.doc.plan(), this.doc.style());
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &Cancel, _, cx| {
                if this.stroke.take().is_some() {
                    this.changed();
                }
                cx.notify();
            }))
            .child(self.panel(cx))
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(self.viewport(cx))
                    .child(self.status()),
            )
    }
}

#[cfg(test)]
mod tests {
    //! The editor driven through GPUI's test platform: real mouse, wheel and key events go
    //! through the window's hit testing and listeners to the document, as a person's would.

    use super::*;
    use glam::Vec3;
    use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, point};
    use hata_core::Cell;

    fn draw(cx: &mut VisualTestContext) {
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    /// The window pixel where a world point appears in the editor's view.
    fn pixel(editor: &Entity<Editor>, cx: &mut VisualTestContext, world: Vec3) -> Point<Pixels> {
        editor.read_with(cx, |e, _| {
            let size = e.viewport.size;
            let (x, y) = e
                .camera
                .project(world, size.width.as_f32(), size.height.as_f32())
                .expect("in front of the camera");
            e.viewport.origin + point(px(x), px(y))
        })
    }

    fn modules(editor: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<Cell> {
        editor.read_with(cx, |e, _| e.doc.plan().iter().collect())
    }

    /// The middle of module column (x, z) on the ground.
    fn ground(x: i32, z: i32) -> Vec3 {
        Vec3::new(x as f32 * 7.0 + 3.5, 0.0, z as f32 * 7.0 + 3.5)
    }

    fn click(cx: &mut VisualTestContext, at: Point<Pixels>) {
        let none = Modifiers::default();
        cx.simulate_mouse_move(at, None, none);
        cx.simulate_mouse_down(at, MouseButton::Left, none);
        cx.simulate_mouse_up(at, MouseButton::Left, none);
    }

    #[test]
    fn window_events_build_drag_orbit_zoom_erase_undo_and_save() {
        let mut app = TestAppContext::single();
        app.update(bind_keys);
        let path =
            std::env::temp_dir().join(format!("hata-editor-test-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let (editor, cx) = app.add_window_view({
            let path = path.clone();
            |window, cx| Editor::new(path, None, window, cx)
        });
        let none = Modifiers::default();
        draw(cx);
        assert!(
            editor.read_with(cx, |e, _| e.viewport.size.width.as_f32() > 100.0),
            "the view was laid out"
        );

        // A click on the ground places one module there.
        let at = pixel(&editor, cx, ground(0, 0));
        click(cx, at);
        assert_eq!(modules(&editor, cx), vec![Cell::new(0, 0, 0)]);

        // A drag along a row places the row, as one command.
        draw(cx);
        let (from, to) = (
            pixel(&editor, cx, ground(0, 2)),
            pixel(&editor, cx, ground(3, 2)),
        );
        cx.simulate_mouse_move(from, None, none);
        cx.simulate_mouse_down(from, MouseButton::Left, none);
        for i in 1..=6 {
            let t = i as f32 / 6.0;
            let p = point(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
            cx.simulate_mouse_move(p, MouseButton::Left, none);
        }
        cx.simulate_mouse_up(to, MouseButton::Left, none);
        let row: Vec<Cell> = (0..=3).map(|x| Cell::new(x, 0, 2)).collect();
        let now = modules(&editor, cx);
        assert!(
            row.iter().all(|c| now.contains(c)),
            "row missing in {now:?}"
        );
        assert_eq!(now.len(), 5);
        assert_eq!(editor.read_with(cx, |e, _| e.doc.history().len()), 2);

        // A click on the roof of (0,0,0) stacks a module on it.
        draw(cx);
        let roof = pixel(&editor, cx, Vec3::new(3.5, 7.0, 3.5));
        click(cx, roof);
        assert!(modules(&editor, cx).contains(&Cell::new(0, 1, 0)));

        // A right drag turns the camera and builds nothing; the wheel zooms.
        let (yaw, distance) = editor.read_with(cx, |e, _| (e.camera.yaw, e.camera.distance));
        cx.simulate_mouse_down(roof, MouseButton::Right, none);
        cx.simulate_mouse_move(point(roof.x + px(80.), roof.y), MouseButton::Right, none);
        cx.simulate_mouse_up(point(roof.x + px(80.), roof.y), MouseButton::Right, none);
        cx.simulate_event(ScrollEvent {
            position: roof,
            delta: ScrollDelta::Lines(point(0.0, 1.0)),
            ..Default::default()
        });
        let camera = editor.read_with(cx, |e, _| e.camera);
        assert!(camera.yaw != yaw, "right drag did not orbit");
        assert!(camera.distance < distance, "wheel did not zoom in");
        assert_eq!(modules(&editor, cx).len(), 6);

        // E picks the eraser; a click on the stacked module removes it.
        cx.simulate_keystrokes("e");
        assert_eq!(editor.read_with(cx, |e, _| e.tool), Tool::Erase);
        draw(cx);
        let top = pixel(&editor, cx, Vec3::new(3.5, 14.0, 3.5));
        click(cx, top);
        assert!(!modules(&editor, cx).contains(&Cell::new(0, 1, 0)));

        // Ctrl+Z brings it back, Ctrl+Y takes it away again.
        cx.simulate_keystrokes("ctrl-z");
        assert!(modules(&editor, cx).contains(&Cell::new(0, 1, 0)));
        cx.simulate_keystrokes("ctrl-y");
        assert!(!modules(&editor, cx).contains(&Cell::new(0, 1, 0)));

        // Ctrl+S writes a project that replays to the same plan.
        cx.simulate_keystrokes("ctrl-s");
        let text = std::fs::read_to_string(&path).expect("saved");
        let saved = Document::from_project(&Project::from_json(&text).unwrap()).unwrap();
        assert_eq!(
            saved.plan().iter().collect::<Vec<_>>(),
            modules(&editor, cx)
        );
        let _ = std::fs::remove_file(&path);
    }
}

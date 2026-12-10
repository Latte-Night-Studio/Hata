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
    Addition, Cell, Document, Face, Hit, Plan, Project, Ray, Stroke, Tool, pick, pick_at_level,
    plane_cell, style,
};
use hata_render::{
    Camera, Ghost, Renderer, Scene, Textures, block_field, block_scene, frame_scene,
    textured_block_scene,
};

actions!(
    hata,
    [
        ToolBuild,
        ToolErase,
        ToolDice,
        Undo,
        Redo,
        Save,
        FrameAll,
        Cancel,
        ToggleView,
        Reroll,
        Export,
        BrushBigger,
        BrushSmaller,
        ToolPorch,
        ToolAwning,
        ToolStairs
    ]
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
        KeyBinding::new("d", ToolDice, context),
        KeyBinding::new("3", ToolDice, context),
        KeyBinding::new("g", ToolPorch, context),
        KeyBinding::new("n", ToolAwning, context),
        KeyBinding::new("s", ToolStairs, context),
        KeyBinding::new("]", BrushBigger, context),
        KeyBinding::new("[", BrushSmaller, context),
        KeyBinding::new("ctrl-z", Undo, context),
        KeyBinding::new("ctrl-shift-z", Redo, context),
        KeyBinding::new("ctrl-y", Redo, context),
        KeyBinding::new("ctrl-s", Save, context),
        KeyBinding::new("f", FrameAll, context),
        KeyBinding::new("home", FrameAll, context),
        KeyBinding::new("escape", Cancel, context),
        KeyBinding::new("v", ToggleView, context),
        KeyBinding::new("r", Reroll, context),
        KeyBinding::new("ctrl-e", Export, context),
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
    const DICE: u32 = 0xf2c14e;
    const ADD: u32 = 0x7fb4ff;
    const ON_ACCENT: u32 = 0x10241d;
    const WARN: u32 = 0xffc46b;
}

/// What the 3D view shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    /// The modules as boxes of beams, with the roofs they will get.
    Frame,
    /// The houses built from blocks.
    House,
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

/// What a left click in the view does: paint modules with a tool, roll one house's dice again
/// (R-REROLL), or put an addition against a wall (or take it away).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Brush {
    Paint(Tool),
    Dice,
    Add(Addition),
}

pub struct Editor {
    focus: FocusHandle,
    doc: Document,
    path: PathBuf,
    /// Why the file at `path` could not be opened; saving is refused so it is not overwritten.
    open_error: Option<String>,
    brush: Brush,
    /// The brush's radius: it paints a square of `2r − 1` modules a side.
    radius: u32,
    camera: Camera,
    stroke: Option<Stroke>,
    ghost: Vec<Ghost>,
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
    updates: crate::updates::Updates,
    view: View,
    /// Minecraft's textures from the user's jar, when one was found and read.
    textures: Option<Textures>,
    /// What the house view wears, for the panel.
    looks_from: SharedString,
    /// Keeps every house's blocks, so an edit rebuilds only the houses it touches.
    builder: hata_gen::Builder,
}

/// The user's Minecraft jar opened for its textures, and a line saying what the view wears.
fn open_textures() -> (Option<Textures>, SharedString) {
    match hata_mc::find_client_jar() {
        None => (
            None,
            "Кольори: Minecraft не знайдено (Prism, офіційний лаунчер або HATA_MINECRAFT_JAR)."
                .into(),
        ),
        Some(jar) => match Textures::open(&jar, &hata_mc::resource_packs()) {
            Ok(textures) => (
                Some(textures),
                match hata_mc::resource_packs().len() {
                    0 => format!("Текстури Minecraft {} з вашого jar.", jar.version),
                    n => format!(
                        "Текстури Minecraft {} з вашого jar і ресурс-паків: {n}.",
                        jar.version
                    ),
                }
                .into(),
            ),
            Err(e) => (None, format!("Кольори: jar не прочитано: {e}").into()),
        },
    }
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
        let (textures, looks_from) = open_textures();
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
            brush: Brush::Paint(Tool::Build),
            radius: 1,
            camera,
            stroke: None,
            ghost: Vec::new(),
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
            updates: Default::default(),
            view: View::Frame,
            textures,
            looks_from,
            builder: hata_gen::Builder::default(),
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
    /// What the brush would do under the pointer: one module to build or erase, or every
    /// module of the house whose dice it would roll.
    fn ghost_at(&self, position: Point<Pixels>) -> Vec<Ghost> {
        if !self.viewport.contains(&position) {
            return Vec::new();
        }
        let (plan, style) = (self.doc.plan(), self.doc.style());
        let Some(hit) = pick(plan, style, self.ray_at(position)) else {
            return Vec::new();
        };
        match (self.brush, hit) {
            (Brush::Paint(tool), hit) => Stroke::reach(tool, self.radius, plan, style, hit)
                .into_iter()
                .map(match tool {
                    Tool::Build => Ghost::Build,
                    Tool::Erase => Ghost::Erase,
                })
                .collect(),
            (Brush::Dice, Hit::Module { cell, .. }) => hata_gen::houses(plan)
                .into_iter()
                .find(|h| h.modules.contains(&cell))
                .map(|h| h.modules.into_iter().map(Ghost::Dice).collect())
                .unwrap_or_default(),
            (Brush::Add(kind), Hit::Module { cell, face, .. }) => self
                .wall_command(kind, cell, face)
                .filter(|c| c.check(self.doc.town(), style).is_ok())
                .map(|c| Ghost::Wall {
                    cell,
                    face,
                    remove: matches!(c, hata_core::Command::Remove { .. }),
                })
                .into_iter()
                .collect(),
            (Brush::Dice | Brush::Add(_), Hit::Ground { .. }) => Vec::new(),
        }
    }

    fn set_brush(&mut self, brush: Brush, cx: &mut Context<Self>) {
        if self.stroke.is_none() {
            self.brush = brush;
            self.ghost.clear();
            self.changed();
            cx.notify();
        }
    }

    fn set_tool(&mut self, tool: Tool, cx: &mut Context<Self>) {
        self.set_brush(Brush::Paint(tool), cx);
    }

    /// Make the brush paint squares of `2r − 1` modules a side (r from 1 to `MAX_RADIUS`).
    fn set_radius(&mut self, radius: u32, cx: &mut Context<Self>) {
        let radius = radius.clamp(1, hata_core::MAX_RADIUS);
        if self.stroke.is_none() && radius != self.radius {
            self.radius = radius;
            self.ghost.clear();
            self.changed();
            cx.notify();
        }
    }

    /// What a click of the addition brush on `face` of `cell` asks for: take `kind` away if it
    /// stands there, else put it there. `None` for the top and bottom of a module.
    fn wall_command(&self, kind: Addition, cell: Cell, face: Face) -> Option<hata_core::Command> {
        let side = hata_core::Side::of(face)?;
        Some(if self.doc.additions().get(&(cell, side)) == Some(&kind) {
            hata_core::Command::Remove { cell, side, kind }
        } else {
            hata_core::Command::Add { cell, side, kind }
        })
    }

    /// Put an addition against a wall, or take it away: one command.
    fn click_wall(&mut self, kind: Addition, cell: Cell, face: Face) {
        let Some(command) = self.wall_command(kind, cell, face) else {
            return;
        };
        let removing = matches!(command, hata_core::Command::Remove { .. });
        match self.doc.execute(command) {
            Ok(()) => {
                self.message = Some(
                    if removing {
                        format!("Прибрано: {}.", addition_name(kind))
                    } else {
                        format!("Додано: {}.", addition_name(kind))
                    }
                    .into(),
                )
            }
            Err(e) => self.message = Some(format!("Не додано: {e}").into()),
        }
        self.doc_changed();
    }

    /// Roll the dice of the house holding `cell` again: one command, so undo brings it back.
    fn reroll_house(&mut self, cell: Cell) {
        let from = self.doc.town().rerolled(cell);
        let to = from.wrapping_add(1);
        match self
            .doc
            .execute(hata_core::Command::Reroll { cell, from, to })
        {
            Ok(()) => self.message = Some("Кубики будинку перекинуто.".into()),
            Err(e) => self.message = Some(format!("Не перекинуто: {e}").into()),
        }
        self.doc_changed();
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
                match (self.brush, pick(plan, style, self.ray_at(event.position))) {
                    (Brush::Paint(tool), Some(hit)) => {
                        self.stroke = Stroke::begin(tool, self.radius, plan, style, hit);
                        self.ghost.clear();
                        self.changed();
                    }
                    (Brush::Dice, Some(Hit::Module { cell, .. })) => {
                        self.reroll_house(cell);
                        self.ghost = self.ghost_at(event.position);
                    }
                    (Brush::Add(kind), Some(Hit::Module { cell, face, .. })) => {
                        self.click_wall(kind, cell, face);
                        self.ghost = self.ghost_at(event.position);
                    }
                    _ => {}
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
        let scene =
            (self.frame_key.map(|k| k.revision) != Some(self.revision)).then(|| self.build_scene());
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

    /// The scene of the current view: the frame, or the houses in blocks (in Minecraft's
    /// textures when the jar was read, the atlas uploaded again when it grew).
    fn build_scene(&mut self) -> Scene {
        if let Some(n) = self.bench.as_ref().and_then(|b| b.blocks) {
            return block_field(n).0;
        }
        let style = self.doc.style();
        let plan = self.shown_plan();
        let town = self.doc.town().with_plan(plan.clone());
        match self.view {
            View::Frame => {
                let rises = hata_gen::roof_rises(&town, style);
                frame_scene(&plan, style, &hata_gen::measure(&plan), &rises, &self.ghost)
            }
            View::House => {
                let volume = self.builder.build(&town, style);
                let mut scene = match &mut self.textures {
                    Some(textures) => {
                        let scene = textured_block_scene(&volume, textures);
                        if let Ok(renderer) = &mut self.renderer
                            && renderer.atlas_layers() != textures.atlas().len()
                        {
                            renderer.set_atlas(textures.atlas());
                        }
                        scene
                    }
                    None => block_scene(&volume),
                };
                // The brush's preview shows over the blocks too.
                let ghost = frame_scene(&Plan::default(), style, &[], &[], &self.ghost);
                scene.opaque.extend(ghost.opaque);
                scene.translucent.extend(ghost.translucent);
                scene
            }
        }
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
            // Taller than a small window: it scrolls rather than cuts off.
            .id("panel")
            .overflow_y_scroll()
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
                    self.brush == Brush::Paint(Tool::Build),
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
                    self.brush == Brush::Paint(Tool::Erase),
                    Theme::ERASE,
                )
                .on_click(
                    cx.listener(|this, _: &ClickEvent, _, cx| this.set_tool(Tool::Erase, cx)),
                ),
            )
            .child(
                tool_button(
                    "tool-dice",
                    "Кубики будинку",
                    "D",
                    self.brush == Brush::Dice,
                    Theme::DICE,
                )
                .debug_selector(|| "tool-dice".into())
                .on_click(
                    cx.listener(|this, _: &ClickEvent, _, cx| this.set_brush(Brush::Dice, cx)),
                ),
            )
            .child(self.radius_row(cx))
            .child(self.additions_row(cx))
            .child(div().text_xs().text_color(rgb(Theme::MUTED)).child(format!(
                "Модуль {w}×{w}×{h}. Верхній модуль стосу — з дахом; який дах, вирішують \
                 кубики будинку.",
                w = style.module_width,
                h = style.module_height,
            )))
            .child(heading("ВИГЛЯД І ЕКСПОРТ"))
            .child(self.view_section(cx))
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
            .child(heading("ОНОВЛЕННЯ"))
            .child(self.updates_section(cx))
            .child(heading("КЕРУВАННЯ"))
            .child(hint("ЛКМ", "поставити / стерти"))
            .child(hint("D, ЛКМ", "нові кубики будинку"))
            .child(hint("[ / ]", "менший / більший пензель"))
            .child(hint("G / N / S, ЛКМ", "ґанок / навіс / сходи"))
            .child(hint("ЛКМ, протяг", "ряд на тому ж рівні"))
            .child(hint("ПКМ, протяг", "обертати"))
            .child(hint("СКМ / Shift+ПКМ", "зсунути"))
            .child(hint("Коліщатко", "наблизити"))
            .child(hint("F", "показати все"))
            .child(hint("V / R", "вигляд / кубики"))
            .child(hint("Ctrl+E", "експорт .schem"))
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

impl Editor {
    /// List the releases, off the window's thread.
    fn check_updates(&mut self, cx: &mut Context<Self>) {
        if self.updates.busy.is_some() {
            return;
        }
        self.updates.busy = Some("Перевіряю…".into());
        cx.notify();
        let place = self.updates.place.clone();
        cx.spawn(async move |this, cx| {
            let listed = cx
                .background_spawn(async move { crate::updates::list(&place) })
                .await;
            let _ = this.update(cx, |editor, cx| {
                let updates = &mut editor.updates;
                updates.busy = None;
                updates.checked = true;
                match listed {
                    Ok(rows) => updates.rows = rows,
                    Err(e) => updates.message = Some(format!("Не вдалося: {e}").into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Install a version beside the others and make it current; a restart opens it.
    fn install_version(&mut self, version: semver::Version, cx: &mut Context<Self>) {
        if self.updates.busy.is_some() {
            return;
        }
        self.updates.busy = Some(format!("Встановлюю {version}…").into());
        self.updates.message = None;
        cx.notify();
        let place = self.updates.place.clone();
        cx.spawn(async move |this, cx| {
            let wanted = version.clone();
            let done = cx
                .background_spawn(async move {
                    crate::updates::install_and_use(&place, &wanted)?;
                    crate::updates::list(&place)
                })
                .await;
            let _ = this.update(cx, |editor, cx| {
                let updates = &mut editor.updates;
                updates.busy = None;
                match done {
                    Ok(rows) => {
                        updates.rows = rows;
                        updates.message = Some(format!("{version} встановлено й вибрано.").into());
                        updates.restart_into = Some(version);
                    }
                    Err(e) => updates.message = Some(format!("Не встановлено: {e}").into()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Start the current version with this project, then quit. Unsaved work is saved first.
    fn restart_into_current(&mut self, cx: &mut Context<Self>) {
        if self.doc_revision != self.saved {
            self.save();
            if self.doc_revision != self.saved {
                // The save failed and said why in the status line.
                cx.notify();
                return;
            }
        }
        let Some(program) = crate::updates::current_program(&self.updates.place) else {
            self.updates.message = Some("Поточна версія не знайдена на диску.".into());
            cx.notify();
            return;
        };
        let args = [self.path.display().to_string()];
        match hata_update::launch::start(&program, &args) {
            Ok(()) => cx.quit(),
            Err(e) => {
                self.updates.message = Some(format!("Не запустилася: {e}").into());
                cx.notify();
            }
        }
    }

    /// Keep the GitHub token that is on the clipboard. It is never shown.
    fn token_from_clipboard(&mut self, cx: &mut Context<Self>) {
        let text = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        self.updates.message = Some(match crate::updates::save_token(&text) {
            Ok(path) => format!("Токен збережено: {}", path.display()).into(),
            Err(e) => format!("Токен не збережено: {e}").into(),
        });
        cx.notify();
    }

    fn updates_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let updates = &self.updates;
        let idle = updates.busy.is_none();
        let small = |text: SharedString| div().text_xs().text_color(rgb(Theme::MUTED)).child(text);
        let mut section = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(small(format!("Ця версія: {}", hata_update::VERSION).into()))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        plain_button("updates-check", "Перевірити", idle)
                            .debug_selector(|| "updates-check".into())
                            .on_click(
                                cx.listener(|this, _: &ClickEvent, _, cx| this.check_updates(cx)),
                            ),
                    )
                    .child(
                        plain_button("updates-token", "Токен з буфера", true).on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.token_from_clipboard(cx)
                            }),
                        ),
                    ),
            );
        if let Some(busy) = &updates.busy {
            section = section.child(small(busy.clone()));
        }
        if let Some(message) = &updates.message {
            section = section.child(
                div()
                    .text_xs()
                    .text_color(rgb(Theme::WARN))
                    .child(message.clone()),
            );
        }
        if updates.checked && updates.rows.is_empty() {
            section = section.child(small("Релізів ще немає.".into()));
        }
        for (i, row) in updates.rows.iter().enumerate() {
            let label = format!("{} · {}", row.version, row.channel);
            let line = div()
                .flex()
                .justify_between()
                .items_center()
                .gap_2()
                .child(div().text_xs().text_color(rgb(Theme::TEXT)).child(label));
            let line = if row.current {
                line.child(small("поточна".into()))
            } else if row.installable || row.installed {
                let version = row.version.clone();
                let action = if row.installed {
                    "Вибрати"
                } else {
                    "Встановити"
                };
                line.child(
                    plain_button(("update-row", i), action, idle)
                        .debug_selector(move || format!("update-row-{i}"))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.install_version(version.clone(), cx)
                        })),
                )
            } else {
                line.child(small(row.why.clone().unwrap_or_default().into()))
            };
            section = section.child(line);
        }
        if let Some(version) = &updates.restart_into {
            section = section.child(
                plain_button("updates-restart", "Перезапустити", idle)
                    .debug_selector(|| "updates-restart".into())
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.restart_into_current(cx)),
                    ),
            );
            section = section.child(small(format!("Відкриє {version} з цим проєктом.").into()));
        }
        section
    }
}

impl Editor {
    /// Start in this view.
    pub fn show(&mut self, view: View) {
        self.view = view;
        self.changed();
    }

    fn toggle_view(&mut self, cx: &mut Context<Self>) {
        self.view = match self.view {
            View::Frame => View::House,
            View::House => View::Frame,
        };
        self.changed();
        cx.notify();
    }

    /// Roll the town's dice again: a command, so undo brings the old houses back.
    fn reroll(&mut self, cx: &mut Context<Self>) {
        let from = self.doc.seed();
        let to = from.wrapping_add(1);
        match self.doc.execute(hata_core::Command::Reseed { from, to }) {
            Ok(()) => self.message = Some(format!("Кубики перекинуто: seed {to}.").into()),
            Err(e) => self.message = Some(format!("Не перекинуто: {e}").into()),
        }
        self.doc_changed();
        cx.notify();
    }

    /// Where an export of this project goes: beside the project file, as `.schem`.
    fn export_path(&self) -> PathBuf {
        self.path.with_extension("schem")
    }

    /// Build the houses and write them as a Sponge v3 schematic beside the project.
    fn export(&mut self, cx: &mut Context<Self>) {
        let doc = &self.doc;
        let volume = self.builder.build(doc.town(), doc.style());
        let path = self.export_path();
        let written = hata_export::schem::Schematic::from_volume(
            &volume,
            hata_export::schem::DEFAULT_DATA_VERSION,
        )
        .map_err(|e| e.to_string())
        .and_then(|s| {
            std::fs::write(&path, s.write(hata_export::schem::Format::V3))
                .map_err(|e| e.to_string())
        });
        self.message = Some(match written {
            Ok(()) => format!("Експортовано {} блоків: {}", volume.len(), path.display()).into(),
            Err(e) => format!("Не експортовано: {e}").into(),
        });
        cx.notify();
    }

    /// The addition brushes, one button each, the chosen one lit.
    fn additions_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut row = div().flex().gap_1();
        for (kind, id, key) in [
            (Addition::Porch, "tool-porch", "G"),
            (Addition::Awning, "tool-awning", "N"),
            (Addition::Stairs, "tool-stairs", "S"),
        ] {
            let active = self.brush == Brush::Add(kind);
            let (bg, fg) = if active {
                (Theme::ADD, Theme::ON_ACCENT)
            } else {
                (Theme::BUTTON, Theme::TEXT)
            };
            let label: SharedString = format!("{} {key}", addition_name(kind)).into();
            row = row.child(
                div()
                    .id(id)
                    .debug_selector(move || id.into())
                    .flex_1()
                    .flex()
                    .justify_center()
                    .py_1p5()
                    .rounded_md()
                    .cursor_pointer()
                    .bg(rgb(bg))
                    .text_color(rgb(fg))
                    .text_xs()
                    .child(label)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.set_brush(Brush::Add(kind), cx)
                    })),
            );
        }
        row
    }

    /// The brush's size: one button for each radius, the current one lit.
    fn radius_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut row = div().flex().gap_1().items_center().child(
            div()
                .text_xs()
                .text_color(rgb(Theme::MUTED))
                .child("Розмір"),
        );
        for r in 1..=hata_core::MAX_RADIUS {
            let side = 2 * r - 1;
            let label: SharedString = format!("{side}×{side}").into();
            let active = self.radius == r;
            let (bg, fg) = if active {
                (Theme::BUILD, Theme::ON_ACCENT)
            } else {
                (Theme::BUTTON, Theme::TEXT)
            };
            row = row.child(
                div()
                    .id(("radius", r as usize))
                    .debug_selector(move || format!("radius-{r}"))
                    .flex_1()
                    .flex()
                    .justify_center()
                    .py_1()
                    .rounded_md()
                    .cursor_pointer()
                    .bg(rgb(bg))
                    .text_color(rgb(fg))
                    .text_xs()
                    .child(label)
                    .on_click(
                        cx.listener(move |this, _: &ClickEvent, _, cx| this.set_radius(r, cx)),
                    ),
            );
        }
        row
    }

    fn view_section(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                tool_button(
                    "view-frame",
                    "Каркас",
                    "V",
                    self.view == View::Frame,
                    Theme::BUILD,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    if this.view != View::Frame {
                        this.toggle_view(cx)
                    }
                })),
            )
            .child(
                tool_button(
                    "view-house",
                    "Будинок",
                    "V",
                    self.view == View::House,
                    Theme::BUILD,
                )
                .debug_selector(|| "view-house".into())
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    if this.view != View::House {
                        this.toggle_view(cx)
                    }
                })),
            )
            .child(
                plain_button("reroll", "Перекинути кубики", true)
                    .debug_selector(|| "reroll".into())
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.reroll(cx))),
            )
            .child(
                plain_button("export", "Експорт .schem", true)
                    .debug_selector(|| "export".into())
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.export(cx))),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(Theme::MUTED))
                    .child(self.looks_from.clone()),
            )
    }
}

/// An addition as the panel names it.
fn addition_name(kind: Addition) -> &'static str {
    match kind {
        Addition::Porch => "Ґанок",
        Addition::Awning => "Навіс",
        Addition::Stairs => "Сходи",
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

fn plain_button(
    id: impl Into<gpui::ElementId>,
    label: &'static str,
    enabled: bool,
) -> Stateful<gpui::Div> {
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
            .on_action(cx.listener(|this, _: &ToolDice, _, cx| this.set_brush(Brush::Dice, cx)))
            .on_action(cx.listener(|this, _: &ToolPorch, _, cx| {
                this.set_brush(Brush::Add(Addition::Porch), cx)
            }))
            .on_action(cx.listener(|this, _: &ToolAwning, _, cx| {
                this.set_brush(Brush::Add(Addition::Awning), cx)
            }))
            .on_action(cx.listener(|this, _: &ToolStairs, _, cx| {
                this.set_brush(Brush::Add(Addition::Stairs), cx)
            }))
            .on_action(
                cx.listener(|this, _: &BrushBigger, _, cx| this.set_radius(this.radius + 1, cx)),
            )
            .on_action(cx.listener(|this, _: &BrushSmaller, _, cx| {
                this.set_radius(this.radius.saturating_sub(1), cx)
            }))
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
            .on_action(cx.listener(|this, _: &ToggleView, _, cx| this.toggle_view(cx)))
            .on_action(cx.listener(|this, _: &Reroll, _, cx| this.reroll(cx)))
            .on_action(cx.listener(|this, _: &Export, _, cx| this.export(cx)))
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
        assert_eq!(
            editor.read_with(cx, |e, _| e.brush),
            Brush::Paint(Tool::Erase)
        );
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

    /// Run the window until `done` holds for the editor; background work runs meanwhile.
    fn wait_until(
        editor: &Entity<Editor>,
        cx: &mut VisualTestContext,
        done: impl Fn(&Editor) -> bool,
    ) {
        for _ in 0..500 {
            cx.run_until_parked();
            if editor.read_with(cx, |e, _| done(e)) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the editor never reached the expected state");
    }

    fn click_on(cx: &mut VisualTestContext, selector: &'static str) {
        draw(cx);
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("no element {selector}"));
        let at = bounds.center();
        cx.simulate_mouse_move(at, None, Modifiers::default());
        cx.simulate_click(at, Modifiers::default());
    }

    #[test]
    fn the_updates_section_lists_installs_and_chooses_any_version_through_clicks() {
        use hata_update::store::Store;
        use hata_update::testing::{FakeGitHub, KEY, Planted, REPO};
        let fake =
            FakeGitHub::start(&[Planted::new("0.1.0-alpha.1"), Planted::new("0.1.0-alpha.2")]);
        let data = std::env::temp_dir().join(format!("hata-editor-updates-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let place = crate::updates::Place {
            api: fake.api.clone(),
            repo: REPO.into(),
            data: Some(data.clone()),
            keys: Some(vec![KEY.into()]),
        };
        let mut app = TestAppContext::single();
        app.update(bind_keys);
        let project = data.join("project.json");
        let (editor, cx) = app.add_window_view(move |window, cx| {
            let mut editor = Editor::new(project, None, window, cx);
            editor.updates.place = place;
            editor
        });
        let version = |s: &str| semver::Version::parse(s).unwrap();

        click_on(cx, "updates-check");
        wait_until(&editor, cx, |e| {
            e.updates.checked && e.updates.busy.is_none()
        });
        let rows = editor.read_with(cx, |e, _| e.updates.rows.clone());
        let listed: Vec<String> = rows.iter().map(|r| r.version.to_string()).collect();
        assert_eq!(listed, ["0.1.0-alpha.2", "0.1.0-alpha.1"]);
        assert!(
            rows.iter()
                .all(|r| r.installable && !r.installed && !r.current)
        );

        // Any alpha, not only the newest: the older one, second in the list.
        click_on(cx, "update-row-1");
        wait_until(&editor, cx, |e| {
            e.updates.busy.is_none() && e.updates.restart_into.is_some()
        });
        let store = Store::existing(data.clone()).expect("a store was made");
        assert_eq!(store.current(), Some(version("0.1.0-alpha.1")));
        let program = store.run_path(&version("0.1.0-alpha.1")).unwrap();
        assert_eq!(
            std::fs::read_to_string(program).unwrap(),
            "editor 0.1.0-alpha.1"
        );
        draw(cx);
        assert!(
            cx.debug_bounds("updates-restart").is_some(),
            "no restart offered"
        );
        let rows = editor.read_with(cx, |e, _| e.updates.rows.clone());
        assert!(rows[1].current && rows[1].installed && !rows[0].installed);

        // The newer one next; the older stays installed for going back.
        click_on(cx, "update-row-0");
        wait_until(&editor, cx, |e| {
            e.updates.busy.is_none() && e.updates.restart_into == Some(version("0.1.0-alpha.2"))
        });
        assert_eq!(store.current(), Some(version("0.1.0-alpha.2")));
        assert!(store.run_path(&version("0.1.0-alpha.1")).is_some());
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn the_house_view_the_dice_and_the_export_work_from_the_window() {
        let dir = std::env::temp_dir().join(format!("hata-editor-export-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let project = dir.join("town.json");
        let mut app = TestAppContext::single();
        app.update(bind_keys);
        let (editor, cx) = app.add_window_view({
            let project = project.clone();
            |window, cx| Editor::new(project, None, window, cx)
        });
        draw(cx);
        let at = pixel(&editor, cx, ground(0, 0));
        click(cx, at);
        assert_eq!(modules(&editor, cx), vec![Cell::new(0, 0, 0)]);

        cx.simulate_keystrokes("v");
        assert_eq!(editor.read_with(cx, |e, _| e.view), View::House);
        draw(cx); // the house view renders without trouble

        click_on(cx, "reroll");
        assert_eq!(editor.read_with(cx, |e, _| e.doc.seed()), 1);
        cx.simulate_keystrokes("ctrl-z");
        assert_eq!(
            editor.read_with(cx, |e, _| e.doc.seed()),
            0,
            "a reroll is undone like any edit"
        );

        click_on(cx, "export");
        let file = std::fs::read(dir.join("town.schem")).expect("the export was written");
        let back = hata_export::schem::Schematic::read(&file).unwrap();
        let built = editor.read_with(cx, |e, _| {
            hata_gen::build(e.doc.plan(), e.doc.style(), e.doc.seed())
        });
        assert_eq!(back.solid().count(), built.len());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_dice_brush_rolls_one_house_again_and_undo_brings_it_back() {
        let path =
            std::env::temp_dir().join(format!("hata-editor-dice-{}.json", std::process::id()));
        let mut app = TestAppContext::single();
        app.update(bind_keys);
        let (editor, cx) = app.add_window_view({
            let path = path.clone();
            |window, cx| Editor::new(path, None, window, cx)
        });
        draw(cx);
        // Two houses: one of two modules, one lone module apart from it.
        for (x, z) in [(0, 0), (1, 0), (4, 0)] {
            let at = pixel(&editor, cx, ground(x, z));
            click(cx, at);
        }
        assert_eq!(modules(&editor, cx).len(), 3);
        let blocks = |editor: &Entity<Editor>, cx: &mut VisualTestContext| {
            editor.read_with(cx, |e, _| {
                let d = &e.doc;
                hata_gen::build_town(d.town(), d.style())
            })
        };
        let part = |v: &hata_gen::Volume, second: bool| -> Vec<([i32; 3], String)> {
            v.iter()
                .filter(|(q, _)| (q[0] >= 21) == second)
                .map(|(q, b)| (q, b.to_owned()))
                .collect()
        };
        let before = blocks(&editor, cx);

        click_on(cx, "tool-dice");
        assert_eq!(editor.read_with(cx, |e, _| e.brush), Brush::Dice);
        draw(cx);
        // Over the second module of the first house, the whole house is shown.
        let over = pixel(&editor, cx, Vec3::new(10.5, 3.5, 3.5));
        cx.simulate_mouse_move(over, None, Modifiers::default());
        assert_eq!(
            editor.read_with(cx, |e, _| e.ghost.clone()),
            vec![
                Ghost::Dice(Cell::new(0, 0, 0)),
                Ghost::Dice(Cell::new(1, 0, 0))
            ]
        );
        click(cx, over);
        assert_eq!(
            editor.read_with(cx, |e, _| e.doc.history().last().cloned()),
            Some(hata_core::Command::Reroll {
                cell: Cell::new(1, 0, 0),
                from: 0,
                to: 1
            })
        );
        assert_eq!(modules(&editor, cx).len(), 3, "the dice build nothing");
        let after = blocks(&editor, cx);
        assert_ne!(
            part(&after, false),
            part(&before, false),
            "the house did not change"
        );
        assert_eq!(
            part(&after, true),
            part(&before, true),
            "the other house changed"
        );

        cx.simulate_keystrokes("ctrl-z");
        assert_eq!(
            blocks(&editor, cx),
            before,
            "undo brings the old house back"
        );
        cx.simulate_keystrokes("b 3");
        assert_eq!(editor.read_with(cx, |e, _| e.brush), Brush::Dice);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_wider_brush_builds_a_square_in_one_click_and_one_undo() {
        let path =
            std::env::temp_dir().join(format!("hata-editor-radius-{}.json", std::process::id()));
        let mut app = TestAppContext::single();
        app.update(bind_keys);
        let (editor, cx) = app.add_window_view({
            let path = path.clone();
            |window, cx| Editor::new(path, None, window, cx)
        });
        draw(cx);
        cx.simulate_keystrokes("]");
        assert_eq!(editor.read_with(cx, |e, _| e.radius), 2);
        cx.simulate_keystrokes("] ] ]");
        assert_eq!(
            editor.read_with(cx, |e, _| e.radius),
            3,
            "no wider than 5 × 5"
        );
        cx.simulate_keystrokes("[");
        assert_eq!(editor.read_with(cx, |e, _| e.radius), 2);
        click_on(cx, "radius-1");
        assert_eq!(editor.read_with(cx, |e, _| e.radius), 1);
        click_on(cx, "radius-2");
        assert_eq!(editor.read_with(cx, |e, _| e.radius), 2);
        draw(cx);
        // Over the ground, the preview shows the whole square; a click builds it.
        let at = pixel(&editor, cx, ground(1, 1));
        cx.simulate_mouse_move(at, None, Modifiers::default());
        assert_eq!(editor.read_with(cx, |e, _| e.ghost.len()), 9);
        click(cx, at);
        let mut built = modules(&editor, cx);
        built.sort_by_key(|c| (c.x, c.z));
        let square: Vec<Cell> = (0..3)
            .flat_map(|x| (0..3).map(move |z| Cell::new(x, 0, z)))
            .collect();
        assert_eq!(built, square);
        cx.simulate_keystrokes("ctrl-z");
        assert!(modules(&editor, cx).is_empty(), "one click, one undo");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn the_addition_brushes_put_and_take_away_what_stands_against_a_wall() {
        let path =
            std::env::temp_dir().join(format!("hata-editor-additions-{}.json", std::process::id()));
        let mut app = TestAppContext::single();
        app.update(bind_keys);
        let (editor, cx) = app.add_window_view({
            let path = path.clone();
            |window, cx| Editor::new(path, None, window, cx)
        });
        draw(cx);
        let at = pixel(&editor, cx, ground(0, 0));
        click(cx, at);
        assert_eq!(modules(&editor, cx), vec![Cell::new(0, 0, 0)]);
        click_on(cx, "tool-porch");
        assert_eq!(
            editor.read_with(cx, |e, _| e.brush),
            Brush::Add(Addition::Porch)
        );
        draw(cx);
        // The middle of the module, a little up: the ray meets one of its walls.
        let wall = pixel(&editor, cx, Vec3::new(3.5, 2.0, 3.5));
        cx.simulate_mouse_move(wall, None, Modifiers::default());
        let ghost = editor.read_with(cx, |e, _| e.ghost.clone());
        let Some(&Ghost::Wall { cell, face, remove }) = ghost.first() else {
            panic!("no wall under the pointer: {ghost:?}");
        };
        assert_eq!(cell, Cell::new(0, 0, 0));
        assert!(!remove);
        let side = hata_core::Side::of(face).unwrap();
        click(cx, wall);
        let additions =
            |cx: &mut VisualTestContext| editor.read_with(cx, |e, _| e.doc.additions().clone());
        assert_eq!(additions(cx).get(&(cell, side)), Some(&Addition::Porch));
        // Over it again, the same brush offers to take it away; a click does.
        cx.simulate_mouse_move(wall, None, Modifiers::default());
        assert!(matches!(
            editor.read_with(cx, |e, _| e.ghost.first().copied()),
            Some(Ghost::Wall { remove: true, .. })
        ));
        click(cx, wall);
        assert!(additions(cx).is_empty());
        cx.simulate_keystrokes("ctrl-z");
        assert_eq!(additions(cx).get(&(cell, side)), Some(&Addition::Porch));
        // Stairs need a floor above: no preview, and a click is refused with a message.
        cx.simulate_keystrokes("s");
        assert_eq!(
            editor.read_with(cx, |e, _| e.brush),
            Brush::Add(Addition::Stairs)
        );
        cx.simulate_mouse_move(wall, None, Modifiers::default());
        assert!(editor.read_with(cx, |e, _| e.ghost.is_empty()));
        click(cx, wall);
        assert_eq!(additions(cx).len(), 1);
        assert!(
            editor
                .read_with(cx, |e, _| e.message.clone())
                .is_some_and(|m| m.starts_with("Не додано")),
        );
        let _ = std::fs::remove_file(&path);
    }
}

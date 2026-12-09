//! Spike: the frame view in WGPUI. The renderer is hata-render's own source, compiled here
//! against WGPUI's wgpu, and it draws into a `WgpuSurface` on WGPUI's device: no readback.
//!
//! `hata-spike-wgpui [project.json] [--bench FRAMES] [--blocks N]`: with `--bench` the camera
//! turns every frame and the spike prints frame timings as JSON, then quits.

#![allow(dead_code)]

#[path = "../../../crates/hata-render/src/camera.rs"]
mod camera;
mod gpu {
    include!(concat!(env!("OUT_DIR"), "/gpu.rs"));
}
#[path = "../../../crates/hata-render/src/scene.rs"]
mod scene;

pub use camera::Camera;
pub use gpu::{Image, RenderError, Renderer};
pub use scene::{Ghost, Instance, Scene, frame_scene};

use std::time::Instant;

use hata_core::{Document, Project, style};
use wgpui::{
    App, AppContext, Application, Bounds, Context, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, Render, WgpuSurfaceHandle, Window, WindowBounds, WindowOptions,
    div, prelude::*, px, rgb, size, wgpu_surface,
};

/// WGPUI composites surfaces as stored bytes into a non-sRGB swapchain: a plain format, and
/// the renderer encodes sRGB itself.
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

struct Bench {
    frames: usize,
    intervals: Vec<f64>,
    draws: Vec<f64>,
    last: Option<Instant>,
}

struct Spike {
    surface: WgpuSurfaceHandle,
    renderer: Renderer,
    device: wgpu::Device,
    scene: Option<Scene>,
    camera: Camera,
    drawn: Option<(Camera, u32, u32)>,
    drag: Option<Point<Pixels>>,
    bench: Option<Bench>,
    draw_ms: f64,
    label: String,
}

impl Spike {
    fn draw(&mut self) {
        if let Some(scene) = self.scene.take() {
            self.renderer.set_scene(&scene);
            self.drawn = None;
        }
        let Some((view, (w, h))) = self.surface.back_view_with_size() else { return };
        if self.drawn == Some((self.camera, w, h)) {
            return;
        }
        let started = Instant::now();
        if let Err(e) = self.renderer.draw_into(&view, &self.camera, 7.0, w, h) {
            eprintln!("draw: {e}");
            return;
        }
        if self.bench.is_some() {
            // Count the GPU's work too, not only the submission.
            let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        }
        self.draw_ms = started.elapsed().as_secs_f64() * 1000.0;
        self.surface.present();
        self.drawn = Some((self.camera, w, h));
    }
}

impl Render for Spike {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(bench) = &mut self.bench {
            let now = Instant::now();
            if let Some(last) = bench.last {
                bench.intervals.push(now.duration_since(last).as_secs_f64() * 1000.0);
                bench.draws.push(self.draw_ms);
            }
            bench.last = Some(now);
            self.camera.orbit(3.0, 0.0);
            if bench.intervals.len() >= bench.frames {
                report(bench, &self.label);
                cx.quit();
            }
        }
        self.draw();
        window.request_animation_frame();
        div()
            .size_full()
            .flex()
            .flex_row()
            .bg(rgb(0x1c2025))
            .text_color(rgb(0xe8e2d6))
            .child(
                div()
                    .w(px(260.))
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child("Hata · WGPUI spike")
                    .child(self.label.clone())
                    .child(format!("draw {:.2} ms", self.draw_ms)),
            )
            .child(
                div()
                    .flex_1()
                    .relative()
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, e: &MouseDownEvent, _, _| this.drag = Some(e.position)),
                    )
                    .on_mouse_up(
                        MouseButton::Right,
                        cx.listener(|this, _: &MouseUpEvent, _, _| this.drag = None),
                    )
                    .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                        if let Some(last) = this.drag {
                            let d = e.position - last;
                            this.camera.orbit(f32::from(d.x), f32::from(d.y));
                            this.drag = Some(e.position);
                            cx.notify();
                        }
                    }))
                    .child(wgpu_surface(self.surface.clone()).absolute().inset_0()),
            )
    }
}

fn report(bench: &Bench, label: &str) {
    let stats = |v: &[f64]| {
        let mut v = v.to_vec();
        v.sort_by(f64::total_cmp);
        let at = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
        (at(0.5), at(0.95))
    };
    let (im, ip) = stats(&bench.intervals);
    let (dm, dp) = stats(&bench.draws);
    println!(
        "{{\"ui\":\"wgpui\",\"scene\":\"{label}\",\"frames\":{},\"interval_median_ms\":{im:.2},\"interval_p95_ms\":{ip:.2},\"draw_median_ms\":{dm:.2},\"draw_p95_ms\":{dp:.2}}}",
        bench.intervals.len()
    );
}

fn option(args: &[String], flag: &str) -> Option<usize> {
    let i = args.iter().position(|a| a == flag)?;
    args.get(i + 1)?.parse().ok()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let bench = option(&args, "--bench").map(|frames| Bench { frames, intervals: vec![], draws: vec![], last: None });
    let blocks = option(&args, "--blocks");
    // The project: the one argument that is neither a flag nor a flag's value.
    let mut project = None;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        if arg.starts_with("--") {
            rest.next();
        } else {
            project = Some(arg.clone());
        }
    }
    Application::new().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
        let options = WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() };
        let opened = cx.open_window(options, move |window: &mut Window, cx: &mut App| {
            let gpu = cx.wgpu_gpu().expect("WGPUI renders with wgpu");
            let surface = window.create_wgpu_surface(1280, 800, FORMAT).expect("a wgpu surface");
            let renderer = Renderer::with_device(&gpu.adapter, gpu.device.clone(), gpu.queue.clone(), FORMAT);
            let (scene, camera, label) = match blocks {
                Some(n) => {
                    let (scene, camera) = scene::block_field(n);
                    (scene, camera, format!("{n} blocks"))
                }
                None => {
                    let doc = project
                        .as_ref()
                        .map(|p| {
                            let text = std::fs::read_to_string(p).expect("project file");
                            Document::from_project(&Project::from_json(&text).expect("project")).expect("replay")
                        })
                        .unwrap_or_else(|| Document::new(&style::MEDIEVAL));
                    let plan = doc.plan();
                    let scene = frame_scene(plan, doc.style(), &hata_gen::measure(plan), None);
                    let mut camera = Camera::default();
                    camera.frame(plan, doc.style());
                    (scene, camera, format!("{} modules", plan.len()))
                }
            };
            let label = format!("{label} · {}", renderer.adapter());
            cx.new(|_| Spike {
                surface,
                renderer,
                device: gpu.device.clone(),
                scene: Some(scene),
                camera,
                drawn: None,
                drag: None,
                bench,
                draw_ms: 0.0,
                label,
            })
        });
        if let Err(e) = opened {
            eprintln!("window: {e:#}");
            cx.quit();
        }
    });
}

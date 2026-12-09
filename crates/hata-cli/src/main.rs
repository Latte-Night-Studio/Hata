//! `hata-cli`: what the editor does, without a window. Every command prints one JSON object.
//!
//! ```text
//! hata-cli info <project.json>
//! hata-cli render <project.json> <out.png> [--size WxH] [--yaw DEG] [--pitch DEG]
//! hata-cli bench [--blocks N] [--size WxH] [--frames N]
//! ```

use std::time::Instant;

use anyhow::{Context, Result, bail};
use hata_core::{Document, Project};
use hata_render::{Camera, Instance, Renderer, Scene, frame_scene};
use serde_json::json;

const USAGE: &str = "usage:
  hata-cli info <project.json>
  hata-cli render <project.json> <out.png> [--size WxH] [--yaw DEG] [--pitch DEG]
  hata-cli bench [--blocks N] [--size WxH] [--frames N]";

fn open(path: &str) -> Result<Document> {
    let text = std::fs::read_to_string(path).with_context(|| format!("reading {path}"))?;
    let project = Project::from_json(&text).with_context(|| format!("reading {path}"))?;
    Document::from_project(&project).with_context(|| format!("replaying {path}"))
}

fn info(path: &str) -> Result<serde_json::Value> {
    let doc = open(path)?;
    let frames = hata_gen::measure(doc.plan());
    let levels = doc.plan().iter().map(|c| c.y + 1).max().unwrap_or(0);
    Ok(json!({
        "style": doc.style().id,
        "modules": doc.plan().len(),
        "top_modules": frames.iter().filter(|f| f.top).count(),
        "levels": levels,
        "commands": doc.history().len(),
    }))
}

/// The value after `flag` in `args`, parsed.
fn option<T: std::str::FromStr>(args: &[String], flag: &str) -> Result<Option<T>> {
    match args.iter().position(|a| a == flag) {
        None => Ok(None),
        Some(i) => {
            let value = args
                .get(i + 1)
                .with_context(|| format!("{flag} needs a value"))?;
            value
                .parse()
                .map(Some)
                .map_err(|_| anyhow::anyhow!("{flag}: cannot read {value:?}"))
        }
    }
}

/// `--size WxH`, or the default frame size.
fn size(args: &[String]) -> Result<(u32, u32)> {
    match option::<String>(args, "--size")? {
        None => Ok((1280, 800)),
        Some(s) => {
            let (w, h) = s.split_once('x').context("--size is WxH")?;
            Ok((
                w.parse().context("--size width")?,
                h.parse().context("--size height")?,
            ))
        }
    }
}

fn render(path: &str, out: &str, args: &[String]) -> Result<serde_json::Value> {
    let doc = open(path)?;
    let (width, height) = size(args)?;
    let mut camera = Camera::default();
    if let Some(yaw) = option::<f32>(args, "--yaw")? {
        camera.yaw = yaw.to_radians();
    }
    if let Some(pitch) = option::<f32>(args, "--pitch")? {
        camera.pitch = pitch.to_radians();
    }
    camera.frame(doc.plan(), doc.style());
    let frames = hata_gen::measure(doc.plan());
    let scene = frame_scene(doc.plan(), doc.style(), &frames, None);
    let mut renderer = Renderer::new()?;
    let started = Instant::now();
    let image = renderer.render(
        &scene,
        &camera,
        doc.style().module_width as f32,
        width,
        height,
    )?;
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    image::save_buffer(
        out,
        &image.to_rgba(),
        width,
        height,
        image::ExtendedColorType::Rgba8,
    )
    .with_context(|| format!("writing {out}"))?;
    Ok(json!({
        "out": out,
        "width": width,
        "height": height,
        "modules": doc.plan().len(),
        "parts": scene.opaque.len() + scene.translucent.len(),
        "adapter": renderer.adapter(),
        "samples": renderer.samples(),
        "render_ms": (ms * 10.0).round() / 10.0,
    }))
}

/// Milliseconds of `render` (draw and read back) for a field of `--blocks` unit cubes, the
/// camera turning a little every frame so nothing is reused. The first frame is not counted.
fn bench(args: &[String]) -> Result<serde_json::Value> {
    let blocks: usize = option(args, "--blocks")?.unwrap_or(100_000);
    let frames: usize = option(args, "--frames")?.unwrap_or(60).max(2);
    let (width, height) = size(args)?;
    let side = (blocks as f64).sqrt().ceil() as usize;
    let opaque = (0..blocks)
        .map(|i| {
            let (x, z) = ((i % side) as f32, (i / side) as f32);
            let shade = 0.3 + 0.5 * ((i * 7919) % 97) as f32 / 97.0;
            Instance::aabb(
                glam::Vec3::new(x * 1.25, 0.0, z * 1.25),
                glam::Vec3::ONE,
                [shade, 0.4, 0.8 - shade * 0.5, 1.0],
            )
        })
        .collect();
    let scene = Scene {
        opaque,
        translucent: vec![],
    };
    let centre = side as f32 * 1.25 * 0.5;
    let mut camera = Camera {
        target: glam::Vec3::new(centre, 0.0, centre),
        distance: side as f32 * 1.6,
        ..Camera::default()
    };
    let mut renderer = Renderer::new()?;
    let started = Instant::now();
    renderer.set_scene(&scene);
    let upload_ms = started.elapsed().as_secs_f64() * 1000.0;
    let mut ms = Vec::with_capacity(frames);
    for _ in 0..frames {
        camera.orbit(3.0, 0.0);
        let started = Instant::now();
        renderer.draw(&camera, 7.0, width, height)?;
        ms.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    let mut counted = ms[1..].to_vec();
    counted.sort_by(f64::total_cmp);
    let at = |q: f64| counted[((counted.len() - 1) as f64 * q).round() as usize];
    let round = |v: f64| (v * 100.0).round() / 100.0;
    Ok(json!({
        "blocks": blocks,
        "width": width,
        "height": height,
        "frames": counted.len(),
        "scene_upload_ms": round(upload_ms),
        "first_ms": round(ms[0]),
        "min_ms": round(counted[0]),
        "median_ms": round(at(0.5)),
        "p95_ms": round(at(0.95)),
        "adapter": renderer.adapter(),
        "samples": renderer.samples(),
        "build": if cfg!(debug_assertions) { "debug" } else { "release" },
    }))
}

fn run(args: &[String]) -> Result<serde_json::Value> {
    match args {
        [cmd, path] if cmd == "info" => info(path),
        [cmd, path, out, rest @ ..] if cmd == "render" => render(path, out, rest),
        [cmd, rest @ ..] if cmd == "bench" => bench(rest),
        _ => bail!("{USAGE}"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(value) => println!("{value}"),
        Err(e) => {
            println!("{}", json!({ "error": format!("{e:#}") }));
            std::process::exit(1);
        }
    }
}

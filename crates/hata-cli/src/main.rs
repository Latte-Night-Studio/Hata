//! `hata-cli`: what the editor does, without a window. Every command prints one JSON object.
//!
//! ```text
//! hata-cli info <project.json>
//! hata-cli render <project.json> <out.png> [--size WxH] [--yaw DEG] [--pitch DEG] [--house [--seed N]]
//! hata-cli bench [--blocks N] [--size WxH] [--frames N]
//! hata-cli update list | installed | install <VERSION> [--use] | use <VERSION> | token
//! hata-cli release-manifest <VERSION> <CHANNEL> <ID>:<PLATFORMS,…>:<FILE>:<RUN>…
//! ```

mod export;
mod update;

use std::time::Instant;

use anyhow::{Context, Result, bail};
use hata_core::{Document, Project};
use hata_render::{
    Camera, Renderer, Textures, block_field, block_scene, frame_scene, textured_block_scene,
};
use serde_json::json;

const USAGE: &str = "usage:
  hata-cli info <project.json>
  hata-cli render <project.json> <out.png> [--size WxH] [--yaw DEG] [--pitch DEG] [--house [--seed N]]
  hata-cli bench [--blocks N] [--size WxH] [--frames N]";

pub(crate) fn open(path: &str) -> Result<Document> {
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
        "houses": hata_gen::houses(doc.plan()).len(),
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
    let mut renderer = Renderer::new()?;
    let mut jar = None;
    let scene = if args.iter().any(|a| a == "--house") {
        let seed = option::<u64>(args, "--seed")?.unwrap_or(doc.seed());
        let town = hata_core::Town::new(
            doc.plan().clone(),
            seed,
            doc.rerolls().clone(),
            doc.additions().clone(),
        );
        let volume = hata_gen::build_town(&town, doc.style());
        if let Some((lo, hi)) = volume.bounds() {
            let v = |p: [i32; 3]| glam::Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32);
            camera.frame_box(v(lo), v(hi) + glam::Vec3::ONE);
        }
        // Minecraft's textures from the user's jar, unless told not to or there is none.
        let found = match option::<String>(args, "--jar")? {
            Some(path) => Some(hata_mc::ClientJar {
                path: path.into(),
                version: String::new(),
            }),
            None if args.iter().any(|a| a == "--no-textures") => None,
            None => hata_mc::find_client_jar(),
        };
        match found {
            Some(found) => {
                // Packs: every --pack in order (the first on top), else HATA_RESOURCE_PACKS.
                let mut packs: Vec<std::path::PathBuf> = args
                    .windows(2)
                    .filter(|w| w[0] == "--pack")
                    .map(|w| w[1].clone().into())
                    .collect();
                if packs.is_empty() {
                    packs = hata_mc::resource_packs();
                }
                let mut textures = Textures::open(&found, &packs)
                    .context("reading Minecraft's textures (the jar and the resource packs)")?;
                let scene = textured_block_scene(&volume, &mut textures);
                renderer.set_atlas(textures.atlas());
                jar = Some(found.path.display().to_string());
                scene
            }
            None => block_scene(&volume),
        }
    } else {
        let frames = hata_gen::measure(doc.plan());
        let rises = hata_gen::roof_rises(doc.town(), doc.style());
        frame_scene(doc.plan(), doc.style(), &frames, &rises, &[])
    };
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
        "textures": jar,
        "atlas_layers": renderer.atlas_layers(),
    }))
}

/// Milliseconds of `render` (draw and read back) for a field of `--blocks` unit cubes, the
/// camera turning a little every frame so nothing is reused. The first frame is not counted.
fn bench(args: &[String]) -> Result<serde_json::Value> {
    let blocks: usize = option(args, "--blocks")?.unwrap_or(100_000);
    let frames: usize = option(args, "--frames")?.unwrap_or(60).max(2);
    let (width, height) = size(args)?;
    let (scene, mut camera) = block_field(blocks);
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
        [cmd, path, out, rest @ ..] if cmd == "generate" => export::generate(path, out, rest),
        [cmd, rest @ ..] if cmd == "validate" => export::validate(rest),
        [cmd, rest @ ..] if cmd == "update" => update::update(rest),
        [cmd, rest @ ..] if cmd == "release-manifest" => update::release_manifest(rest),
        _ => bail!("{USAGE}{}{}", export::USAGE, update::USAGE),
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

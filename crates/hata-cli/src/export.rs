//! `hata-cli generate` and `hata-cli validate`: blocks out of a project, and every block state
//! checked against Minecraft's own report.

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};
use hata_core::{Cell, Plan, style};
use hata_export::schem::{Format, Schematic};
use hata_mc::{BlockReport, Verdict};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// Minecraft 26.3's data version (`world_version` in its client jar's `version.json`): what an
/// export says it was made for unless `--data-version` says otherwise.
pub const DEFAULT_DATA_VERSION: i32 = 5023;

pub const USAGE: &str = "
  hata-cli generate <project.json> <out.schem> [--seed N] [--format v2|v3] [--data-version N]
  hata-cli validate --blocks <blocks.json> [<file.schem>…] [--sweep SEEDS]";

fn value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    let i = args.iter().position(|a| a == flag)?;
    args.get(i + 1).map(String::as_str)
}

fn number<T: std::str::FromStr>(args: &[String], flag: &str, default: T) -> Result<T> {
    match value(args, flag) {
        None => Ok(default),
        Some(v) => v
            .parse()
            .map_err(|_| anyhow::anyhow!("{flag}: cannot read {v:?}")),
    }
}

pub fn generate(path: &str, out: &str, args: &[String]) -> Result<Value> {
    let doc = super::open(path)?;
    let seed: u64 = number(args, "--seed", 0)?;
    let data_version: i32 = number(args, "--data-version", DEFAULT_DATA_VERSION)?;
    let format = match value(args, "--format").unwrap_or("v3") {
        "v3" => Format::V3,
        "v2" => Format::V2,
        other => bail!("--format: {other:?} is not v2 or v3"),
    };
    let volume = hata_gen::build(doc.plan(), doc.style(), seed);
    let schematic = Schematic::from_volume(&volume, data_version)?;
    let bytes = schematic.write(format);
    std::fs::write(out, &bytes).with_context(|| format!("writing {out}"))?;
    let digest: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok(json!({
        "out": out,
        "format": format!("{format:?}").to_lowercase(),
        "data_version": data_version,
        "seed": seed,
        "houses": hata_gen::houses(doc.plan()).len(),
        "blocks": volume.len(),
        "size": schematic.size,
        "offset": schematic.offset,
        "palette": schematic.palette.len(),
        "sha256": digest,
    }))
}

/// Plans that between them use every part the builder makes: a lone module, a row, an L, a
/// stack, an overhang and houses close to each other.
fn sweep_plans() -> Vec<Plan> {
    let shapes: [&[(i32, i32, i32)]; 6] = [
        &[(0, 0, 0)],
        &[(0, 0, 0), (1, 0, 0), (2, 0, 0)],
        &[(0, 0, 0), (1, 0, 0), (0, 0, 1)],
        &[(0, 0, 0), (0, 1, 0), (1, 0, 0), (0, 2, 0)],
        &[(0, 0, 0), (0, 1, 0), (1, 1, 0)],
        &[(0, 0, 0), (2, 0, 0), (0, 0, 2), (2, 0, 2)],
    ];
    shapes
        .iter()
        .map(|s| s.iter().map(|&(x, y, z)| Cell::new(x, y, z)).collect())
        .collect()
}

pub fn validate(args: &[String]) -> Result<Value> {
    let blocks = value(args, "--blocks").context("validate needs --blocks <blocks.json>")?;
    let text = std::fs::read_to_string(blocks).with_context(|| format!("reading {blocks}"))?;
    let report = BlockReport::from_json(&text)?;
    // Every state seen, with where it came from.
    let mut states: BTreeMap<String, String> = BTreeMap::new();
    let mut files = Vec::new();
    let mut skip = false;
    for (i, arg) in args.iter().enumerate() {
        if skip || arg.starts_with("--") {
            skip = arg.starts_with("--");
            continue;
        }
        let _ = i;
        let bytes = std::fs::read(arg).with_context(|| format!("reading {arg}"))?;
        let schematic = Schematic::read(&bytes).with_context(|| format!("reading {arg}"))?;
        for state in &schematic.palette {
            states.entry(state.clone()).or_insert_with(|| arg.clone());
        }
        files.push(arg.clone());
    }
    let seeds: u64 = number(args, "--sweep", 0)?;
    for (p, plan) in sweep_plans().iter().enumerate() {
        for seed in 0..seeds {
            for (_, state) in hata_gen::build(plan, &style::MEDIEVAL, seed).iter() {
                states
                    .entry(state.to_owned())
                    .or_insert_with(|| format!("sweep plan {p} seed {seed}"));
            }
        }
    }
    if states.is_empty() {
        bail!("nothing to validate: give .schem files or --sweep SEEDS");
    }
    let (mut valid, mut partial, mut invalid) = (0, Vec::new(), Vec::new());
    for (state, from) in &states {
        match report.check(state) {
            Verdict::Valid => valid += 1,
            Verdict::Partial(missing) => {
                partial.push(json!({"state": state, "missing": missing, "from": from}))
            }
            Verdict::Invalid(why) => {
                invalid.push(json!({"state": state, "why": why, "from": from}))
            }
        }
    }
    let result = json!({
        "report_blocks": report.len(),
        "files": files,
        "sweep_seeds": seeds,
        "states": states.len(),
        "valid": valid,
        "partial": partial,
        "invalid": invalid,
    });
    if !result["invalid"].as_array().is_some_and(|a| a.is_empty()) {
        bail!("invalid block states: {}", result);
    }
    Ok(result)
}

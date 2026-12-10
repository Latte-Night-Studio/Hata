//! `hata-cli generate` and `hata-cli validate`: blocks out of a project, and every block state
//! checked against Minecraft's own report.

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};
use hata_core::{Cell, Plan, style};
use hata_export::schem::{DEFAULT_DATA_VERSION, Format, Schematic};
use hata_mc::{BlockReport, Verdict};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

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
    let seed: u64 = number(args, "--seed", doc.seed())?;
    let data_version: i32 = number(args, "--data-version", DEFAULT_DATA_VERSION)?;
    let format = match value(args, "--format").unwrap_or("v3") {
        "v3" => Format::V3,
        "v2" => Format::V2,
        other => bail!("--format: {other:?} is not v2 or v3"),
    };
    let town = hata_core::Town::new(
        doc.plan().clone(),
        seed,
        doc.rerolls().clone(),
        doc.additions().clone(),
    );
    let volume = hata_gen::build_town(&town, doc.style());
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

/// Towns that between them use every part the builder makes: a lone module, a row, an L, a
/// stack, an overhang, houses close to each other, and every addition on every side.
fn sweep_towns() -> Vec<hata_core::Town> {
    use hata_core::{Addition, Additions, Rerolls, Side, Town};
    let shapes: [&[(i32, i32, i32)]; 8] = [
        &[(0, 0, 0)],
        &[(0, 0, 0), (1, 0, 0), (2, 0, 0)],
        &[(0, 0, 0), (1, 0, 0), (0, 0, 1)],
        &[(0, 0, 0), (1, 0, 0), (2, 0, 0), (1, 0, 1), (1, 0, 2)],
        &[(1, 0, 0), (0, 0, 1), (1, 0, 1), (2, 0, 1), (1, 0, 2)],
        &[(0, 0, 0), (0, 1, 0), (1, 0, 0), (0, 2, 0)],
        &[(0, 0, 0), (0, 1, 0), (1, 1, 0)],
        &[(0, 0, 0), (2, 0, 0), (0, 0, 2), (2, 0, 2)],
    ];
    let plan_of =
        |s: &[(i32, i32, i32)]| -> Plan { s.iter().map(|&(x, y, z)| Cell::new(x, y, z)).collect() };
    let mut towns: Vec<Town> = shapes
        .iter()
        .map(|s| Town::new(plan_of(s), 0, Rerolls::new(), Additions::new()))
        .collect();
    // Two-storey houses with a porch, stairs and awnings, turned to each side in turn.
    for (i, side) in Side::ALL.into_iter().enumerate() {
        let next = Side::ALL[(i + 1) % 4];
        let across = Side::ALL[(i + 2) % 4];
        let cells = [(0, 0, 0), (0, 1, 0)];
        let additions: Additions = [
            ((Cell::new(0, 0, 0), side), Addition::Porch),
            ((Cell::new(0, 0, 0), next), Addition::Stairs),
            ((Cell::new(0, 1, 0), across), Addition::Awning),
            ((Cell::new(0, 0, 0), across), Addition::Awning),
        ]
        .into_iter()
        .collect();
        towns.push(Town::new(plan_of(&cells), 0, Rerolls::new(), additions));
    }
    towns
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
    for (p, town) in sweep_towns().iter().enumerate() {
        for seed in 0..seeds {
            let town = hata_core::Town::new(
                town.plan().clone(),
                seed,
                town.rerolls().clone(),
                town.additions().clone(),
            );
            for (_, state) in hata_gen::build_town(&town, &style::MEDIEVAL).iter() {
                states
                    .entry(state.to_owned())
                    .or_insert_with(|| format!("sweep town {p} seed {seed}"));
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

//! `hata-cli update …` and `hata-cli release-manifest …`: the updater without a window
//! (`docs/updates.md`).

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use hata_update::github::GitHub;
use hata_update::manifest::{self, Component, Manifest};
use hata_update::store::Store;
use hata_update::{Availability, Updater, token};
use semver::Version;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// The repository releases come from unless `--repo` says otherwise.
pub const DEFAULT_REPO: &str = "Latte-Night-Studio/Hata";

pub const USAGE: &str = "
  hata-cli update list [--repo OWNER/NAME] [--root DIR]
  hata-cli update installed [--root DIR]
  hata-cli update install <VERSION> [--use] [--repo OWNER/NAME] [--root DIR]
  hata-cli update use <VERSION> [--root DIR]
  hata-cli update token            (reads the token from standard input and keeps it)
  hata-cli release-manifest <VERSION> <CHANNEL> <ID>:<PLATFORMS,…>:<FILE>:<RUN>… [--notes TEXT] [--published RFC3339]";

/// The value after `flag`, and the arguments without the pair.
fn take(args: &mut Vec<String>, flag: &str) -> Result<Option<String>> {
    let Some(i) = args.iter().position(|a| a == flag) else {
        return Ok(None);
    };
    if i + 1 >= args.len() {
        bail!("{flag} needs a value");
    }
    let value = args.remove(i + 1);
    args.remove(i);
    Ok(Some(value))
}

fn store(args: &mut Vec<String>) -> Result<Store> {
    let root = match take(args, "--root")? {
        Some(root) => PathBuf::from(root),
        None => token::data_dir().context("no data folder on this system; pass --root")?,
    };
    Store::open(&root).with_context(|| format!("opening {}", root.display()))
}

fn updater(args: &mut Vec<String>) -> Result<Updater> {
    let repo = take(args, "--repo")?.unwrap_or_else(|| DEFAULT_REPO.to_owned());
    let store = store(args)?;
    Ok(Updater::new(GitHub::new(&repo, token::find()), store))
}

fn version(text: &str) -> Result<Version> {
    Version::parse(text.trim_start_matches('v'))
        .with_context(|| format!("{text:?} is not a version"))
}

pub fn update(args: &[String]) -> Result<Value> {
    let mut args = args.to_vec();
    let command = if args.is_empty() {
        String::new()
    } else {
        args.remove(0)
    };
    match command.as_str() {
        "list" => {
            let updater = updater(&mut args)?;
            let list = updater.list()?;
            let releases: Vec<Value> = list
                .iter()
                .map(|a| {
                    let (availability, why) = match &a.availability {
                        Availability::Ready(_) => ("ready", None),
                        Availability::NoBuild => ("no_build", None),
                        Availability::NeedsNewerClient(w) => ("needs_newer_client", Some(w)),
                        Availability::Unreadable(w) => ("unreadable", Some(w)),
                    };
                    json!({
                        "version": a.version.to_string(),
                        "prerelease": a.prerelease,
                        "channel": a.channel,
                        "published": a.published,
                        "notes": a.notes,
                        "availability": availability,
                        "why": why,
                        "installed": a.installed,
                        "current": a.current,
                    })
                })
                .collect();
            Ok(json!({
                "repo": updater.github.repo(),
                "token": updater.github.has_token(),
                "this_version": hata_update::VERSION,
                "releases": releases,
            }))
        }
        "installed" => {
            let store = store(&mut args)?;
            let current = store.current();
            let installed: Vec<Value> = store
                .installed()
                .into_iter()
                .map(|i| {
                    json!({
                        "version": i.record.version.to_string(),
                        "health": format!("{:?}", i.health).to_lowercase(),
                        "current": current.as_ref() == Some(&i.record.version),
                        "asset": i.record.asset,
                        "sha256": i.record.sha256,
                    })
                })
                .collect();
            Ok(json!({ "root": store.root(), "installed": installed }))
        }
        "install" => {
            let make_current = args
                .iter()
                .position(|a| a == "--use")
                .map(|i| args.remove(i))
                .is_some();
            let updater = updater(&mut args)?;
            let [wanted] = args.as_slice() else {
                bail!("update install takes one version")
            };
            let wanted = version(wanted)?;
            let installed = updater.install(&wanted)?;
            if make_current {
                updater.store.set_current(&wanted)?;
            }
            Ok(json!({
                "installed": wanted.to_string(),
                "health": format!("{:?}", installed.health).to_lowercase(),
                "current": updater.store.current().map(|v| v.to_string()),
                "run": updater.store.run_path(&wanted),
            }))
        }
        "use" => {
            let store = store(&mut args)?;
            let [wanted] = args.as_slice() else {
                bail!("update use takes one version")
            };
            let wanted = version(wanted)?;
            store.set_current(&wanted)?;
            Ok(json!({ "current": wanted.to_string(), "run": store.run_path(&wanted) }))
        }
        "token" => {
            let mut line = String::new();
            std::io::stdin()
                .read_line(&mut line)
                .context("reading the token")?;
            let token = token::Token::new(&line).context("the token is empty")?;
            let path = token::save(&token)?;
            Ok(json!({ "saved": path }))
        }
        _ => bail!("usage:{USAGE}"),
    }
}

/// Install `file` the way every client will, into a throwaway store: the archive must be one
/// the client unpacks, keep every entry inside its folder, and hold `run`.
fn check_like_a_client(
    release: &Version,
    asset: &str,
    digest: &str,
    run: &str,
    file: &std::path::Path,
) -> Result<()> {
    let scratch = std::env::temp_dir().join(format!("hata-release-check-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    let store = Store::open(&scratch)?;
    let record = hata_update::store::Record {
        version: release.clone(),
        asset: asset.to_owned(),
        sha256: digest.to_owned(),
        run: run.to_owned(),
    };
    let checked = store.install_zip(record, file);
    let _ = std::fs::remove_dir_all(&scratch);
    checked.with_context(|| format!("{asset} would not install"))?;
    Ok(())
}

/// Build a release manifest from finished files: sizes and digests are computed here, so the
/// manifest cannot disagree with the files it describes, and each file is installed into a
/// throwaway store first, so a release cannot carry an archive its clients would refuse.
pub fn release_manifest(args: &[String]) -> Result<Value> {
    let mut args = args.to_vec();
    let notes = take(&mut args, "--notes")?;
    let published = take(&mut args, "--published")?;
    let [release, channel, parts @ ..] = args.as_slice() else {
        bail!("usage:{USAGE}")
    };
    if parts.is_empty() {
        bail!("a release needs at least one component");
    }
    let release = version(release)?;
    let mut components = Vec::new();
    for part in parts {
        let fields: Vec<&str> = part.splitn(4, ':').collect();
        let [id, platforms, file, run] = fields.as_slice() else {
            bail!("{part:?}: expected ID:PLATFORMS:FILE:RUN");
        };
        let path = PathBuf::from(file);
        let bytes = std::fs::read(&path).with_context(|| format!("reading {file}"))?;
        let asset = path
            .file_name()
            .context("a file name")?
            .to_string_lossy()
            .into_owned();
        let digest: String = Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        check_like_a_client(&release, &asset, &digest, run, &path)?;
        components.push(Component {
            id: id.to_string(),
            platforms: platforms.split(',').map(str::to_owned).collect(),
            asset,
            size: bytes.len() as u64,
            sha256: Some(digest),
            archive: "zip".to_owned(),
            run: run.to_string(),
        });
    }
    let manifest = Manifest {
        format: manifest::FORMAT.to_owned(),
        version: manifest::VERSION,
        channel: channel.to_string(),
        published,
        notes,
        components,
        release,
    };
    // What the client will read must read back to the same thing.
    let text = serde_json::to_string_pretty(&manifest)?;
    assert_eq!(
        Manifest::from_json(&text)?,
        manifest,
        "a manifest reads back as written"
    );
    Ok(serde_json::to_value(manifest)?)
}

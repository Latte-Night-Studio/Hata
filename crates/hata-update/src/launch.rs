//! Every copy of the editor is a launcher: it hands the start over to the current version
//! (`docs/updates.md`, «Розкладка на диску»).

use std::path::{Path, PathBuf};

use semver::Version;

use crate::store::Store;

/// Set for a copy started by another copy, so it does not forward again.
pub const LAUNCHED_ENV: &str = "HATA_LAUNCHED";
/// The argument that keeps a copy from forwarding.
pub const HERE_FLAG: &str = "--here";

/// What a copy does at start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Run this copy.
    Here,
    /// Start this program, the current version, instead.
    Forward(PathBuf),
}

/// Decide for a copy of `version` running from `exe`. It forwards only to a different version
/// that is current and whole on disk, and never when it was started by another copy or told to
/// stay.
pub fn decide(
    store: Option<&Store>,
    version: &Version,
    exe: &Path,
    launched: bool,
    here: bool,
) -> Decision {
    if launched || here {
        return Decision::Here;
    }
    let Some(store) = store else {
        return Decision::Here;
    };
    let Some(current) = store.current() else {
        return Decision::Here;
    };
    if &current == version {
        return Decision::Here;
    }
    let Some(run) = store.run_path(&current) else {
        return Decision::Here;
    };
    let same = |a: &Path, b: &Path| match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    };
    if same(&run, exe) {
        Decision::Here
    } else {
        Decision::Forward(run)
    }
}

/// The decision for this process: its version, its executable, its environment and arguments,
/// and the store in Hata's data folder if there is one (none is created).
pub fn decide_for_this_process(version: &Version, args: &[String]) -> Decision {
    let launched = std::env::var_os(LAUNCHED_ENV).is_some();
    let here = args.iter().any(|a| a == HERE_FLAG);
    let store = crate::token::data_dir().and_then(Store::existing);
    let exe = std::env::current_exe().unwrap_or_default();
    decide(store.as_ref(), version, &exe, launched, here)
}

/// Start `program` with `args` as a forwarded copy and wait; its exit code, or 1.
pub fn forward(program: &Path, args: &[String]) -> i32 {
    match std::process::Command::new(program)
        .args(args)
        .env(LAUNCHED_ENV, "1")
        .status()
    {
        Ok(status) => status.code().unwrap_or(1),
        Err(e) => {
            eprintln!("hata: cannot start {}: {e}", program.display());
            1
        }
    }
}

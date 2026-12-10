//! R-LOOK-LOCAL: Mojang's files are read on the user's machine while Hata runs and are never
//! part of the repository: no textures, sounds, pack files, jars, `assets/minecraft/` paths or
//! the game's generated reports. CI runs this on every push.

use std::process::Command;

/// Whether a tracked path looks like something taken from the game.
fn mojang_like(path: &str) -> bool {
    let p = path.replace('\\', "/").to_ascii_lowercase();
    [".png", ".ogg", ".mcmeta", ".jar", ".nbt", ".mca"]
        .iter()
        .any(|ext| p.ends_with(ext))
        || p.contains("assets/minecraft/")
        || p.contains("/reports/")
}

#[test]
fn the_rule_knows_the_game_s_files_from_ours() {
    for theirs in [
        "assets/minecraft/textures/block/stone.png",
        // Each kind on its own, outside `assets/minecraft/`, so each part of the rule counts.
        "pictures/stone.png",
        "structures/house.nbt",
        "x/minecraft-26.3-client.jar",
        "sounds/door.ogg",
        "pack.mcmeta",
        "old/lab/out/mc-reports-26.3/reports/blocks.json",
        "assets/minecraft/models/block/cube.json",
        "region/r.0.0.mca",
    ] {
        assert!(mojang_like(theirs), "{theirs}");
    }
    for ours in [
        "crates/hata-mc/tests/data/blocks-sample.json",
        "crates/hata-render/src/scene.wgsl",
        "docs/building.md",
        "Cargo.lock",
    ] {
        assert!(!mojang_like(ours), "{ours}");
    }
}

#[test]
fn no_tracked_file_is_the_game_s() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let out = Command::new("git")
        .args(["ls-files", "-z"])
        .current_dir(root)
        .output()
        .expect("git runs");
    assert!(out.status.success(), "git ls-files failed");
    let files = String::from_utf8(out.stdout).expect("UTF-8 paths");
    let tracked: Vec<&str> = files.split('\0').filter(|f| !f.is_empty()).collect();
    assert!(tracked.len() > 50, "only {} tracked files", tracked.len());
    let found: Vec<&&str> = tracked.iter().filter(|f| mojang_like(f)).collect();
    assert!(found.is_empty(), "Mojang-like files tracked: {found:?}");
}

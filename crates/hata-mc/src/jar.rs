//! Finding the Minecraft client jar the user already has. Its textures and models are read from
//! there while Hata runs and never copied into the repository or a release (`CONCEPT.md`).

use std::path::{Path, PathBuf};

/// A client jar found on this machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientJar {
    pub path: PathBuf,
    /// The game version, from where the launcher keeps the jar.
    pub version: String,
}

/// The variable that names a jar to use instead of searching.
pub const JAR_VARIABLE: &str = "HATA_MINECRAFT_JAR";

/// The variable that names resource packs to lay over the jar (zips or folders), separated as
/// the system separates paths (`:` on Linux, `;` on Windows), the first one on top.
pub const PACKS_VARIABLE: &str = "HATA_RESOURCE_PACKS";

/// The resource packs `HATA_RESOURCE_PACKS` names, the first on top.
pub fn resource_packs() -> Vec<PathBuf> {
    packs_from(std::env::var_os(PACKS_VARIABLE))
}

/// The packs named by a value of `HATA_RESOURCE_PACKS`; empty entries are skipped.
pub fn packs_from(variable: Option<std::ffi::OsString>) -> Vec<PathBuf> {
    variable
        .map(|v| {
            std::env::split_paths(&v)
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// The client jar to read: the one `HATA_MINECRAFT_JAR` names when it is set (none when that is
/// not a file, so `HATA_MINECRAFT_JAR=none` keeps the colours), else the newest release among
/// the jars of Prism Launcher and of the official launcher.
pub fn find_client_jar() -> Option<ClientJar> {
    choose_jar(
        std::env::var_os(JAR_VARIABLE).map(PathBuf::from),
        &launcher_roots(),
    )
}

/// The jar [`find_client_jar`] picks, given the value of `HATA_MINECRAFT_JAR` and the launcher
/// folders: a set variable decides alone (a file is used, anything else means no jar, so the
/// view keeps its colours); unset, the newest release under the launchers.
pub fn choose_jar(variable: Option<PathBuf>, launchers: &[Launcher]) -> Option<ClientJar> {
    if let Some(path) = variable {
        let version = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        return path.is_file().then_some(ClientJar { path, version });
    }
    newest(launchers)
}

/// Where the launchers keep their files on this machine.
fn launcher_roots() -> Vec<Launcher> {
    let mut roots = Vec::new();
    let env = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let home = env("HOME").or_else(|| env("USERPROFILE"));
    if let Some(appdata) = env("APPDATA") {
        roots.push(Launcher::Prism(appdata.join("PrismLauncher")));
        roots.push(Launcher::Official(appdata.join(".minecraft")));
    }
    let data = env("XDG_DATA_HOME").or_else(|| home.as_ref().map(|h| h.join(".local/share")));
    if let Some(data) = data {
        roots.push(Launcher::Prism(data.join("PrismLauncher")));
    }
    if let Some(home) = home {
        roots.push(Launcher::Prism(home.join(
            ".var/app/org.prismlauncher.PrismLauncher/data/PrismLauncher",
        )));
        roots.push(Launcher::Official(home.join(".minecraft")));
        roots.push(Launcher::Official(
            home.join("Library/Application Support/minecraft"),
        ));
    }
    roots
}

/// A launcher's folder, and so how it lays out its jars.
#[derive(Clone, Debug)]
pub enum Launcher {
    /// `libraries/com/mojang/minecraft/<v>/minecraft-<v>-client.jar`
    Prism(PathBuf),
    /// `versions/<v>/<v>.jar`
    Official(PathBuf),
}

/// The newest release jar under these launcher folders.
pub fn newest(launchers: &[Launcher]) -> Option<ClientJar> {
    let mut found: Vec<ClientJar> = Vec::new();
    for launcher in launchers {
        let (dir, jar): (PathBuf, fn(&Path, &str) -> PathBuf) = match launcher {
            Launcher::Prism(root) => (root.join("libraries/com/mojang/minecraft"), |d, v| {
                d.join(v).join(format!("minecraft-{v}-client.jar"))
            }),
            Launcher::Official(root) => (root.join("versions"), |d, v| {
                d.join(v).join(format!("{v}.jar"))
            }),
        };
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let version = entry.file_name().to_string_lossy().into_owned();
            let path = jar(&dir, &version);
            if release(&version).is_some() && path.is_file() {
                found.push(ClientJar { path, version });
            }
        }
    }
    found.sort_by_key(|j| release(&j.version));
    found.pop()
}

/// The numbers of a release version (`26.3`, `1.21.1`); `None` for snapshots, pre-releases
/// and modded names, which are not chosen on their own.
pub fn release(version: &str) -> Option<Vec<u32>> {
    version.split('.').map(|part| part.parse().ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_release_wins_and_snapshots_are_skipped() {
        let root = std::env::temp_dir().join(format!("hata-jar-search-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let prism = root.join("prism");
        let official = root.join("official");
        for v in ["1.21.1", "26.2", "26.4-snapshot-1"] {
            let dir = prism.join("libraries/com/mojang/minecraft").join(v);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join(format!("minecraft-{v}-client.jar")), b"jar").unwrap();
        }
        let dir = official.join("versions/26.3");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("26.3.jar"), b"jar").unwrap();
        // A version folder without its jar does not count.
        std::fs::create_dir_all(official.join("versions/27.1")).unwrap();
        let found = newest(&[
            Launcher::Prism(prism.clone()),
            Launcher::Official(official.clone()),
        ])
        .unwrap();
        assert_eq!(found.version, "26.3");
        assert_eq!(found.path, dir.join("26.3.jar"));
        assert_eq!(
            newest(&[Launcher::Prism(prism)]).unwrap().version,
            "26.2",
            "26.2 is newer than 1.21.1"
        );
        assert!(newest(&[Launcher::Official(root.join("nowhere"))]).is_none());
        // R-LOOK-JAR, R-LOOK-FALLBACK: the variable decides alone when it is set.
        let launchers = [Launcher::Official(official.clone())];
        let own = root.join("own.jar");
        std::fs::write(&own, b"jar").unwrap();
        assert_eq!(choose_jar(Some(own.clone()), &launchers).unwrap().path, own);
        assert_eq!(
            choose_jar(Some("none".into()), &launchers),
            None,
            "not a file: colours, not a search"
        );
        assert_eq!(choose_jar(None, &launchers).unwrap().version, "26.3");
        // R-LOOK-PACKS: the packs variable lists paths in the system's way, first on top.
        // An empty entry (`a::b`) is skipped, not taken for the current folder.
        let packs = std::env::join_paths([
            root.join("top.zip"),
            std::path::PathBuf::new(),
            root.join("under"),
        ])
        .unwrap();
        assert_eq!(
            packs_from(Some(packs)),
            vec![root.join("top.zip"), root.join("under")]
        );
        assert!(packs_from(None).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }
}

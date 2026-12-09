//! The platform keys of this copy, most specific first (`docs/updates.md`, «Маніфест»).

/// The target triple this copy was built for.
pub const TARGET: &str = env!("HATA_TARGET");

/// `[target triple, "<os>-<arch>"]`, e.g. `["x86_64-pc-windows-gnu", "windows-x86_64"]`.
pub fn keys() -> Vec<String> {
    vec![
        TARGET.to_owned(),
        format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
    ]
}

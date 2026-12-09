// The target triple this copy was built for: its first platform key (docs/updates.md).
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let target = std::env::var("TARGET").expect("cargo sets TARGET");
    println!("cargo:rustc-env=HATA_TARGET={target}");
}

// hata-render is written for wgpu 31; WGPUI uses wgpu 30. The renderer's sources differ in one
// line between the two: wgpu 30 has no `texture_binding_view_dimension`. The spike compiles a
// copy of gpu.rs without it, so the real renderer is not bent for the spike.
use std::{env, fs, path::PathBuf};

fn main() {
    let render = PathBuf::from("../../crates/hata-render/src");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed={}", render.display());
    let gpu = fs::read_to_string(render.join("gpu.rs")).unwrap();
    let line = "            texture_binding_view_dimension: None,\n";
    assert_eq!(gpu.matches(line).count(), 1, "the wgpu 31 line moved; update the spike");
    fs::write(out.join("gpu.rs"), gpu.replace(line, "")).unwrap();
    fs::copy(render.join("scene.wgsl"), out.join("scene.wgsl")).unwrap();
}

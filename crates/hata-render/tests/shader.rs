//! The shader is parsed and validated by naga, the same front end wgpu uses, without a GPU: a
//! broken shader fails here with its message instead of as a device error at run time.

#[test]
fn the_scene_shader_parses_and_validates() {
    let source = include_str!("../src/scene.wgsl");
    let module = naga::front::wgsl::parse_str(source)
        .unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
    let mut validator = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    );
    if let Err(e) = validator.validate(&module) {
        panic!("{}", e.emit_to_string(source));
    }
    for entry in ["part_vs", "part_fs", "ground_vs", "ground_fs"] {
        assert!(
            module.entry_points.iter().any(|e| e.name == entry),
            "entry point {entry} missing"
        );
    }
}

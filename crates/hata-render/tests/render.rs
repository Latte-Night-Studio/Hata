//! The renderer against facts that do not come from its own code: seen from +Z, a box at -X is
//! on the left; a box seen from inside shows nothing of itself (faces are culled from behind);
//! a pixel is reported in RGBA whatever order the GPU stored it in.

use glam::Vec3;
use hata_render::{Atlas, Camera, Image, Instance, NO_LAYER, Renderer, Scene, Skin};

const RED: [f32; 4] = [0.8, 0.02, 0.02, 1.0];
const BLUE: [f32; 4] = [0.02, 0.02, 0.8, 1.0];
const W: u32 = 160;
const H: u32 = 120;

/// The GPU renderer, or `None` when `HATA_NO_GPU` is set on a machine without one. Without that
/// variable a missing GPU fails the test: unexamined is not passed.
fn renderer() -> Option<Renderer> {
    match Renderer::new() {
        Ok(r) => Some(r),
        Err(e) if std::env::var_os("HATA_NO_GPU").is_some() => {
            eprintln!("skipped, HATA_NO_GPU set: {e}");
            None
        }
        Err(e) => panic!("{e} (set HATA_NO_GPU=1 to skip GPU tests on a machine without one)"),
    }
}

fn reddish([r, g, b, _]: [u8; 4]) -> bool {
    r > 60 && r as u32 > 2 * (g as u32 + b as u32)
}

fn bluish([r, g, b, _]: [u8; 4]) -> bool {
    b > 60 && b as u32 > 2 * (r as u32 + g as u32)
}

fn render(renderer: &mut Renderer, scene: &Scene, camera: &Camera) -> Image {
    let image = renderer.render(scene, camera, 7.0, W, H).unwrap();
    assert_eq!(
        (image.width, image.height, image.bgra.len()),
        (W, H, (W * H * 4) as usize)
    );
    image
}

#[test]
fn seen_from_plus_z_a_box_at_minus_x_is_on_the_left() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let scene = Scene {
        opaque: vec![
            Instance::aabb(Vec3::new(-6.0, 0.0, -2.0), Vec3::new(4.0, 4.0, 4.0), RED),
            Instance::aabb(Vec3::new(2.0, 0.0, -2.0), Vec3::new(4.0, 4.0, 4.0), BLUE),
        ],
        translucent: vec![],
    };
    let camera = Camera {
        target: Vec3::new(0.0, 2.0, 0.0),
        yaw: 0.0,
        pitch: 0.1,
        distance: 22.0,
    };
    let image = render(&mut renderer, &scene, &camera);
    // The middle of each box's front face.
    let (rx, ry) = camera
        .project(Vec3::new(-4.0, 2.0, 2.0), W as f32, H as f32)
        .unwrap();
    let (bx, by) = camera
        .project(Vec3::new(4.0, 2.0, 2.0), W as f32, H as f32)
        .unwrap();
    assert!(
        rx < W as f32 / 2.0 && bx > W as f32 / 2.0,
        "projection mirrored: red at {rx}, blue at {bx}"
    );
    let red = image.rgba_at(rx as u32, ry as u32);
    let blue = image.rgba_at(bx as u32, by as u32);
    assert!(reddish(red), "left box pixel {red:?}");
    assert!(bluish(blue), "right box pixel {blue:?}");
    // Between them, at the height of their middles, is neither.
    let gap = image.rgba_at(W / 2, ry as u32);
    assert!(!reddish(gap) && !bluish(gap), "gap pixel {gap:?}");
}

#[test]
fn a_box_seen_from_inside_is_invisible_because_its_faces_point_out() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let scene = Scene {
        opaque: vec![Instance::aabb(Vec3::splat(-50.0), Vec3::splat(100.0), RED)],
        translucent: vec![],
    };
    let camera = Camera {
        target: Vec3::new(0.0, 5.0, 0.0),
        yaw: 0.3,
        pitch: 0.3,
        distance: 10.0,
    };
    let image = render(&mut renderer, &scene, &camera);
    let middle = image.rgba_at(W / 2, H / 2);
    assert!(
        !reddish(middle),
        "inside a box its faces showed: {middle:?}"
    );
    // The same box from outside is red, so the scene is drawn at all.
    let outside = Camera {
        distance: 400.0,
        ..camera
    };
    let image = render(&mut renderer, &scene, &outside);
    assert!(reddish(image.rgba_at(W / 2, H / 2)));
}

#[test]
fn a_see_through_part_lets_the_one_behind_show() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let behind = Instance::aabb(Vec3::new(-3.0, 0.0, -3.0), Vec3::splat(6.0), BLUE);
    let veil = Instance::aabb(
        Vec3::new(-4.0, -1.0, 4.0),
        Vec3::new(8.0, 8.0, 0.5),
        [0.9, 0.9, 0.9, 0.35],
    );
    let camera = Camera {
        target: Vec3::new(0.0, 3.0, 0.0),
        yaw: 0.0,
        pitch: 0.1,
        distance: 25.0,
    };
    let bare = render(
        &mut renderer,
        &Scene {
            opaque: vec![behind],
            translucent: vec![],
        },
        &camera,
    );
    let veiled = render(
        &mut renderer,
        &Scene {
            opaque: vec![behind],
            translucent: vec![veil],
        },
        &camera,
    );
    let (x, y) = (W / 2, H / 2);
    let (b, v) = (bare.rgba_at(x, y), veiled.rgba_at(x, y));
    assert!(bluish(b), "{b:?}");
    assert!(
        v[0] > b[0] + 20,
        "a veil over blue should lighten it: {b:?} → {v:?}"
    );
    // An opaque veil would be grey: the blue behind must still dominate.
    assert!(
        v[2] as i32 > v[0] as i32 + 30,
        "the blue behind the veil does not show: {v:?}"
    );
}

#[test]
fn the_ray_through_a_projected_point_passes_through_that_point() {
    let camera = Camera {
        target: Vec3::new(10.0, 0.0, -4.0),
        yaw: 1.1,
        pitch: 0.6,
        distance: 37.0,
    };
    for p in [
        Vec3::new(3.0, 2.0, 1.0),
        Vec3::new(-20.0, 0.0, 15.0),
        Vec3::new(10.0, 0.0, -4.0),
    ] {
        let (x, y) = camera.project(p, 640.0, 400.0).unwrap();
        let ray = camera.ray(x, y, 640.0, 400.0);
        let to_p = p - ray.origin;
        let off = (to_p - ray.dir * to_p.dot(ray.dir)).length();
        assert!(off < 1e-2, "ray misses {p} by {off}");
    }
    let (x, y) = camera.project(camera.target, 640.0, 400.0).unwrap();
    assert!(
        (x - 320.0).abs() < 1e-2 && (y - 200.0).abs() < 1e-2,
        "target not centred: {x}, {y}"
    );
}

/// A device the test opens itself, standing for a host such as a UI toolkit.
fn host_device() -> Option<(wgpu::Adapter, wgpu::Device, wgpu::Queue)> {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
    descriptor.backends = wgpu::Backends::from_env().unwrap_or(wgpu::Backends::PRIMARY);
    let instance = wgpu::Instance::new(descriptor);
    let adapter = pollster::block_on(instance.request_adapter(&Default::default()));
    let adapter = match adapter {
        Ok(a) => a,
        Err(e) if std::env::var_os("HATA_NO_GPU").is_some() => {
            eprintln!("skipped, HATA_NO_GPU set: {e}");
            return None;
        }
        Err(e) => panic!("{e} (set HATA_NO_GPU=1 to skip GPU tests on a machine without one)"),
    };
    let (device, queue) =
        pollster::block_on(adapter.request_device(&Default::default())).expect("a device");
    Some((adapter, device, queue))
}

fn two_boxes() -> (Scene, Camera) {
    let scene = Scene {
        opaque: vec![
            Instance::aabb(Vec3::new(-6.0, 0.0, -2.0), Vec3::new(4.0, 4.0, 4.0), RED),
            Instance::aabb(Vec3::new(2.0, 0.0, -2.0), Vec3::new(4.0, 4.0, 4.0), BLUE),
        ],
        translucent: vec![],
    };
    let camera = Camera {
        target: Vec3::new(0.0, 2.0, 0.0),
        yaw: 0.0,
        pitch: 0.1,
        distance: 22.0,
    };
    (scene, camera)
}

/// Draw the two boxes into a host texture of `format` and read it back the host's way:
/// RGBA bytes, `W`×`H`, rows tight.
fn draw_in_host(format: wgpu::TextureFormat) -> Option<Vec<u8>> {
    let (adapter, device, queue) = host_device()?;
    let mut renderer = Renderer::with_device(&adapter, device.clone(), queue.clone(), format);
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("host"),
        size: wgpu::Extent3d {
            width: W,
            height: H,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let (scene, camera) = two_boxes();
    renderer.set_scene(&scene);
    renderer
        .draw_into(&target.create_view(&Default::default()), &camera, 7.0, W, H)
        .unwrap();
    assert!(matches!(
        renderer.draw(&camera, 7.0, W, H),
        Err(hata_render::RenderError::NoReadback)
    ));
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let row = (W * 4).div_ceil(align) * align;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (row * H) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: None,
            },
        },
        wgpu::Extent3d {
            width: W,
            height: H,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    buffer.map_async(wgpu::MapMode::Read, .., |r| r.unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let mapped = buffer.get_mapped_range(..).unwrap();
    Some(
        mapped
            .chunks_exact(row as usize)
            .flat_map(|line| line[..(W * 4) as usize].to_vec())
            .collect(),
    )
}

fn at(rgba: &[u8], x: f32, y: f32) -> [u8; 4] {
    let i = ((y as u32 * W + x as u32) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}

#[test]
fn drawing_into_a_hosts_texture_puts_the_scene_there_and_reads_nothing_back() {
    // The host's format is RGBA, not the BGRA of the renderer's own frames.
    let Some(rgba) = draw_in_host(wgpu::TextureFormat::Rgba8UnormSrgb) else {
        return;
    };
    let (_, camera) = two_boxes();
    let (rx, ry) = camera
        .project(Vec3::new(-4.0, 2.0, 2.0), W as f32, H as f32)
        .unwrap();
    let (bx, by) = camera
        .project(Vec3::new(4.0, 2.0, 2.0), W as f32, H as f32)
        .unwrap();
    assert!(
        reddish(at(&rgba, rx, ry)),
        "left box in the host's texture: {:?}",
        at(&rgba, rx, ry)
    );
    assert!(
        bluish(at(&rgba, bx, by)),
        "right box in the host's texture: {:?}",
        at(&rgba, bx, by)
    );
}

#[test]
fn a_host_texture_that_stores_bytes_as_given_shows_the_same_colours_as_an_srgb_one() {
    // WGPUI composites its textures as stored bytes; the renderer must then encode itself.
    let Some(srgb) = draw_in_host(wgpu::TextureFormat::Rgba8UnormSrgb) else {
        return;
    };
    let Some(raw) = draw_in_host(wgpu::TextureFormat::Rgba8Unorm) else {
        return;
    };
    let (_, camera) = two_boxes();
    let (rx, ry) = camera
        .project(Vec3::new(-4.0, 2.0, 2.0), W as f32, H as f32)
        .unwrap();
    let points = [
        (rx, ry),
        (W as f32 / 2.0, 2.0),
        (W as f32 / 2.0, H as f32 - 3.0),
        (5.0, 5.0),
    ];
    for (x, y) in points {
        let (a, b) = (at(&srgb, x, y), at(&raw, x, y));
        let off = a
            .iter()
            .zip(b)
            .map(|(p, q)| (*p as i32 - q as i32).abs())
            .max()
            .unwrap();
        assert!(
            off <= 3,
            "at ({x}, {y}): sRGB target {a:?}, plain target {b:?}"
        );
    }
}

/// A 16 × 16 texture: `left` where u < 0.5, `right` elsewhere (RGBA).
fn halves(left: [u8; 4], right: [u8; 4]) -> Vec<u8> {
    (0..16 * 16)
        .flat_map(|i| if i % 16 < 8 { left } else { right })
        .collect()
}

#[test]
fn a_texture_lies_on_a_side_as_its_frame_says_and_its_holes_show_through() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let mut atlas = Atlas::default();
    let red = [230, 20, 20, 255];
    let blue = [20, 20, 230, 255];
    let split = atlas.push(halves(red, blue)).unwrap();
    let holed = atlas.push(halves([0, 0, 0, 0], red)).unwrap();
    renderer.set_atlas(&atlas);
    assert_eq!(renderer.atlas_layers(), 2);
    // One block at the origin, seen square from +Z: its south side faces the camera.
    let camera = Camera {
        target: Vec3::new(0.5, 0.5, 0.5),
        yaw: 0.0,
        pitch: 0.0,
        distance: 3.0,
    };
    let at = |image: &Image, x: f32, y: f32| {
        let (px, py) = camera
            .project(Vec3::new(x, y, 1.0), W as f32, H as f32)
            .unwrap();
        image.rgba_at(px as u32, py as u32)
    };
    let block = |skin: Skin| Scene {
        opaque: vec![Instance::aabb(Vec3::ZERO, Vec3::ONE, [1.0; 4]).with_skin(skin)],
        translucent: vec![],
    };
    let south = |layer: u16, bits: u32| {
        let mut skin = Skin::NONE;
        skin.layers[4] = layer;
        skin.bits = bits << 16;
        skin
    };
    // The south side's u runs east: its first half is on the west, the left from +Z.
    let image = render(&mut renderer, &block(south(split, 0)), &camera);
    assert!(
        reddish(at(&image, 0.25, 0.5)),
        "{:?}",
        at(&image, 0.25, 0.5)
    );
    assert!(bluish(at(&image, 0.75, 0.5)), "{:?}", at(&image, 0.75, 0.5));
    // Flipped, the halves change places; swapped, u runs down the side instead.
    let image = render(&mut renderer, &block(south(split, Skin::FLIP_U)), &camera);
    assert!(bluish(at(&image, 0.25, 0.5)) && reddish(at(&image, 0.75, 0.5)));
    let image = render(&mut renderer, &block(south(split, Skin::SWAP)), &camera);
    assert!(
        reddish(at(&image, 0.5, 0.75)),
        "{:?}",
        at(&image, 0.5, 0.75)
    );
    assert!(bluish(at(&image, 0.5, 0.25)), "{:?}", at(&image, 0.5, 0.25));
    // A side without a layer shows the part's colour; a texture's clear pixels are holes.
    let image = render(&mut renderer, &block(south(NO_LAYER, 0)), &camera);
    assert!(!reddish(at(&image, 0.25, 0.5)) && !bluish(at(&image, 0.25, 0.5)));
    let mut scene = block(Skin::all(holed));
    scene.opaque.push(Instance::aabb(
        Vec3::new(-2.0, -1.0, -3.0),
        Vec3::new(5.0, 3.0, 1.0),
        BLUE,
    ));
    let image = render(&mut renderer, &scene, &camera);
    assert!(
        bluish(at(&image, 0.25, 0.5)),
        "the hole: {:?}",
        at(&image, 0.25, 0.5)
    );
    assert!(
        reddish(at(&image, 0.75, 0.5)),
        "{:?}",
        at(&image, 0.75, 0.5)
    );
}

#[test]
fn a_translucent_texture_blends_and_an_unmarked_one_stays_solid() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let mut atlas = Atlas::default();
    // Red at half alpha everywhere: above the cut-out threshold, so unmarked it is solid.
    let half_red = atlas
        .push((0..16 * 16).flat_map(|_| [230u8, 20, 20, 140]).collect())
        .unwrap();
    renderer.set_atlas(&atlas);
    let camera = Camera {
        target: Vec3::new(0.5, 0.5, 0.5),
        yaw: 0.0,
        pitch: 0.0,
        distance: 3.0,
    };
    let behind = Instance::aabb(Vec3::new(-2.0, -1.0, -3.0), Vec3::new(5.0, 3.0, 1.0), BLUE);
    let pane = Instance::aabb(Vec3::ZERO, Vec3::ONE, [1.0; 4]);
    let (x, y) = camera
        .project(Vec3::new(0.5, 0.5, 1.0), W as f32, H as f32)
        .unwrap();
    let mut skin = Skin::all(half_red);
    let solid = render(
        &mut renderer,
        &Scene {
            opaque: vec![behind, pane.with_skin(skin)],
            translucent: vec![],
        },
        &camera,
    )
    .rgba_at(x as u32, y as u32);
    assert!(reddish(solid), "unmarked: {solid:?}");
    skin.bits |= Skin::TRANSLUCENT;
    let blended = render(
        &mut renderer,
        &Scene {
            opaque: vec![behind],
            translucent: vec![pane.with_skin(skin)],
        },
        &camera,
    )
    .rgba_at(x as u32, y as u32);
    assert!(
        blended[0] > 40 && blended[2] > 40,
        "red over blue should show both: {blended:?}"
    );
}

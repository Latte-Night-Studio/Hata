//! The renderer against facts that do not come from its own code: seen from +Z, a box at -X is
//! on the left; a box seen from inside shows nothing of itself (faces are culled from behind);
//! a pixel is reported in RGBA whatever order the GPU stored it in.

use glam::Vec3;
use hata_render::{Camera, Image, Instance, Renderer, Scene};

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

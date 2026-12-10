use glam::Vec3;
use hata_core::{Cell, Plan, Style};
use hata_gen::{Axis, ModuleFrame};

/// One parallelepiped: the points `origin + u·ax + v·ay + w·az` for `u, v, w` in `0..=1`.
/// The axes must be right-handed (`ax · (ay × az) > 0`), or its faces turn inside out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Instance {
    pub origin: Vec3,
    pub ax: Vec3,
    pub ay: Vec3,
    pub az: Vec3,
    /// Linear RGB and opacity; the tint of a tinted texture.
    pub color: [f32; 4],
    /// The textures its sides show, if any.
    pub skin: Skin,
}

/// The atlas layer of a side that shows its part's colour, not a texture.
pub const NO_LAYER: u16 = u16::MAX;

/// What each side of a part shows (sides in the order east, west, up, down, south, north):
/// a layer of the atlas, or [`NO_LAYER`] for the part's colour; and four bits a side for how the
/// texture lies there, as `hata_mc::SideLook` says: [`Skin::SWAP`], [`Skin::FLIP_U`],
/// [`Skin::FLIP_V`], [`Skin::TINT`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Skin {
    pub layers: [u16; 6],
    pub bits: u32,
}

impl Skin {
    pub const NONE: Skin = Skin {
        layers: [NO_LAYER; 6],
        bits: 0,
    };
    pub const SWAP: u32 = 1;
    pub const FLIP_U: u32 = 2;
    pub const FLIP_V: u32 = 4;
    /// The texture is multiplied by the part's colour (leaves).
    pub const TINT: u32 = 8;
    /// Texture coordinates run over the part itself rather than over the block it stands in:
    /// for the crossed planes of a plant, which lie across their block.
    pub const PART_UV: u32 = 1 << 24;
    /// The texture's alpha is blended, not cut: a see-through texture (`force_translucent`).
    pub const TRANSLUCENT: u32 = 1 << 25;

    /// The same texture on every side, lying as the side's own frame has it.
    pub fn all(layer: u16) -> Self {
        Skin {
            layers: [layer; 6],
            bits: 0,
        }
    }

    /// The bits of one side.
    pub fn side_bits(&self, side: usize) -> u32 {
        (self.bits >> (4 * side)) & 0xf
    }
}

/// Bytes of one instance in the vertex buffer: four `vec3<f32>`, one `vec4<f32>` and the skin
/// as one `vec4<u32>` (two layers in each of the first three, the bits in the last).
pub(crate) const INSTANCE_BYTES: usize = 16 * 4 + 16;

impl Instance {
    /// An axis-aligned box from `min`, `size` blocks large.
    pub fn aabb(min: Vec3, size: Vec3, color: [f32; 4]) -> Self {
        Instance {
            origin: min,
            ax: size * Vec3::X,
            ay: size * Vec3::Y,
            az: size * Vec3::Z,
            color,
            skin: Skin::NONE,
        }
    }

    /// A beam of square section `thickness` wide, centred on the segment `from`–`to`.
    pub fn bar(from: Vec3, to: Vec3, thickness: f32, color: [f32; 4]) -> Self {
        let along = to - from;
        let n = along.normalize_or(Vec3::Y);
        let p = n.any_orthonormal_vector();
        let q = n.cross(p);
        let (p, q) = (p * thickness, q * thickness);
        Instance {
            origin: from - (p + q) * 0.5,
            ax: along,
            ay: p,
            az: q,
            color,
            skin: Skin::NONE,
        }
    }

    /// A thin plate spanned by `ax` and `ay` from `origin`, `thickness` thick.
    pub fn slab(origin: Vec3, ax: Vec3, ay: Vec3, thickness: f32, color: [f32; 4]) -> Self {
        let az = ax.cross(ay).normalize() * thickness;
        Instance {
            origin,
            ax,
            ay,
            az,
            color,
            skin: Skin::NONE,
        }
    }

    /// The same part showing these textures.
    pub fn with_skin(self, skin: Skin) -> Self {
        Instance { skin, ..self }
    }

    pub fn centre(&self) -> Vec3 {
        self.origin + (self.ax + self.ay + self.az) * 0.5
    }

    pub(crate) fn write(&self, out: &mut Vec<u8>) {
        let floats = [self.origin, self.ax, self.ay, self.az]
            .into_iter()
            .flat_map(|v| v.to_array())
            .chain(self.color);
        for f in floats {
            out.extend_from_slice(&f.to_le_bytes());
        }
        let l = self.skin.layers.map(u32::from);
        for word in [
            l[0] | l[1] << 16,
            l[2] | l[3] << 16,
            l[4] | l[5] << 16,
            self.skin.bits,
        ] {
            out.extend_from_slice(&word.to_le_bytes());
        }
    }
}

/// What the view draws: solid parts first, then see-through parts over them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub opaque: Vec<Instance>,
    pub translucent: Vec<Instance>,
}

/// The brush's preview under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ghost {
    /// A module would be placed here.
    Build(Cell),
    /// This module would be removed.
    Erase(Cell),
    /// This module's house would get new dice (one ghost for each of its modules).
    Dice(Cell),
    /// An addition would be put against this side of the module, or taken away from it.
    Wall {
        cell: Cell,
        face: hata_core::Face,
        remove: bool,
    },
}

/// A colour as written by a designer: sRGB hex and opacity. [`linear`] decodes it for the
/// shader, which works in linear light.
pub(crate) const fn rgba(hex: u32, alpha: f32) -> [f32; 4] {
    [
        ((hex >> 16) & 0xff) as f32 / 255.0,
        ((hex >> 8) & 0xff) as f32 / 255.0,
        (hex & 0xff) as f32 / 255.0,
        alpha,
    ]
}

/// Decode the sRGB transfer curve.
pub(crate) fn linear([r, g, b, a]: [f32; 4]) -> [f32; 4] {
    let f = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    [f(r), f(g), f(b), a]
}

/// The look of the frame; one place for every colour and thickness the view uses.
struct Look;

impl Look {
    const BEAM: [f32; 4] = rgba(0xc29a62, 1.0);
    const BEAM_TOP: [f32; 4] = rgba(0xd9b47c, 1.0);
    /// See-through fills, one per house in turn, so the houses processing made can be told
    /// apart; the top module of a stack is a little more opaque.
    const HOUSE_FILLS: [u32; 6] = [0xf3e9d6, 0xd6e8f3, 0xe3f3d6, 0xf3d6e6, 0xeedcc0, 0xd9d6f3];
    const FILL_ALPHA: f32 = 0.12;
    const FILL_TOP_ALPHA: f32 = 0.18;
    const ROOF_BEAM: [f32; 4] = rgba(0x9b3f2c, 1.0);
    const ROOF_PLANE: [f32; 4] = rgba(0xd0603f, 0.30);
    const GHOST_BUILD_BEAM: [f32; 4] = rgba(0x58e0b0, 0.85);
    const GHOST_BUILD_FILL: [f32; 4] = rgba(0x58e0b0, 0.22);
    const GHOST_ERASE_FILL: [f32; 4] = rgba(0xff5a4f, 0.40);
    const GHOST_DICE_FILL: [f32; 4] = rgba(0xf2c14e, 0.35);
    const GHOST_WALL_FILL: [f32; 4] = rgba(0x7fb4ff, 0.40);
    /// How far out from the wall the preview of an addition reaches, in blocks.
    const GHOST_WALL_DEPTH: f32 = 3.0;
    /// Thickness of a frame beam, in blocks.
    const BEAM_WIDTH: f32 = 0.22;
    const GHOST_BEAM_WIDTH: f32 = 0.16;
    const ROOF_PLANE_THICKNESS: f32 = 0.06;
    /// How far a see-through fill sits inside its beams, so the two never meet in one plane.
    const INSET: f32 = 0.03;
    /// How far the erase preview stands out of the module it covers.
    const ERASE_OUTSET: f32 = 0.12;
}

/// The twelve edges of a box as beams.
fn edges(out: &mut Vec<Instance>, min: Vec3, size: Vec3, width: f32, color: [f32; 4]) {
    let max = min + size;
    for (a, b) in [
        (min.y, min.z),
        (min.y, max.z),
        (max.y, min.z),
        (max.y, max.z),
    ] {
        out.push(Instance::bar(
            Vec3::new(min.x, a, b),
            Vec3::new(max.x, a, b),
            width,
            color,
        ));
    }
    for (a, b) in [
        (min.x, min.z),
        (min.x, max.z),
        (max.x, min.z),
        (max.x, max.z),
    ] {
        out.push(Instance::bar(
            Vec3::new(a, min.y, b),
            Vec3::new(a, max.y, b),
            width,
            color,
        ));
    }
    for (a, b) in [
        (min.x, min.y),
        (min.x, max.y),
        (max.x, min.y),
        (max.x, max.y),
    ] {
        out.push(Instance::bar(
            Vec3::new(a, b, min.z),
            Vec3::new(a, b, max.z),
            width,
            color,
        ));
    }
}

/// The roof that makes a top module's height adaptive: a gable with its ridge along `axis`.
fn gable(scene: &mut Scene, min: Vec3, size: Vec3, rise: f32, axis: Axis) {
    let eave = min.y + size.y;
    let ridge = eave + rise;
    // Work in (along, across) and map back, so both axes share one construction.
    let point = |along: f32, across: f32, y: f32| match axis {
        Axis::X => Vec3::new(min.x + along, y, min.z + across),
        Axis::Z => Vec3::new(min.x + across, y, min.z + along),
    };
    let (length, span) = match axis {
        Axis::X => (size.x, size.z),
        Axis::Z => (size.z, size.x),
    };
    let half = span * 0.5;
    let beam = |a: Vec3, b: Vec3| Instance::bar(a, b, Look::BEAM_WIDTH, linear(Look::ROOF_BEAM));
    scene
        .opaque
        .push(beam(point(0.0, half, ridge), point(length, half, ridge)));
    for along in [0.0, length] {
        scene
            .opaque
            .push(beam(point(along, 0.0, eave), point(along, half, ridge)));
        scene
            .opaque
            .push(beam(point(along, span, eave), point(along, half, ridge)));
    }
    let run = point(length, 0.0, eave) - point(0.0, 0.0, eave);
    let plane = linear(Look::ROOF_PLANE);
    for (from, to) in [(0.0, half), (span, half)] {
        let start = point(0.0, from, eave);
        let slope = point(0.0, to, ridge) - start;
        // Order the axes so the slab is right-handed whichever slope it is.
        let slab = if run.cross(slope).y > 0.0 {
            Instance::slab(start, run, slope, Look::ROOF_PLANE_THICKNESS, plane)
        } else {
            Instance::slab(start + run, -run, slope, Look::ROOF_PLANE_THICKNESS, plane)
        };
        scene.translucent.push(slab);
    }
}

/// The frame as the editor shows it: every module as a box of beams with a light fill, the top
/// module of each stack with its roof, and the brush's previews. `rises` holds each house's roof
/// height (by the index in [`ModuleFrame::house`]): the height its blocks will have
/// (`hata_gen::RoofProfile::rise`).
pub fn frame_scene(
    plan: &Plan,
    style: &Style,
    frames: &[ModuleFrame],
    rises: &[f32],
    ghosts: &[Ghost],
) -> Scene {
    let mut scene = Scene::default();
    let size = style.module_size();
    let inset = Vec3::splat(Look::INSET);
    debug_assert_eq!(
        frames.len(),
        plan.len(),
        "frames are measured from this plan"
    );
    for frame in frames {
        let min = style.origin(frame.cell);
        let (beam, alpha) = if frame.top {
            (Look::BEAM_TOP, Look::FILL_TOP_ALPHA)
        } else {
            (Look::BEAM, Look::FILL_ALPHA)
        };
        let fill = rgba(
            Look::HOUSE_FILLS[frame.house % Look::HOUSE_FILLS.len()],
            alpha,
        );
        edges(&mut scene.opaque, min, size, Look::BEAM_WIDTH, linear(beam));
        scene.translucent.push(Instance::aabb(
            min + inset,
            size - 2.0 * inset,
            linear(fill),
        ));
        if frame.top {
            let rise = rises
                .get(frame.house)
                .copied()
                .expect("a rise for every house");
            gable(&mut scene, min, size, rise, frame.ridge);
        }
    }
    for &ghost in ghosts {
        match ghost {
            Ghost::Build(cell) => {
                let min = style.origin(cell);
                edges(
                    &mut scene.translucent,
                    min,
                    size,
                    Look::GHOST_BEAM_WIDTH,
                    linear(Look::GHOST_BUILD_BEAM),
                );
                scene.translucent.push(Instance::aabb(
                    min + inset,
                    size - 2.0 * inset,
                    linear(Look::GHOST_BUILD_FILL),
                ));
            }
            Ghost::Erase(cell) => {
                let out = Vec3::splat(Look::ERASE_OUTSET);
                let min = style.origin(cell) - out;
                scene.translucent.push(Instance::aabb(
                    min,
                    size + 2.0 * out,
                    linear(Look::GHOST_ERASE_FILL),
                ));
            }
            Ghost::Dice(cell) => {
                let out = Vec3::splat(Look::ERASE_OUTSET);
                let min = style.origin(cell) - out;
                scene.translucent.push(Instance::aabb(
                    min,
                    size + 2.0 * out,
                    linear(Look::GHOST_DICE_FILL),
                ));
            }
            Ghost::Wall { cell, face, remove } => {
                // A slab before the wall, as deep as what would stand there.
                let o = style.origin(cell);
                let d = Look::GHOST_WALL_DEPTH;
                let (min, extent) = match face {
                    hata_core::Face::NegX => (o - Vec3::X * d, Vec3::new(d, size.y, size.z)),
                    hata_core::Face::PosX => (o + Vec3::X * size.x, Vec3::new(d, size.y, size.z)),
                    hata_core::Face::NegZ => (o - Vec3::Z * d, Vec3::new(size.x, size.y, d)),
                    hata_core::Face::PosZ => (o + Vec3::Z * size.z, Vec3::new(size.x, size.y, d)),
                    _ => continue,
                };
                let fill = if remove {
                    Look::GHOST_ERASE_FILL
                } else {
                    Look::GHOST_WALL_FILL
                };
                scene
                    .translucent
                    .push(Instance::aabb(min, extent, linear(fill)));
            }
        }
    }
    scene
}

/// The benchmark scene: `n` unit cubes in a square field, spaced a quarter block apart, and a
/// camera that sees all of them. The same field is timed by `hata-cli bench`, by the editor's
/// `--bench` and by the UI spikes, so their numbers compare.
pub fn block_field(n: usize) -> (Scene, crate::Camera) {
    let side = (n as f64).sqrt().ceil() as usize;
    let opaque = (0..n)
        .map(|i| {
            let (x, z) = ((i % side) as f32, (i / side) as f32);
            let shade = 0.3 + 0.5 * ((i * 7919) % 97) as f32 / 97.0;
            Instance::aabb(
                Vec3::new(x * 1.25, 0.0, z * 1.25),
                Vec3::ONE,
                [shade, 0.4, 0.8 - shade * 0.5, 1.0],
            )
        })
        .collect();
    let centre = side as f32 * 1.25 * 0.5;
    let camera = crate::Camera {
        target: Vec3::new(centre, 0.0, centre),
        distance: side as f32 * 1.6,
        ..crate::Camera::default()
    };
    (
        Scene {
            opaque,
            translucent: vec![],
        },
        camera,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn det(i: &Instance) -> f32 {
        i.ax.dot(i.ay.cross(i.az))
    }

    #[test]
    fn every_part_of_a_frame_scene_is_right_handed() {
        let style = &hata_core::style::MEDIEVAL;
        let plan: Plan = [
            Cell::new(0, 0, 0),
            Cell::new(0, 0, 1),
            Cell::new(1, 0, 0),
            Cell::new(1, 1, 0),
        ]
        .into_iter()
        .collect();
        let frames = hata_gen::measure(&plan);
        let town = hata_core::Town::new(plan.clone(), 0, Default::default(), Default::default());
        let rises = hata_gen::roof_rises(&town, style);
        let scene = frame_scene(
            &plan,
            style,
            &frames,
            &rises,
            &[
                Ghost::Build(Cell::new(4, 0, 4)),
                Ghost::Dice(Cell::new(0, 0, 0)),
            ],
        );
        assert!(
            frames.iter().any(|f| f.ridge == Axis::Z) && frames.iter().any(|f| f.ridge == Axis::X)
        );
        for part in scene.opaque.iter().chain(&scene.translucent) {
            assert!(det(part) > 0.0, "left-handed part {part:?}");
        }
    }

    #[test]
    fn a_bar_spans_its_segment_and_is_as_thick_as_asked() {
        let bar = Instance::bar(
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(1.0, 9.0, 3.0),
            0.5,
            [1.0; 4],
        );
        assert!((bar.centre() - Vec3::new(1.0, 5.5, 3.0)).length() < 1e-5);
        assert!((bar.ay.length() - 0.5).abs() < 1e-6 && (bar.az.length() - 0.5).abs() < 1e-6);
        assert!(det(&bar) > 0.0);
    }

    #[test]
    fn an_instance_is_written_as_sixteen_floats_and_its_skin_as_four_words() {
        let mut out = Vec::new();
        let skin = Skin {
            layers: [1, 2, 3, 4, 5, NO_LAYER],
            bits: Skin::SWAP << 8 | Skin::TINT,
        };
        Instance::aabb(
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::splat(2.0),
            [0.5, 0.25, 0.125, 1.0],
        )
        .with_skin(skin)
        .write(&mut out);
        assert_eq!(out.len(), INSTANCE_BYTES);
        let floats: Vec<f32> = out[..64]
            .chunks(4)
            .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
            .collect();
        assert_eq!(&floats[..3], &[1.0, 2.0, 3.0]);
        assert_eq!(&floats[3..6], &[2.0, 0.0, 0.0]);
        assert_eq!(&floats[12..], &[0.5, 0.25, 0.125, 1.0]);
        let words: Vec<u32> = out[64..]
            .chunks(4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
            .collect();
        assert_eq!(
            words,
            vec![1 | 2 << 16, 3 | 4 << 16, 5 | 0xffff << 16, 0x108]
        );
        assert_eq!(skin.side_bits(2), Skin::SWAP);
    }
}

use glam::Vec3;

use crate::{Cell, Face, Plan, Style};

/// A ray from the camera through the pointer, in blocks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray {
    pub origin: Vec3,
    /// Need not be normalized.
    pub dir: Vec3,
}

impl Ray {
    pub fn at(&self, t: f32) -> Vec3 {
        self.origin + self.dir * t
    }
}

/// What the pointer is over.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    /// Bare ground; `cell` is the ground-level cell under the point.
    Ground { cell: Cell, point: Vec3 },
    /// A side of a module.
    Module { cell: Cell, face: Face, point: Vec3 },
}

impl Hit {
    /// Where the building brush would put a module: on the ground cell, or against the face.
    pub fn build_target(&self) -> Option<Cell> {
        match *self {
            Hit::Ground { cell, .. } => Some(cell),
            Hit::Module {
                cell,
                face: Face::NegY,
                ..
            } if cell.y == 0 => None,
            Hit::Module { cell, face, .. } => Some(cell.beside(face)),
        }
    }
}

/// The cell of `level` that holds this point.
fn cell_at(style: &Style, point: Vec3, level: i32) -> Cell {
    let w = style.module_width as f32;
    Cell::new(
        (point.x / w).floor() as i32,
        level,
        (point.z / w).floor() as i32,
    )
}

/// Where the ray crosses the floor plane of `level` (the ground for level 0), as a cell.
pub fn plane_cell(style: &Style, ray: Ray, level: i32) -> Option<Cell> {
    let y = (level * style.module_height as i32) as f32;
    if ray.dir.y == 0.0 {
        return None;
    }
    let t = (y - ray.origin.y) / ray.dir.y;
    (t > 0.0).then(|| cell_at(style, ray.at(t), level))
}

/// The entry of the ray into a module's box: distance and the face it enters through.
fn enter_box(ray: Ray, min: Vec3, max: Vec3) -> Option<(f32, Face)> {
    let mut t_near = f32::NEG_INFINITY;
    let mut t_far = f32::INFINITY;
    let mut face = Face::PosY;
    let axes = [
        (Face::NegX, Face::PosX),
        (Face::NegY, Face::PosY),
        (Face::NegZ, Face::PosZ),
    ];
    for (axis, (neg, pos)) in axes.into_iter().enumerate() {
        let (o, d) = (ray.origin[axis], ray.dir[axis]);
        if d == 0.0 {
            if o < min[axis] || o > max[axis] {
                return None;
            }
            continue;
        }
        let (t0, t1) = ((min[axis] - o) / d, (max[axis] - o) / d);
        let (near, far, entered) = if d > 0.0 {
            (t0, t1, neg)
        } else {
            (t1, t0, pos)
        };
        if near > t_near {
            t_near = near;
            face = entered;
        }
        t_far = t_far.min(far);
    }
    // A ray that starts inside a module does not pick it.
    (t_near <= t_far && t_near > 0.0).then_some((t_near, face))
}

fn nearest_module(
    plan: &Plan,
    style: &Style,
    ray: Ray,
    level: Option<i32>,
) -> Option<(f32, Cell, Face)> {
    let size = style.module_size();
    plan.iter()
        .filter(|c| level.is_none_or(|l| c.y == l))
        .filter_map(|cell| {
            let min = style.origin(cell);
            enter_box(ray, min, min + size).map(|(t, face)| (t, cell, face))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
}

/// What the ray meets first: a module or the ground.
pub fn pick(plan: &Plan, style: &Style, ray: Ray) -> Option<Hit> {
    let module = nearest_module(plan, style, ray, None);
    let ground = (ray.dir.y < 0.0)
        .then(|| -ray.origin.y / ray.dir.y)
        .filter(|&t| t > 0.0);
    match (module, ground) {
        (Some((tm, cell, face)), tg) if tg.is_none_or(|tg| tm <= tg) => Some(Hit::Module {
            cell,
            face,
            point: ray.at(tm),
        }),
        (_, Some(tg)) => {
            let point = ray.at(tg);
            Some(Hit::Ground {
                cell: cell_at(style, point, 0),
                point,
            })
        }
        (_, None) => None,
    }
}

/// The nearest module of one level under the ray: what an erasing drag on that level takes.
pub fn pick_at_level(plan: &Plan, style: &Style, ray: Ray, level: i32) -> Option<Cell> {
    nearest_module(plan, style, ray, Some(level)).map(|(_, cell, _)| cell)
}

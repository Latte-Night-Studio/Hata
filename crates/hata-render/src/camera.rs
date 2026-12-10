use glam::{Mat4, Vec3, Vec4Swizzles};
use hata_core::{Plan, Ray, Style};

/// Vertical field of view.
const FOV_Y: f32 = 50.0 * std::f32::consts::PI / 180.0;
const NEAR: f32 = 0.5;
const FAR: f32 = 5000.0;
/// Pitch is kept between looking almost along the ground and straight down.
const PITCH_MIN: f32 = 4.0 * std::f32::consts::PI / 180.0;
const PITCH_MAX: f32 = 89.0 * std::f32::consts::PI / 180.0;
const DISTANCE_MIN: f32 = 4.0;
const DISTANCE_MAX: f32 = 2000.0;
/// Radians of orbit per pixel of drag.
const ORBIT_PER_PIXEL: f32 = 0.008;
/// Factor of distance per wheel step.
const ZOOM_PER_STEP: f32 = 1.15;

/// A camera that orbits a point on the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub target: Vec3,
    /// Around the vertical axis; 0 looks from +Z towards -Z.
    pub yaw: f32,
    /// Above the ground plane.
    pub pitch: f32,
    pub distance: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Camera {
            target: Vec3::new(3.5, 0.0, 3.5),
            yaw: 35f32.to_radians(),
            pitch: 32f32.to_radians(),
            distance: 48.0,
        }
    }
}

impl Camera {
    pub fn eye(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        self.target + self.distance * Vec3::new(cp * sy, sp, cp * cy)
    }

    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        let proj = Mat4::perspective_rh(FOV_Y, aspect.max(1e-3), NEAR, FAR);
        proj * Mat4::look_at_rh(self.eye(), self.target, Vec3::Y)
    }

    /// The ray through pixel (`x`, `y`) of a `width`×`height` view, counted from the top left.
    pub fn ray(&self, x: f32, y: f32, width: f32, height: f32) -> Ray {
        let inverse = self.view_proj(width / height).inverse();
        let ndc_x = 2.0 * x / width - 1.0;
        let ndc_y = 1.0 - 2.0 * y / height;
        let near = inverse.project_point3(Vec3::new(ndc_x, ndc_y, 0.0));
        let far = inverse.project_point3(Vec3::new(ndc_x, ndc_y, 1.0));
        Ray {
            origin: near,
            dir: (far - near).normalize(),
        }
    }

    /// The pixel where a world point appears, or `None` behind the camera.
    pub fn project(&self, point: Vec3, width: f32, height: f32) -> Option<(f32, f32)> {
        let clip = self.view_proj(width / height) * point.extend(1.0);
        if clip.w <= 0.0 {
            return None;
        }
        let ndc = clip.xyz() / clip.w;
        Some(((ndc.x + 1.0) * 0.5 * width, (1.0 - ndc.y) * 0.5 * height))
    }

    /// Turn around the target by a drag of `dx`, `dy` pixels.
    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.yaw -= dx * ORBIT_PER_PIXEL;
        self.pitch = (self.pitch + dy * ORBIT_PER_PIXEL).clamp(PITCH_MIN, PITCH_MAX);
    }

    /// Slide the target over the ground so the scene follows a drag of `dx`, `dy` pixels in a
    /// view `height` pixels tall.
    pub fn pan(&mut self, dx: f32, dy: f32, height: f32) {
        let per_pixel = 2.0 * self.distance * (FOV_Y * 0.5).tan() / height.max(1.0);
        let (sy, cy) = self.yaw.sin_cos();
        let right = Vec3::new(cy, 0.0, -sy);
        let back = Vec3::new(sy, 0.0, cy);
        let depth = 1.0 / self.pitch.sin().max(0.25);
        self.target -= right * dx * per_pixel;
        self.target -= back * dy * per_pixel * depth;
    }

    /// Move closer for positive `steps` (wheel notches), away for negative.
    pub fn zoom(&mut self, steps: f32) {
        self.distance =
            (self.distance * ZOOM_PER_STEP.powf(-steps)).clamp(DISTANCE_MIN, DISTANCE_MAX);
    }

    /// Aim at the middle of a box from a distance that shows all of it.
    pub fn frame_box(&mut self, min: Vec3, max: Vec3) {
        let radius = (max - min).length() * 0.5;
        self.target = (min + max) * 0.5;
        self.distance = (radius / (FOV_Y * 0.5).sin() * 1.1).clamp(DISTANCE_MIN, DISTANCE_MAX);
    }

    /// Aim at the middle of the plan from a distance that shows all of it.
    pub fn frame(&mut self, plan: &Plan, style: &Style) {
        let mut cells = plan.iter();
        let Some(first) = cells.next() else {
            *self = Camera {
                yaw: self.yaw,
                pitch: self.pitch,
                ..Camera::default()
            };
            return;
        };
        let size = style.module_size();
        let (mut min, mut max) = (style.origin(first), style.origin(first) + size);
        for cell in cells {
            min = min.min(style.origin(cell));
            max = max.max(style.origin(cell) + size);
        }
        let radius = (max - min).length() * 0.5;
        self.target = Vec3::new((min.x + max.x) * 0.5, 0.0, (min.z + max.z) * 0.5);
        self.distance = (radius / (FOV_Y * 0.5).sin() * 1.1).clamp(DISTANCE_MIN, DISTANCE_MAX);
    }
}

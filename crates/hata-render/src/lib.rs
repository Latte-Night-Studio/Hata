//! The 3D view of Hata.
//!
//! GPUI on Linux and Windows gives no way to put a custom wgpu pass into its own frame, so the
//! scene is drawn here, offscreen, into a texture that is read back and shown by the window as
//! an image (`ROADMAP.md`, M1). The same renderer serves the command line, with no window.

mod blocks;
mod camera;
mod gpu;
mod scene;

pub use blocks::block_scene;
pub use camera::Camera;
pub use gpu::{Image, RenderError, Renderer};
pub use scene::{Ghost, Instance, Scene, block_field, frame_scene};

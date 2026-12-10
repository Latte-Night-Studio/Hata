//! The updater of Hata. The contract it keeps is in `docs/updates.md`: the client asks a
//! release's manifest which file serves its platform and never derives a file name itself.
//!
//! - [`manifest`]: the `hata-manifest.json` a release carries.
//! - [`github`]: listing releases and downloading their files, with a token.
//! - [`store`]: versions installed side by side, the current one, reconciled with the disk.
//! - [`Updater`]: the three together.
//! - [`launch`]: every copy hands the start over to the current version.

pub mod github;
pub mod launch;
pub mod manifest;
pub mod platform;
pub mod store;
#[cfg(feature = "testing")]
pub mod testing;
pub mod token;
mod updater;

pub use updater::{Availability, Available, UpdateError, Updater};

/// The version of this copy, from its one declaration in `Cargo.toml`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

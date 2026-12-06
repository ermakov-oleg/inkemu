//! The native shell around `inkcore`: the app folder, the state directory on disk and the 0.1 defaults.
#[cfg(feature = "cli")]
pub mod cli;
#[cfg(feature = "cli")]
pub mod command;
#[cfg(feature = "cli")]
pub mod daemon;
#[cfg(feature = "cli")]
pub mod mcp;
mod net_live;
mod paths;
mod secrets;
mod session;
mod state_disk;
#[cfg(feature = "cli")]
pub mod steps;
#[cfg(feature = "cli")]
mod web_assets;
#[cfg(feature = "cli")]
pub mod window;

pub use session::{Session, SessionOptions};

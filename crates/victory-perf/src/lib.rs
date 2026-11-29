//! Frame-time statistics and the verdict this project is judged by: a stable
//! 30 frames a second, about 33.33 ms a frame.
//!
//! The engine already measures frames ([`victory_gpu::frametime`] writes a
//! CSV of them), and this crate is how those figures are read: an average
//! alone hides stutter, so [`stats`] reports the 1 % low and the 99th
//! percentile next to it, [`budget`] says whether a run met the target, and
//! [`dump`] turns a frametime dump into those figures without inventing a
//! frame it did not see.
//!
//! Everything here is arithmetic over samples that were measured. Nothing in
//! this crate estimates a frame time, and nothing reports a figure it was not
//! given.

pub mod budget;
pub mod dump;
pub mod frames;
pub mod stats;

pub use budget::{Figures, FrameBudget, Verdict};
pub use stats::FrameStats;

/// The target this project exists to hold: 30 frames a second.
pub const TARGET_FPS: f64 = 30.0;

/// The interval a target of 30 frames a second leaves for a frame.
pub const TARGET_FRAME_MS: f64 = 1000.0 / TARGET_FPS;

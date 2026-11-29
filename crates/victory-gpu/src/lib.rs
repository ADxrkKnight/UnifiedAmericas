//! D3D12.X on host D3D12.
//!
//! D3D12.X records commands from code inlined into the title, which writes
//! packets into the command list while its put pointer is below a limit and
//! calls the list's method otherwise. Our lists keep the limits at zero, so
//! every command arrives here as a call, to be run on host D3D12. The
//! title's GPU addresses are CPU addresses (console memory is unified).
//!
//! [`device`] is the device object titles create, [`dxgi`] its adapter side,
//! [`resource`] heaps and resources, [`fence`] fences, [`queue`] command
//! queues, [`list`] command allocators and lists, [`descriptor`]
//! descriptor heaps, [`root`] root signatures, [`query`] query heaps,
//! [`signature`] command signatures, [`pipeline`] pipeline states,
//! [`frame`] frame pacing, [`object`] what all console graphics objects
//! share, [`console`] which console model the title sees. Planned:
//! `present` (swap chain).

#[cfg(windows)]
mod ambient;
#[cfg(all(windows, feature = "diagnostics"))]
mod book;
#[cfg(all(windows, feature = "diagnostics"))]
mod capture;
#[cfg(windows)]
mod compose;
pub mod console;
#[cfg(all(windows, feature = "diagnostics"))]
mod copystat;
#[cfg(windows)]
mod cores;
#[cfg(windows)]
mod cpucores;
pub mod descriptor;
pub mod device;
#[cfg(windows)]
pub mod dlss;
#[cfg(windows)]
mod draw;
pub mod dxgi;
#[cfg(all(windows, feature = "diagnostics"))]
mod faultbook;
pub mod fence;
pub mod frame;
pub mod frametime;
#[cfg(windows)]
mod glyphs;
#[cfg(windows)]
mod heap;
#[cfg(windows)]
mod host;
#[cfg(windows)]
mod lightprobe;
#[cfg(windows)]
mod texlate;
#[cfg(windows)]
mod texstore;
// (AnyXboxX) The Neptune overlay; its screenshot helpers wait for an F12 capture.
#[cfg(all(windows, feature = "diagnostics"))]
mod ab;
#[cfg(windows)]
mod indirect;
#[cfg(windows)]
mod inplace;
#[cfg(windows)]
mod land;
pub mod list;
#[cfg(all(test, windows))]
mod loadprobe;
#[cfg(windows)]
mod memory;
pub mod object;
#[cfg(windows)]
mod over;
#[allow(dead_code)]
mod overlay;
#[cfg(windows)]
mod picked;
pub mod pipeline;
#[allow(dead_code)]
mod pixels;
#[cfg(windows)]
mod pool;
#[cfg(all(windows, feature = "diagnostics"))]
mod popwatch;
#[cfg(windows)]
mod port;
#[cfg(windows)]
mod port_cbv;
#[cfg(windows)]
pub mod port_descriptors;
#[cfg(windows)]
mod port_journal;
#[cfg(windows)]
mod primitive;
pub mod query;
pub mod queue;
#[cfg(all(windows, feature = "diagnostics"))]
pub mod replay;
#[cfg(windows)]
mod residency;
pub mod resource;
pub mod root;
#[cfg(windows)]
mod safecopy;
#[cfg(windows)]
mod sampler;
mod screenshot;
#[cfg(windows)]
pub mod shader_cache;
#[cfg(windows)]
mod shadow;
pub mod signature;
#[cfg(windows)]
mod spread;
mod switch;
#[cfg(windows)]
mod tdr;
#[cfg(windows)]
mod texback;
#[cfg(windows)]
mod texture;
#[cfg(windows)]
mod tiles;
pub mod timeline;
#[cfg(windows)]
pub mod titlewrite;
#[cfg(windows)]
mod upload;
#[cfg(windows)]
mod watch;

#[cfg(windows)]
pub use host::on_failure;

/// The allocator our own Rust code uses (mimalloc unless
/// `VICTORY_ALLOCATOR=system`), for the startup log.
#[cfg(windows)]
pub fn allocator_name() -> &'static str {
    heap::name()
}

/// Whether `switch` is on now, if it is one of those `VICTORY_AB` turns on and
/// off while the title runs (`ab`).
#[cfg(all(windows, feature = "diagnostics"))]
pub fn switched(switch: &str) -> Option<bool> {
    ab::pick(switch)
}

/// What the frame is at (`copystat::phase`), for the sampling profiler.
#[cfg(all(windows, feature = "diagnostics"))]
pub fn frame_phase() -> u32 {
    copystat::phase()
}

/// Frames the title has begun (its frame waits that ended), for logs.
pub fn frames_begun() -> u64 {
    frame::current()
}
#[cfg(windows)]
pub use inplace::{
    title_memory_freeing, title_memory_section, title_memory_section_gone, title_memory_view,
};
#[cfg(windows)]
pub use shadow::title_memory_write_combined;
#[cfg(windows)]
pub use watch::{
    SoftViews, kernel_writing, soft_view_guards, title_memory_allocated, title_memory_freed,
    title_memory_made_real, title_memory_reading, title_memory_remapped, title_memory_remapping,
    title_memory_splitting, title_memory_unmapping, title_memory_written, use_lazy_views,
    use_soft_views, writing as kernel_will_write,
};

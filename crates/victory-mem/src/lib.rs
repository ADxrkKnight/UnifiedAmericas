//! Bounded memory for the engine and its tools.
//!
//! Two things live here, both about *not* growing without a limit:
//!
//! - [`disk`]: how much a content-addressed cache directory holds, and how to
//!   bring it back under a byte budget by deleting its oldest entries. The
//!   shader cache is written once per translation and only ever read after
//!   that, so "oldest" is a fair eviction order for it (see the module).
//! - [`sample`]: the process's working set and private bytes, so a session's
//!   memory can be watched rather than guessed at.
//!
//! Nothing here keeps its own copy of engine data: the budget is enforced on
//! the bytes that already exist, and the sampler only reads counters.

pub mod disk;
pub mod sample;

pub use disk::{PruneReport, Usage};
pub use sample::{MemorySample, Sampler};

/// One MiB, for call sites that take budgets in bytes.
pub const MIB: u64 = 1 << 20;

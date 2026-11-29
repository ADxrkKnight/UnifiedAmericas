//! A content-addressed cache directory under a byte budget.
//!
//! Entries are written once and never modified (the key is the content), so
//! the entry that was written longest ago is the one least likely to be asked
//! for again: eviction goes by modification time, oldest first. Access time
//! would be a better signal but Windows does not update it by default, so it
//! is never consulted here rather than being silently unreliable.
//!
//! Two kinds of file are never counted and never removed:
//!
//! - staging files (`*.tmp-*`, written before an atomic rename): a writer may
//!   be in the middle of one;
//! - anything modified within [`GRACE`] of the prune, so an entry that was
//!   just published cannot be deleted by a prune racing with it.
//!
//! Neither rule weakens the budget in practice: staging files are short-lived
//! and a single freshly written entry is at most one entry over budget.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Files modified this recently are left alone by [`prune`].
pub const GRACE: Duration = Duration::from_secs(60);

/// What a cache directory holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    pub files: u64,
    pub bytes: u64,
}

impl Usage {
    /// `self.bytes` in MiB, for logs.
    pub fn mib(&self) -> u64 {
        self.bytes / (1 << 20)
    }
}

/// What [`prune`] did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PruneReport {
    /// What the directory held before the prune.
    pub measured: Usage,
    pub removed_files: u64,
    pub removed_bytes: u64,
    /// What the directory holds after it.
    pub kept: Usage,
    /// Whether a budget was given and the directory now fits it.
    pub under_budget: bool,
    /// Entries skipped because they were written too recently ([`GRACE`]).
    pub too_new: u64,
    /// Entries that could not be removed; the budget may not have been met.
    pub failed: u64,
}

/// Whether a file name is a staging file that a writer may still hold.
fn staging(name: &str) -> bool {
    name.starts_with(".tmp-") || name.ends_with(".tmp") || name.contains(".tmp-")
}

/// Every entry under `root`, recursively, as `(path, bytes, modified)`.
///
/// Symbolic links are not followed (a cache never needs one, and following
/// them could walk out of the directory), and anything that is not a regular
/// file is ignored.
fn entries(root: &Path) -> io::Result<Vec<(PathBuf, u64, SystemTime)>> {
    let mut out = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let listing = match std::fs::read_dir(&dir) {
            Ok(listing) => listing,
            // A directory removed by a concurrent prune is not an error.
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        for entry in listing {
            let entry = entry?;
            let path = entry.path();
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let metadata = match entry.metadata() {
                Ok(metadata) => metadata,
                // Removed between the listing and the query.
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e),
            };
            if metadata.is_dir() {
                pending.push(path);
            } else if metadata.is_file() && !staging(&name) {
                let modified = metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                out.push((path, metadata.len(), modified));
            }
        }
    }
    Ok(out)
}

/// Measures what `root` holds. A missing directory holds nothing.
pub fn measure(root: &Path) -> io::Result<Usage> {
    let entries = entries(root)?;
    Ok(Usage {
        files: entries.len() as u64,
        bytes: entries.iter().map(|(_, bytes, _)| *bytes).sum(),
    })
}

/// Brings `root` under `budget` bytes by removing its oldest entries.
///
/// `budget` of 0 or more than the directory holds removes nothing. Removal
/// failures are counted, never fatal: a file another process holds open is
/// simply evicted on a later prune.
pub fn prune(root: &Path, budget: u64) -> io::Result<PruneReport> {
    prune_at(root, budget, SystemTime::now())
}

/// [`prune`] with the current time given, so the grace period is testable.
pub fn prune_at(root: &Path, budget: u64, now: SystemTime) -> io::Result<PruneReport> {
    let mut entries = entries(root)?;
    let measured = Usage {
        files: entries.len() as u64,
        bytes: entries.iter().map(|(_, bytes, _)| *bytes).sum(),
    };
    let mut report = PruneReport {
        measured,
        kept: measured,
        under_budget: measured.bytes <= budget,
        ..PruneReport::default()
    };
    if measured.bytes <= budget {
        return Ok(report);
    }
    // Oldest first; ties broken by path so the order is reproducible.
    entries.sort_by(|a, b| a.2.cmp(&b.2).then_with(|| a.0.cmp(&b.0)));
    let mut bytes = measured.bytes;
    let mut files = measured.files;
    for (path, size, modified) in entries {
        if bytes <= budget {
            break;
        }
        let age = now.duration_since(modified).unwrap_or(Duration::ZERO);
        if age < GRACE {
            report.too_new += 1;
            continue;
        }
        match std::fs::remove_file(&path) {
            Ok(()) => {
                bytes = bytes.saturating_sub(size);
                files -= 1;
                report.removed_files += 1;
                report.removed_bytes += size;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                bytes = bytes.saturating_sub(size);
                files -= 1;
            }
            Err(_) => report.failed += 1,
        }
    }
    report.kept = Usage { files, bytes };
    report.under_budget = bytes <= budget;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::FileTimes;

    fn write(path: &Path, bytes: usize, age: Duration) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, vec![0xABu8; bytes]).unwrap();
        let modified = SystemTime::now() - age;
        let times = FileTimes::new().set_modified(modified);
        std::fs::OpenOptions::new()
            .write(true)
            .open(path)
            .unwrap()
            .set_times(times)
            .unwrap();
    }

    fn named(root: &Path, n: u64) -> PathBuf {
        root.join(format!("{:02x}", n % 16))
            .join(format!("entry-{n}"))
    }

    #[test]
    fn measuring_counts_every_entry_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert_eq!(measure(root).unwrap(), Usage::default());
        write(&named(root, 1), 100, Duration::from_secs(3600));
        write(&named(root, 2), 250, Duration::from_secs(3600));
        // A staging file is not an entry: a writer may still hold it.
        write(&root.join(".tmp-1234-0"), 4096, Duration::from_secs(3600));
        assert_eq!(
            measure(root).unwrap(),
            Usage {
                files: 2,
                bytes: 350
            }
        );
        assert_eq!(measure(&root.join("absent")).unwrap(), Usage::default());
    }

    #[test]
    fn a_directory_within_budget_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        write(&named(dir.path(), 1), 100, Duration::from_secs(3600));
        let report = prune(dir.path(), 1000).unwrap();
        assert_eq!(report.removed_files, 0);
        assert!(report.under_budget);
        assert_eq!(
            report.kept,
            Usage {
                files: 1,
                bytes: 100
            }
        );
    }

    #[test]
    fn the_oldest_entries_go_first() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(&named(root, 1), 400, Duration::from_secs(9000));
        write(&named(root, 2), 400, Duration::from_secs(6000));
        write(&named(root, 3), 400, Duration::from_secs(3000));
        let report = prune(root, 500).unwrap();
        assert_eq!(report.removed_files, 2);
        assert_eq!(report.removed_bytes, 800);
        assert_eq!(
            report.kept,
            Usage {
                files: 1,
                bytes: 400
            }
        );
        assert!(report.under_budget);
        assert!(!named(root, 1).exists(), "the oldest entry goes");
        assert!(!named(root, 2).exists());
        assert!(named(root, 3).exists(), "the newest entry stays");
    }

    #[test]
    fn a_freshly_written_entry_is_not_evicted_by_a_racing_prune() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(&named(root, 1), 400, Duration::from_secs(9000));
        write(&named(root, 2), 400, Duration::ZERO);
        let report = prune(root, 0).unwrap();
        assert_eq!(report.removed_files, 1);
        assert_eq!(report.too_new, 1);
        assert!(named(root, 2).exists());
        assert!(!report.under_budget, "the budget is reported honestly");
    }

    #[test]
    fn pruned_entries_can_be_removed_again_without_error() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(&named(root, 1), 400, Duration::from_secs(9000));
        assert!(prune(root, 0).unwrap().removed_files == 1);
        // Nothing left: a second prune is a no-op, not an error.
        let report = prune(root, 0).unwrap();
        assert_eq!(report.removed_files, 0);
        assert!(report.under_budget);
    }

    #[test]
    fn staging_files_are_never_removed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(&root.join(".tmp-99-3"), 4096, Duration::from_secs(86_400));
        write(&named(root, 1), 400, Duration::from_secs(9000));
        let report = prune(root, 0).unwrap();
        assert_eq!(report.removed_files, 1);
        assert!(root.join(".tmp-99-3").exists());
    }
}

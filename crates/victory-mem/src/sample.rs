//! The process's own memory, read from Windows rather than estimated.
//!
//! A long session's growth is what matters (half an hour in, is the process
//! bigger than it was at five minutes?), so a [`Sampler`] keeps a bounded
//! history and can answer for its start, its end and its peak. The history
//! is bounded by construction: a session of any length holds `capacity`
//! samples, never one per frame.

use std::collections::VecDeque;

/// The process's memory at one moment, in bytes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MemorySample {
    /// Everything the process has resident (`WorkingSetSize`).
    pub working_set: u64,
    /// Committed memory that counts against the system's commit limit
    /// (`PagefileUsage`).
    pub private: u64,
    /// The largest working set the process ever had.
    pub peak_working_set: u64,
}

impl MemorySample {
    pub fn working_set_mib(&self) -> u64 {
        self.working_set >> 20
    }

    pub fn private_mib(&self) -> u64 {
        self.private >> 20
    }

    /// How far this sample is above `earlier`, in bytes (negative when below).
    pub fn growth_since(&self, earlier: &MemorySample) -> i64 {
        self.private as i64 - earlier.private as i64
    }
}

/// The process's memory now, or `None` if Windows would not say.
#[cfg(windows)]
pub fn sample() -> Option<MemorySample> {
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..PROCESS_MEMORY_COUNTERS::default()
    };
    // SAFETY: the structure is sized and owned here, and the size is passed.
    let ok = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) } != 0;
    ok.then_some(MemorySample {
        working_set: counters.WorkingSetSize as u64,
        private: counters.PagefileUsage as u64,
        peak_working_set: counters.PeakWorkingSetSize as u64,
    })
}

/// Not Windows: the engine does not run here, so nothing is invented.
#[cfg(not(windows))]
pub fn sample() -> Option<MemorySample> {
    None
}

/// The memory of another process, by id (a title started by a benchmark).
///
/// `None` when the process has gone, or when Windows will not let this
/// process read it.
#[cfg(windows)]
pub fn sample_process(pid: u32) -> Option<MemorySample> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ,
    };

    // SAFETY: a handle of our own, read from and closed below.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, pid) };
    if handle.is_null() {
        return None;
    }
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..PROCESS_MEMORY_COUNTERS::default()
    };
    // SAFETY: the structure is sized and owned here, and the size is passed.
    let ok = unsafe { GetProcessMemoryInfo(handle, &mut counters, counters.cb) } != 0;
    // SAFETY: the handle was opened here and is not used again.
    unsafe { CloseHandle(handle) };
    ok.then_some(MemorySample {
        working_set: counters.WorkingSetSize as u64,
        private: counters.PagefileUsage as u64,
        peak_working_set: counters.PeakWorkingSetSize as u64,
    })
}

/// Not Windows: no process can be sampled here.
#[cfg(not(windows))]
pub fn sample_process(_pid: u32) -> Option<MemorySample> {
    None
}

/// A bounded history of samples.
#[derive(Debug)]
pub struct Sampler {
    capacity: usize,
    samples: VecDeque<MemorySample>,
    /// Samples taken in all, including those dropped from the history.
    taken: u64,
}

impl Sampler {
    /// Keeps at most `capacity` samples (at least one).
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            capacity,
            samples: VecDeque::with_capacity(capacity),
            taken: 0,
        }
    }

    /// Takes a sample, dropping the oldest once the history is full.
    pub fn take(&mut self) -> Option<MemorySample> {
        let sample = sample()?;
        self.push(sample);
        Some(sample)
    }

    /// Records a sample read elsewhere.
    pub fn push(&mut self, sample: MemorySample) {
        if self.samples.len() == self.capacity {
            self.samples.pop_front();
        }
        self.samples.push_back(sample);
        self.taken += 1;
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn len(&self) -> usize {
        self.samples.len()
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    pub fn taken(&self) -> u64 {
        self.taken
    }

    pub fn latest(&self) -> Option<&MemorySample> {
        self.samples.back()
    }

    pub fn earliest(&self) -> Option<&MemorySample> {
        self.samples.front()
    }

    /// Growth in private bytes between the oldest and newest sample.
    pub fn growth(&self) -> Option<i64> {
        Some(self.latest()?.growth_since(self.earliest()?))
    }

    /// The largest private figure in the history.
    pub fn peak_private(&self) -> Option<u64> {
        self.samples.iter().map(|s| s.private).max()
    }

    pub fn clear(&mut self) {
        self.samples.clear();
        self.taken = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_of(private: u64) -> MemorySample {
        MemorySample {
            working_set: private + 100,
            private,
            peak_working_set: private + 100,
        }
    }

    #[test]
    fn a_real_sample_is_readable() {
        let sample = sample().expect("Windows reports the process's memory");
        assert!(sample.working_set > 0, "a running process is resident");
        assert!(sample.private > 0);
        assert!(sample.peak_working_set >= sample.working_set);
        assert!(sample.working_set_mib() < 1_000_000, "MiB, not bytes");
    }

    #[test]
    fn another_process_can_be_read_by_id() {
        let mine = sample_process(std::process::id()).expect("this process is readable");
        assert!(mine.working_set > 0 && mine.private > 0);
        // A process that cannot exist: no sample rather than a made-up one.
        assert_eq!(sample_process(u32::MAX), None);
    }

    #[test]
    fn growth_is_the_difference_between_ends() {
        let mut sampler = Sampler::new(8);
        sampler.push(sample_of(1 << 20));
        sampler.push(sample_of(3 << 20));
        assert_eq!(sampler.growth(), Some(2 << 20));
        assert_eq!(sampler.peak_private(), Some(3 << 20));
        assert_eq!(sampler.latest().unwrap().private, 3 << 20);
        assert_eq!(sampler.earliest().unwrap().private, 1 << 20);
    }

    #[test]
    fn the_history_never_grows_past_its_capacity() {
        let mut sampler = Sampler::new(4);
        for n in 0..1000u64 {
            sampler.push(sample_of(n));
        }
        assert_eq!(sampler.len(), 4);
        assert_eq!(sampler.taken(), 1000);
        // Only the newest are kept: growth is over the retained window.
        assert_eq!(sampler.earliest().unwrap().private, 996);
        assert_eq!(sampler.latest().unwrap().private, 999);
        assert_eq!(sampler.growth(), Some(3));
    }

    #[test]
    fn an_empty_history_has_no_answers() {
        let sampler = Sampler::new(0);
        assert_eq!(sampler.capacity(), 1, "a capacity of zero is one");
        assert!(sampler.is_empty());
        assert_eq!(sampler.growth(), None);
        assert_eq!(sampler.peak_private(), None);
        assert_eq!(sampler.latest(), None);
    }

    #[test]
    fn clearing_starts_again() {
        let mut sampler = Sampler::new(2);
        sampler.push(sample_of(1));
        sampler.push(sample_of(2));
        sampler.clear();
        assert!(sampler.is_empty());
        assert_eq!(sampler.taken(), 0);
        sampler.push(sample_of(9));
        assert_eq!(sampler.growth(), Some(0));
    }
}

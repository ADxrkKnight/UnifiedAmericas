//! Frame times in a bounded window, with the figures that decide whether a
//! run is smooth: mean, the 99th percentile, the 1 % low, and how many frames
//! went past a limit.
//!
//! A bounded window (`FrameStats::new(capacity)`) is the point: a session can
//! run for hours and the statistics keep only the last few thousand frames, so
//! watching frame times cannot itself grow memory. Figures are computed from
//! the window on demand, which costs a sort of at most `capacity` values.

use std::collections::VecDeque;

/// A window of frame times, in milliseconds.
#[derive(Debug, Clone, PartialEq)]
pub struct FrameStats {
    capacity: usize,
    times: VecDeque<f64>,
    taken: u64,
    /// Frames that were not finite (a clock that went backwards): counted,
    /// never averaged, so a bad clock cannot poison the mean.
    rejected: u64,
}

impl FrameStats {
    /// Keeps the last `capacity` frame times (at least one).
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            capacity,
            times: VecDeque::with_capacity(capacity),
            taken: 0,
            rejected: 0,
        }
    }

    /// A window of [`DEFAULT_CAPACITY`] frames, about half a minute at 30 FPS.
    pub fn with_default_capacity() -> Self {
        Self::new(DEFAULT_CAPACITY)
    }

    /// Adds a frame time. Non-finite and negative values are rejected.
    pub fn push(&mut self, ms: f64) {
        if !ms.is_finite() || ms < 0.0 {
            self.rejected += 1;
            return;
        }
        if self.times.len() == self.capacity {
            self.times.pop_front();
        }
        self.times.push_back(ms);
        self.taken += 1;
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn len(&self) -> usize {
        self.times.len()
    }

    pub fn is_empty(&self) -> bool {
        self.times.is_empty()
    }

    /// Frames added to the window in all, including those since dropped.
    pub fn taken(&self) -> u64 {
        self.taken
    }

    /// Frames refused as not a frame time.
    pub fn rejected(&self) -> u64 {
        self.rejected
    }

    pub fn clear(&mut self) {
        self.times.clear();
        self.taken = 0;
        self.rejected = 0;
    }

    /// A copy of the window, oldest first.
    pub fn times(&self) -> Vec<f64> {
        self.times.iter().copied().collect()
    }

    pub fn mean(&self) -> Option<f64> {
        (!self.times.is_empty()).then(|| self.times.iter().sum::<f64>() / self.times.len() as f64)
    }

    /// Frames a second implied by the mean frame time.
    pub fn fps(&self) -> Option<f64> {
        self.mean()
            .filter(|mean| *mean > 0.0)
            .map(|mean| 1000.0 / mean)
    }

    pub fn min(&self) -> Option<f64> {
        self.times.iter().copied().reduce(f64::min)
    }

    pub fn max(&self) -> Option<f64> {
        self.times.iter().copied().reduce(f64::max)
    }

    /// The frame time at percentile `p` (0..=100), nearest rank: the value at
    /// or below which `p` per cent of the window lies.
    pub fn percentile(&self, p: f64) -> Option<f64> {
        if self.times.is_empty() {
            return None;
        }
        let p = p.clamp(0.0, 100.0);
        let mut sorted = self.times();
        sorted.sort_by(f64::total_cmp);
        Some(sorted[nearest_rank(p, sorted.len())])
    }

    /// The 99th percentile: the frame time only one frame in a hundred goes
    /// past. The figure that shows stutter an average hides.
    pub fn p99(&self) -> Option<f64> {
        self.percentile(99.0)
    }

    /// The 1 % low: the mean of the slowest one per cent of frames, which is
    /// what "the frames that felt bad" amounts to.
    pub fn one_percent_low(&self) -> Option<f64> {
        self.lowest_fraction(0.01)
    }

    /// The mean of the slowest `fraction` of the window (0.01: one per cent).
    pub fn lowest_fraction(&self, fraction: f64) -> Option<f64> {
        if self.times.is_empty() {
            return None;
        }
        let count = ((self.times.len() as f64 * fraction.clamp(0.0, 1.0)).ceil() as usize)
            .clamp(1, self.times.len());
        let mut sorted = self.times();
        sorted.sort_by(f64::total_cmp);
        let slowest = &sorted[sorted.len() - count..];
        Some(slowest.iter().sum::<f64>() / slowest.len() as f64)
    }

    /// The standard deviation of the window: how far apart frames are from
    /// each other, which is what "consistent frame delivery" means.
    pub fn std_dev(&self) -> Option<f64> {
        let mean = self.mean()?;
        if self.times.len() < 2 {
            return Some(0.0);
        }
        let variance = self
            .times
            .iter()
            .map(|t| {
                let d = t - mean;
                d * d
            })
            .sum::<f64>()
            / (self.times.len() - 1) as f64;
        Some(variance.sqrt())
    }

    /// Frames slower than `limit_ms`.
    pub fn over(&self, limit_ms: f64) -> usize {
        self.times.iter().filter(|t| **t > limit_ms).count()
    }

    /// The share of frames slower than `limit_ms`, 0..=1.
    pub fn over_share(&self, limit_ms: f64) -> Option<f64> {
        (!self.times.is_empty()).then(|| self.over(limit_ms) as f64 / self.times.len() as f64)
    }
}

/// Default window: 1,024 frames, about 34 seconds at 30 FPS.
pub const DEFAULT_CAPACITY: usize = 1024;

/// The index of the value at percentile `p` among `n` sorted values.
fn nearest_rank(p: f64, n: usize) -> usize {
    if p <= 0.0 {
        return 0;
    }
    let rank = (p / 100.0 * n as f64).ceil() as usize;
    rank.saturating_sub(1).min(n - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(times: &[f64]) -> FrameStats {
        let mut stats = FrameStats::new(times.len().max(1));
        for &t in times {
            stats.push(t);
        }
        stats
    }

    #[test]
    fn an_empty_window_answers_nothing() {
        let stats = FrameStats::new(4);
        assert!(stats.is_empty());
        assert_eq!(stats.mean(), None);
        assert_eq!(stats.fps(), None);
        assert_eq!(stats.p99(), None);
        assert_eq!(stats.one_percent_low(), None);
        assert_eq!(stats.std_dev(), None);
        assert_eq!(stats.over(33.0), 0);
        assert_eq!(stats.over_share(33.0), None);
    }

    #[test]
    fn a_steady_thirty_fps_reports_thirty() {
        let stats = with(&[33.333; 300]);
        let mean = stats.mean().unwrap();
        assert!((mean - 33.333).abs() < 1e-9);
        assert!((stats.fps().unwrap() - 30.0).abs() < 1e-3);
        assert!((stats.p99().unwrap() - 33.333).abs() < 1e-9);
        assert!((stats.one_percent_low().unwrap() - 33.333).abs() < 1e-9);
        assert!(stats.std_dev().unwrap() < 1e-9);
        // 33.333 is not over a 33.333 limit (strictly greater only).
        assert_eq!(stats.over(33.333), 0);
    }

    #[test]
    fn one_slow_frame_shows_in_the_low_not_the_mean() {
        // 100 frames of 16 ms and one of 100 ms: the mean hardly moves.
        let mut times = vec![16.0; 100];
        times.push(100.0);
        let stats = with(&times);
        let mean = stats.mean().unwrap();
        assert!(mean < 17.0, "the mean hides the hitch: {mean}");
        assert_eq!(stats.max().unwrap(), 100.0);
        // One per cent of 101 samples is two samples: the hitch and one 16 ms
        // frame. The mean of those is what the 1 % low is made of.
        assert_eq!(stats.one_percent_low().unwrap(), 58.0);
        // The 99th percentile is the last 16 ms frame, not the hitch.
        assert_eq!(stats.p99().unwrap(), 16.0);
        assert_eq!(stats.over(33.3), 1);
        assert!((stats.over_share(33.3).unwrap() - 1.0 / 101.0).abs() < 1e-12);
    }

    #[test]
    fn percentiles_use_nearest_rank() {
        let stats = with(&[1.0, 2.0, 3.0, 4.0, 5.0]);
        assert_eq!(stats.percentile(0.0), Some(1.0));
        assert_eq!(stats.percentile(20.0), Some(1.0));
        assert_eq!(stats.percentile(21.0), Some(2.0));
        assert_eq!(stats.percentile(50.0), Some(3.0));
        assert_eq!(stats.percentile(100.0), Some(5.0));
        // Out of range is clamped, not rejected.
        assert_eq!(stats.percentile(-5.0), Some(1.0));
        assert_eq!(stats.percentile(500.0), Some(5.0));
    }

    #[test]
    fn the_one_percent_low_is_the_mean_of_the_slowest_frames() {
        // 200 frames: 198 at 10 ms, one at 40 and one at 60 ms.
        let mut times = vec![10.0; 198];
        times.push(40.0);
        times.push(60.0);
        let stats = with(&times);
        // One per cent of 200 is two samples: 40 and 60.
        assert_eq!(stats.one_percent_low().unwrap(), 50.0);
        // A quarter of 200 is the slowest 50: two slow frames and 48 at 10 ms.
        assert!((stats.lowest_fraction(0.25).unwrap() - 11.6).abs() < 1e-9);
        assert!((stats.lowest_fraction(0.5).unwrap() - 10.8).abs() < 1e-9);
        // A fraction never selects no frames.
        assert_eq!(stats.lowest_fraction(0.0).unwrap(), 60.0);
    }

    #[test]
    fn the_window_is_bounded_and_forgets_the_oldest() {
        let mut stats = FrameStats::new(3);
        for n in 0..100 {
            stats.push(n as f64);
        }
        assert_eq!(stats.len(), 3);
        assert_eq!(stats.taken(), 100);
        assert_eq!(stats.times(), vec![97.0, 98.0, 99.0]);
        assert_eq!(stats.min(), Some(97.0));
    }

    #[test]
    fn a_bad_clock_cannot_poison_the_figures() {
        let mut stats = FrameStats::new(8);
        stats.push(10.0);
        stats.push(f64::NAN);
        stats.push(-1.0);
        stats.push(f64::INFINITY);
        stats.push(20.0);
        assert_eq!(stats.len(), 2);
        assert_eq!(stats.rejected(), 3);
        assert_eq!(stats.mean(), Some(15.0));
        assert_eq!(stats.max(), Some(20.0));
    }

    #[test]
    fn variance_follows_the_sample_definition() {
        let stats = with(&[10.0, 20.0, 30.0]);
        // sample variance of 1, 2, 3 when scaled by ten is 1e2, sd 10.
        assert!((stats.std_dev().unwrap() - 10.0).abs() < 1e-9);
        // A single frame has no spread.
        assert_eq!(with(&[42.0]).std_dev(), Some(0.0));
    }

    #[test]
    fn clearing_and_resetting() {
        let mut stats = FrameStats::new(4);
        stats.push(1.0);
        stats.clear();
        assert!(stats.is_empty());
        assert_eq!(stats.taken(), 0);
        assert_eq!(stats.rejected(), 0);
        assert_eq!(stats.capacity(), 4);
        assert_eq!(FrameStats::new(0).capacity(), 1);
    }
}

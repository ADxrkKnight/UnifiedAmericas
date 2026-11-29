//! The 30 FPS budget, and whether a run met it.
//!
//! An average of 33.33 ms does not mean 30 frames a second: a run that
//! alternates 16 and 50 ms frames averages 33 but stutters visibly. So the
//! verdict asks four questions and reports each one, rather than reducing a
//! run to a single number:
//!
//! 1. is the **mean** inside the interval (the frame rate itself);
//! 2. is the **99th percentile** inside the interval plus [`Tolerance::p99`]
//!    (the great majority of frames arrive on time);
//! 3. is the **1 % low** inside the interval times [`Tolerance::low1`] (even
//!    the bad frames stay in the same league);
//! 4. is no single frame past [`Tolerance::hitch`] intervals (no visible
//!    hitch).
//!
//! A verdict is built from [`Figures`]: four numbers that were measured,
//! wherever they came from. [`FrameBudget::evaluate`] takes them from a
//! window of per-frame times; [`crate::dump::Dump::report`] takes the mean
//! from every frame of a dump and the percentiles from each interval's worst
//! frame, and says so. The rules are the same either way, so two reports are
//! comparable.
//!
//! Every threshold is stated in the [`Verdict`], so a report can be checked
//! rather than trusted. Defaults are deliberately not strict: a frame one
//! tenth over its interval is not something a player sees.

use crate::stats::FrameStats;

/// How far a run may go and still count as meeting the target.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tolerance {
    /// The 99th percentile may be this much over the interval (0.10: a tenth).
    pub p99: f64,
    /// The 1 % low may be this many intervals.
    pub low1: f64,
    /// A single frame longer than this many intervals is a hitch.
    pub hitch: f64,
}

impl Default for Tolerance {
    fn default() -> Self {
        Self {
            p99: 0.10,
            low1: 1.5,
            hitch: 4.0,
        }
    }
}

impl Tolerance {
    /// Nothing may be late.
    pub const STRICT: Self = Self {
        p99: 0.0,
        low1: 1.0,
        hitch: 1.5,
    };
}

/// The measured numbers a verdict is made from. Every field is a figure that
/// was measured; none is derived from another.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Figures {
    /// How many samples the figures cover, for the report.
    pub samples: usize,
    pub mean_ms: Option<f64>,
    pub p99_ms: Option<f64>,
    pub low1_ms: Option<f64>,
    pub max_ms: Option<f64>,
    /// Samples slower than the budget's interval. The unit is whatever the
    /// source measures: frames for a frame window, intervals for a dump.
    pub over_budget_samples: usize,
    pub std_dev_ms: Option<f64>,
}

impl Figures {
    /// The figures of a window of per-frame times.
    pub fn of(stats: &FrameStats, interval_ms: f64) -> Self {
        Self {
            samples: stats.len(),
            mean_ms: stats.mean(),
            p99_ms: stats.p99(),
            low1_ms: stats.one_percent_low(),
            max_ms: stats.max(),
            over_budget_samples: stats.over(interval_ms),
            std_dev_ms: stats.std_dev(),
        }
    }
}

/// A target frame rate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameBudget {
    pub target_fps: f64,
    pub tolerance: Tolerance,
}

impl FrameBudget {
    /// The project's target: 30 frames a second.
    pub const THIRTY: Self = Self {
        target_fps: 30.0,
        tolerance: Tolerance {
            p99: 0.10,
            low1: 1.5,
            hitch: 4.0,
        },
    };

    /// A budget for any rate, with the default tolerance.
    pub fn fps(target_fps: f64) -> Self {
        Self {
            target_fps,
            tolerance: Tolerance::default(),
        }
    }

    pub fn with_tolerance(mut self, tolerance: Tolerance) -> Self {
        self.tolerance = tolerance;
        self
    }

    /// The time a frame has, in milliseconds.
    pub fn interval_ms(&self) -> f64 {
        1000.0 / self.target_fps
    }

    /// Judges a window of per-frame times against this budget.
    pub fn evaluate(&self, stats: &FrameStats) -> Verdict {
        self.judge(Figures::of(stats, self.interval_ms()))
    }

    /// Judges measured figures against this budget.
    pub fn judge(&self, figures: Figures) -> Verdict {
        let interval = self.interval_ms();
        let p99_limit = interval * (1.0 + self.tolerance.p99);
        let low_limit = interval * self.tolerance.low1;
        let hitch_limit = interval * self.tolerance.hitch;
        let mut failures = Vec::new();
        match figures.mean_ms {
            None => failures.push("no frames were measured"),
            Some(mean) if mean > interval + f64::EPSILON => {
                failures.push("the mean frame time is over the interval");
            }
            Some(_) => {}
        }
        if let Some(p99) = figures.p99_ms
            && p99 > p99_limit + f64::EPSILON
        {
            failures.push("the 99th percentile is over the interval");
        }
        if let Some(low) = figures.low1_ms
            && low > low_limit + f64::EPSILON
        {
            failures.push("the 1% low is well over the interval");
        }
        if let Some(max) = figures.max_ms
            && max > hitch_limit + f64::EPSILON
        {
            failures.push("a frame took several intervals");
        }
        Verdict {
            target_fps: self.target_fps,
            interval_ms: interval,
            p99_limit_ms: p99_limit,
            low1_limit_ms: low_limit,
            hitch_limit_ms: hitch_limit,
            samples: figures.samples,
            mean_ms: figures.mean_ms,
            p99_ms: figures.p99_ms,
            low1_ms: figures.low1_ms,
            max_ms: figures.max_ms,
            over_budget_samples: figures.over_budget_samples,
            std_dev_ms: figures.std_dev_ms,
            met: failures.is_empty(),
            failures,
        }
    }
}

impl Default for FrameBudget {
    fn default() -> Self {
        Self::THIRTY
    }
}

/// What a run came to against a [`FrameBudget`].
#[derive(Debug, Clone, PartialEq)]
pub struct Verdict {
    pub target_fps: f64,
    pub interval_ms: f64,
    pub p99_limit_ms: f64,
    pub low1_limit_ms: f64,
    pub hitch_limit_ms: f64,
    /// How many samples the figures cover.
    pub samples: usize,
    pub mean_ms: Option<f64>,
    pub p99_ms: Option<f64>,
    pub low1_ms: Option<f64>,
    pub max_ms: Option<f64>,
    /// Samples slower than the interval itself (frames, or intervals for a
    /// dump).
    pub over_budget_samples: usize,
    pub std_dev_ms: Option<f64>,
    /// Whether every rule held.
    pub met: bool,
    /// Which rules did not, in words.
    pub failures: Vec<&'static str>,
}

impl Verdict {
    /// The mean frame rate of the window.
    pub fn mean_fps(&self) -> Option<f64> {
        self.mean_ms.filter(|m| *m > 0.0).map(|m| 1000.0 / m)
    }

    /// One line, for a log.
    pub fn summary(&self) -> String {
        match (self.mean_ms, self.p99_ms, self.low1_ms, self.max_ms) {
            (Some(mean), Some(p99), Some(low), Some(max)) => format!(
                "{} samples at {:.2} FPS: mean {:.2} ms, p99 {:.2} ms, 1% low {:.2} ms, worst {:.2} ms (limits: {:.2}/{:.2}/{:.2}); {}",
                self.samples,
                self.mean_fps().unwrap_or(0.0),
                mean,
                p99,
                low,
                max,
                self.interval_ms,
                self.p99_limit_ms,
                self.hitch_limit_ms,
                if self.met {
                    "met".to_string()
                } else {
                    format!("NOT met: {}", self.failures.join("; "))
                }
            ),
            _ => format!("no frames measured (target {} FPS)", self.target_fps),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(times: &[f64]) -> FrameStats {
        let mut stats = FrameStats::new(4096);
        for &t in times {
            stats.push(t);
        }
        stats
    }

    #[test]
    fn the_interval_is_thirty_three_point_three_three() {
        let budget = FrameBudget::THIRTY;
        assert!((budget.interval_ms() - 33.333_333_333).abs() < 1e-6);
        assert!((FrameBudget::fps(60.0).interval_ms() - 16.666_666_666).abs() < 1e-6);
    }

    #[test]
    fn a_steady_thirty_meets_the_budget() {
        let verdict = FrameBudget::THIRTY.evaluate(&window(&[33.333; 600]));
        assert!(verdict.met, "{:?}", verdict.failures);
        assert_eq!(verdict.over_budget_samples, 0);
        assert_eq!(verdict.samples, 600);
        assert!((verdict.mean_fps().unwrap() - 30.0).abs() < 1e-2);
        assert!(verdict.summary().contains("met"));
    }

    #[test]
    fn a_run_that_alternates_frames_fails_though_the_mean_is_right() {
        // 16.6 / 50.0 alternating: mean 33.3, but every other frame is late.
        let mut times = Vec::new();
        for _ in 0..300 {
            times.push(16.6);
            times.push(50.0);
        }
        let verdict = FrameBudget::THIRTY.evaluate(&window(&times));
        assert!(!verdict.met);
        assert!((verdict.mean_ms.unwrap() - 33.3).abs() < 0.05);
        assert!(
            verdict
                .failures
                .iter()
                .any(|f| f.contains("99th percentile")),
            "{:?}",
            verdict.failures
        );
        assert!(verdict.summary().contains("NOT met"));
    }

    #[test]
    fn a_single_hitch_fails_the_run_and_is_named() {
        let mut times = vec![33.0; 600];
        times[300] = 200.0;
        let verdict = FrameBudget::THIRTY.evaluate(&window(&times));
        assert!(!verdict.met);
        assert!(
            verdict
                .failures
                .iter()
                .any(|f| f.contains("several intervals")),
            "{:?}",
            verdict.failures
        );
        assert_eq!(verdict.max_ms, Some(200.0));
    }

    #[test]
    fn a_sixty_fps_run_meets_a_sixty_budget_and_also_a_thirty_one() {
        let times = [1000.0 / 60.0; 200];
        assert!(FrameBudget::fps(60.0).evaluate(&window(&times)).met);
        assert!(FrameBudget::THIRTY.evaluate(&window(&times)).met);
    }

    #[test]
    fn a_run_below_the_target_fails_on_the_mean() {
        let verdict = FrameBudget::THIRTY.evaluate(&window(&[40.0; 100]));
        assert!(!verdict.met);
        assert_eq!(verdict.over_budget_samples, 100);
        assert!(verdict.failures.iter().any(|f| f.contains("mean")));
    }

    #[test]
    fn strict_tolerance_is_stricter() {
        let strict = FrameBudget::THIRTY.with_tolerance(Tolerance::STRICT);
        // 100 frames at 33 ms and one at 36: 1% of the window is the late
        // frame itself, so the default lets it through at 1.5 intervals and
        // strict does not at 1.0.
        let mut times = vec![33.0; 99];
        times.push(36.0);
        let verdict = FrameBudget::THIRTY.evaluate(&window(&times));
        assert!(verdict.met, "{:?}", verdict.failures);
        let verdict = strict.evaluate(&window(&times));
        assert!(!verdict.met);
        assert!(verdict.failures.iter().any(|f| f.contains("1% low")));
    }

    #[test]
    fn an_empty_window_is_not_met_and_says_why() {
        let verdict = FrameBudget::THIRTY.evaluate(&window(&[]));
        assert!(!verdict.met);
        assert_eq!(verdict.samples, 0);
        assert_eq!(verdict.failures, vec!["no frames were measured"]);
        assert!(verdict.summary().contains("no frames measured"));
    }

    #[test]
    fn the_limits_are_stated_in_the_verdict() {
        let verdict = FrameBudget::THIRTY.evaluate(&window(&[33.0; 10]));
        let interval = 1000.0 / 30.0;
        assert!((verdict.p99_limit_ms - interval * 1.1).abs() < 1e-9);
        assert!((verdict.low1_limit_ms - interval * 1.5).abs() < 1e-9);
        assert!((verdict.hitch_limit_ms - interval * 4.0).abs() < 1e-9);
    }

    #[test]
    fn figures_are_judged_as_given() {
        // The dump path: a measured mean from every frame, percentiles from
        // the worst frame of each interval. The rules are the same.
        let verdict = FrameBudget::THIRTY.judge(Figures {
            samples: 3600,
            mean_ms: Some(32.0),
            p99_ms: Some(34.0),
            low1_ms: Some(34.0),
            max_ms: Some(34.0),
            over_budget_samples: 0,
            std_dev_ms: Some(0.5),
        });
        assert!(verdict.met, "{:?}", verdict.failures);
        assert_eq!(verdict.samples, 3600);
        // A mean that is fine but a p99 that is not: still not met.
        let verdict = FrameBudget::THIRTY.judge(Figures {
            samples: 100,
            mean_ms: Some(32.0),
            p99_ms: Some(90.0),
            low1_ms: Some(90.0),
            max_ms: Some(90.0),
            ..Figures::default()
        });
        assert!(!verdict.met);
        assert!(
            verdict
                .failures
                .iter()
                .any(|f| f.contains("99th percentile"))
        );
    }
}

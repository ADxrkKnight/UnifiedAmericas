//! The per-frame dump (`VICTORY_FRAMETIME_DUMP_FRAMES=1`): one row per
//! presented frame.
//!
//! The interval dump ([`crate::dump`]) cannot give a per-frame 1 % low: its
//! rows are one-second summaries of each interval's worst frame. This module
//! reads the file the engine writes beside it, where every presented frame is
//! its own row, and computes the figures that need every frame:
//!
//! - the mean rate and frame time;
//! - the 50th, 95th, 99th and 99.9th percentile of frame time;
//! - the 1 % and 0.1 % lows, as the mean of the slowest 1 % and 0.1 % of
//!   frames (each at least the single worst frame when a run is shorter);
//! - gaps: places where the time between two rows is more than twice the
//!   median frame, so a dropped or stalled frame is visible and counted.
//!
//! Nothing here interpolates or estimates a frame. A run of fewer than 100
//! frames has no honest 1 % low beyond its worst frame, and the report says so
//! by reporting the worst frame as that low.

use std::fmt;

/// One presented frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// Milliseconds since the epoch, as the engine wrote it.
    pub t_ms: u64,
    /// The frame's number, as the engine wrote it.
    pub frame: u64,
    /// How long the frame took, in milliseconds.
    pub ms: f64,
}

/// A parsed per-frame dump.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Frames {
    /// The `#` lines, without the `#`.
    pub metadata: Vec<(String, String)>,
    pub rows: Vec<Frame>,
}

/// Why a per-frame dump could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    /// No header line (a file that is not a per-frame dump).
    NoHeader,
    /// The `ms` column is not in the header.
    MissingMs,
    /// A row has fewer cells than the header.
    ShortRow { line: usize, cells: usize },
    /// A required cell is not a number.
    BadNumber { line: usize, text: String },
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoHeader => f.write_str("no header line; is this a per-frame dump?"),
            Self::MissingMs => f.write_str("the header has no `ms` column"),
            Self::ShortRow { line, cells } => {
                write!(f, "line {line}: {cells} cells for the header's columns")
            }
            Self::BadNumber { line, text } => {
                write!(f, "line {line}: `{text}` is not a number")
            }
        }
    }
}

impl std::error::Error for ParseError {}

/// What a per-frame run measured.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameFigures {
    /// Frames read.
    pub frames: usize,
    /// Seconds from the first row to the last.
    pub seconds: f64,
    /// Frames divided by seconds.
    pub mean_fps: f64,
    /// The mean frame time in milliseconds.
    pub mean_ms: f64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub p999_ms: f64,
    pub max_ms: f64,
    /// The mean of the slowest 1 % of frames, and the rate it implies.
    pub low1_ms: f64,
    pub low1_fps: f64,
    /// The mean of the slowest 0.1 % of frames, and the rate it implies.
    pub low01_ms: f64,
    pub low01_fps: f64,
    /// How many frame-to-frame gaps were longer than twice the median.
    pub gaps: usize,
    /// The longest such gap, in milliseconds (0 when there was none).
    pub longest_gap_ms: f64,
    /// Rows whose timestamp is earlier than the row before: the file's cases
    /// of a clock (or a dump) that is not in time order. No gap is counted
    /// across one, so a file written newest-first cannot report a stall that
    /// never happened.
    pub out_of_order: usize,
}

impl Frames {
    /// Reads a per-frame dump. `#` lines are metadata, `t_ms` and `frame` are
    /// optional, and `ms` is required.
    pub fn parse(text: &str) -> Result<Self, ParseError> {
        let mut metadata = Vec::new();
        let mut header: Option<Vec<String>> = None;
        let mut rows = Vec::new();
        for (index, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if let Some(comment) = line.strip_prefix('#') {
                let comment = comment.trim();
                if let Some((key, value)) = comment.split_once(':') {
                    metadata.push((key.trim().to_owned(), value.trim().to_owned()));
                } else if !comment.is_empty() {
                    metadata.push((comment.to_owned(), String::new()));
                }
                continue;
            }
            let cells: Vec<&str> = line.split(',').map(str::trim).collect();
            let Some(header) = header.as_deref() else {
                if !cells.iter().any(|c| *c == "ms") {
                    return Err(ParseError::MissingMs);
                }
                header = Some(cells.iter().map(|c| (*c).to_owned()).collect());
                continue;
            };
            let line_no = index + 1;
            if cells.len() < header.len() {
                return Err(ParseError::ShortRow {
                    line: line_no,
                    cells: cells.len(),
                });
            }
            let at = |name: &str| header.iter().position(|c| c == name);
            let number = |name: &str| -> Result<Option<f64>, ParseError> {
                let Some(i) = at(name) else {
                    return Ok(None);
                };
                let cell = cells.get(i).copied().unwrap_or("");
                if cell.is_empty() {
                    return Ok(None);
                }
                cell.parse::<f64>()
                    .map(Some)
                    .map_err(|_| ParseError::BadNumber {
                        line: line_no,
                        text: cell.to_owned(),
                    })
            };
            let Some(ms) = number("ms")? else {
                return Err(ParseError::BadNumber {
                    line: line_no,
                    text: String::new(),
                });
            };
            rows.push(Frame {
                t_ms: number("t_ms")?.unwrap_or(0.0).max(0.0) as u64,
                frame: number("frame")?.unwrap_or(0.0).max(0.0) as u64,
                ms,
            });
        }
        let Some(header) = header else {
            return Err(ParseError::NoHeader);
        };
        if !header.iter().any(|c| c == "ms") {
            return Err(ParseError::MissingMs);
        }
        Ok(Self { metadata, rows })
    }

    /// The figures, or `None` for an empty file.
    pub fn figures(&self) -> Option<FrameFigures> {
        if self.rows.is_empty() {
            return None;
        }
        let mut ms: Vec<f64> = self.rows.iter().map(|r| r.ms).collect();
        ms.sort_by(f64::total_cmp);
        let n = ms.len();
        let total: f64 = ms.iter().sum();
        let mean_ms = total / n as f64;
        let first = self.rows.first().map_or(0, |r| r.t_ms);
        let last = self.rows.last().map_or(0, |r| r.t_ms);
        // Wall time from the rows themselves; if the engine wrote no times,
        // the sum of the frames is the same span.
        let seconds = if last > first {
            (last - first) as f64 / 1000.0
        } else {
            total / 1000.0
        };

        // The mean of the slowest `share` of frames, at least one frame.
        let slowest = |share: f64| -> f64 {
            let count = ((n as f64 * share).ceil() as usize).max(1).min(n);
            let sum: f64 = ms[n - count..].iter().sum();
            sum / count as f64
        };
        let low1_ms = slowest(0.01);
        let low01_ms = slowest(0.001);

        // Percentiles by nearest rank: the smallest sample at or above the
        // requested share. No interpolation between frames that were not
        // measured.
        let at = |share: f64| -> f64 {
            let rank = (share * n as f64).ceil() as usize;
            ms[rank.saturating_sub(1).min(n - 1)]
        };

        // Gaps: a jump between rows past twice the median frame. A row's own
        // duration is included in the jump, so the threshold is generous.
        let median = at(0.5);
        // A backwards timestamp means the rows are not in time order, and
        // then no gap between any two of them can be believed: report the
        // ordering defect instead of stalling the run with a figure made up
        // of interval boundaries.
        let out_of_order = self
            .rows
            .windows(2)
            .filter(|pair| {
                let (a, b) = (pair[0], pair[1]);
                a.t_ms != 0 && b.t_ms != 0 && b.t_ms < a.t_ms
            })
            .count();
        let mut gaps = 0;
        let mut longest = 0.0f64;
        if out_of_order == 0 {
            for pair in self.rows.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                if b.t_ms == 0 || a.t_ms == 0 {
                    continue;
                }
                let gap = (b.t_ms - a.t_ms) as f64;
                if gap > 2.0 * median {
                    gaps += 1;
                    longest = longest.max(gap);
                }
            }
        }

        Some(FrameFigures {
            frames: n,
            seconds,
            // The mean frame time is the measurement; the rate it implies is
            // its reciprocal. Dividing frames by the timestamp span would
            // leave the last frame's own duration out and report a rate the
            // mean frame time contradicts.
            mean_fps: if mean_ms > 0.0 { 1000.0 / mean_ms } else { 0.0 },
            mean_ms,
            p50_ms: median,
            p95_ms: at(0.95),
            p99_ms: at(0.99),
            p999_ms: at(0.999),
            max_ms: *ms.last().unwrap_or(&0.0),
            low1_ms,
            low1_fps: if low1_ms > 0.0 { 1000.0 / low1_ms } else { 0.0 },
            low01_ms,
            low01_fps: if low01_ms > 0.0 {
                1000.0 / low01_ms
            } else {
                0.0
            },
            gaps,
            longest_gap_ms: longest,
            out_of_order,
        })
    }
}

/// The capture's own cost, read from the summary dump's `capture_us` and
/// `captured_frames` columns: `(microseconds per frame, frames it recorded)`.
///
/// A build before the per-frame capture has neither column, and this returns
/// `None` rather than a zero that would read as "no overhead".
pub fn capture_overhead(summary_text: &str) -> Option<(f64, u64)> {
    let mut header: Option<Vec<String>> = None;
    let (mut total_us, mut total_frames) = (0.0f64, 0u64);
    for line in summary_text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let cells: Vec<&str> = line.split(',').map(str::trim).collect();
        let Some(header) = header.as_deref() else {
            header = Some(cells.iter().map(|c| (*c).to_owned()).collect());
            continue;
        };
        let at = |name: &str| header.iter().position(|c| c == name);
        if let Some(i) = at("capture_us")
            && let Some(us) = cells.get(i).and_then(|c| c.parse::<f64>().ok())
        {
            total_us += us;
        }
        if let Some(i) = at("captured_frames")
            && let Some(n) = cells.get(i).and_then(|c| c.parse::<u64>().ok())
        {
            total_frames += n;
        }
    }
    if header.is_none() || total_frames == 0 {
        return None;
    }
    Some((total_us / total_frames as f64, total_frames))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dump(rows: &[(u64, f64)]) -> String {
        let mut text =
            String::from("# victory frametime dump\n# capture: per-frame\nt_ms,frame,ms\n");
        for (i, (t, ms)) in rows.iter().enumerate() {
            text.push_str(&format!("{t},{i},{ms}\n"));
        }
        text
    }

    #[test]
    fn a_steady_thirty_reads_back_as_thirty() {
        let rows: Vec<(u64, f64)> = (0..300).map(|i| (i * 33, 33.0)).collect();
        let frames = Frames::parse(&dump(&rows)).unwrap();
        let f = frames.figures().unwrap();
        assert_eq!(f.frames, 300);
        assert!((f.mean_ms - 33.0).abs() < 1e-9);
        assert!((f.mean_fps - 1000.0 / 33.0).abs() < 1e-6);
        assert_eq!(f.p99_ms, 33.0);
        assert_eq!(f.gaps, 0);
        assert_eq!(frames.metadata.len(), 2);
    }

    #[test]
    fn the_one_percent_low_is_the_slowest_measured_frames() {
        // 100 frames: 99 at 16 ms and one at 100 ms -> 1 % low is 100 ms
        // (one frame), 0.1 % low is the same one frame.
        let mut rows: Vec<(u64, f64)> = (0..99).map(|i| (i * 16, 16.0)).collect();
        rows.push((99 * 16, 100.0));
        let f = Frames::parse(&dump(&rows)).unwrap().figures().unwrap();
        assert!((f.low1_ms - 100.0).abs() < 1e-9);
        assert!((f.low01_ms - 100.0).abs() < 1e-9);
        assert!((f.low1_fps - 10.0).abs() < 1e-9);
        assert_eq!(f.max_ms, 100.0);
    }

    #[test]
    fn a_gap_is_counted_when_the_clock_jumps_past_twice_the_median() {
        // 10 frames at 33 ms, then a 500 ms stall.
        let mut rows: Vec<(u64, f64)> = (0..10).map(|i| (i * 33, 33.0)).collect();
        rows.push((9 * 33 + 500, 33.0));
        let f = Frames::parse(&dump(&rows)).unwrap().figures().unwrap();
        assert_eq!(f.gaps, 1);
        assert!((f.longest_gap_ms - 500.0).abs() < 1e-9);
        assert_eq!(f.out_of_order, 0);
    }

    #[test]
    fn a_file_written_newest_first_reports_its_order_not_false_gaps() {
        // What the engine wrote before the drain wrote rows oldest first: each
        // second's rows descended, then the next second began above them.
        let rows = [(1000u64, 33.0), (967, 33.0), (934, 33.0), (2000, 33.0)];
        let f = Frames::parse(&dump(&rows)).unwrap().figures().unwrap();
        assert_eq!(f.out_of_order, 2);
        assert_eq!(f.gaps, 0);
        assert_eq!(f.longest_gap_ms, 0.0);
    }

    #[test]
    fn a_file_without_a_usable_ms_column_is_refused() {
        assert_eq!(
            Frames::parse("t_ms,frame\n1,2\n"),
            Err(ParseError::MissingMs)
        );
        assert_eq!(Frames::parse(""), Err(ParseError::NoHeader));
        assert!(matches!(
            Frames::parse("t_ms,ms\n1,fast\n"),
            Err(ParseError::BadNumber { .. })
        ));
    }

    #[test]
    fn overhead_comes_from_the_summary_columns_and_is_absent_without_them() {
        let summary = "t_ms,frame,capture_us,captured_frames\n\
                       1,0,300.0,30\n2,1,300.0,30\n";
        let (us, frames) = capture_overhead(summary).unwrap();
        assert!((us - 10.0).abs() < 1e-9);
        assert_eq!(frames, 60);
        assert_eq!(capture_overhead("t_ms,frame\n1,0\n"), None);
    }
}

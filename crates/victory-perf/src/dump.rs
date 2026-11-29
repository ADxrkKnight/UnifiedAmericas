//! Reading a frametime dump (`VICTORY_FRAMETIME_DUMP`).
//!
//! The engine writes one CSV row per summary interval, not one per frame.
//! That sets what can honestly be said about a dump: frames, the seconds they
//! took, the mean frame time and rate, the worst frame, and the distribution
//! of each interval's worst frame. A per-frame 1 % low cannot be recovered
//! from interval summaries, so [`DumpSummary`] does not report one; run with
//! a one-frame interval, or read the engine's own counter, when per-frame
//! figures are wanted.
//!
//! The parser takes the columns it needs by name, so a dump from a build with
//! more columns still reads, and a dump missing one says which.

use std::fmt;
use std::path::Path;

use crate::budget::{Figures, FrameBudget, Verdict};
use crate::stats::FrameStats;

/// One summary interval of a dump.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Row {
    /// Milliseconds since the epoch, as the engine wrote it.
    pub t_ms: u128,
    /// The engine's frame counter.
    pub frame: u64,
    /// Frames in this interval.
    pub frames: u64,
    /// Interval length divided by its frames.
    pub ms_per_frame: f64,
    /// The slowest frame of the interval, measured at every present.
    pub frame_ms_max: f64,
    /// The mean frame of the interval, measured at every present.
    pub frame_ms_avg: f64,
}

/// A parsed dump.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Dump {
    /// The `#` lines, without the `#`.
    pub metadata: Vec<(String, String)>,
    pub rows: Vec<Row>,
}

/// Why a dump could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    /// No header line (a file that is not a frametime dump).
    NoHeader,
    /// A column the analysis needs is not in the header.
    MissingColumn(&'static str),
    /// A row has fewer cells than the header.
    ShortRow {
        line: usize,
        cells: usize,
        columns: usize,
    },
    /// A required cell is not a number.
    BadNumber {
        line: usize,
        column: &'static str,
        value: String,
    },
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoHeader => write!(f, "no header line: not a frametime dump"),
            Self::MissingColumn(column) => write!(f, "the dump has no {column} column"),
            Self::ShortRow {
                line,
                cells,
                columns,
            } => {
                write!(f, "line {line}: {cells} cells for {columns} columns")
            }
            Self::BadNumber {
                line,
                column,
                value,
            } => {
                write!(f, "line {line}: {column} is not a number: {value:?}")
            }
        }
    }
}

impl std::error::Error for ParseError {}

/// What a dump came to.
#[derive(Debug, Clone, PartialEq)]
pub struct DumpSummary {
    pub intervals: usize,
    pub frames: u64,
    /// Seconds the frames took, from the intervals' own figures.
    pub seconds: f64,
    pub mean_ms: f64,
    pub mean_fps: f64,
    /// The slowest single frame in the dump.
    pub worst_ms: f64,
    /// Intervals whose worst frame was slower than the budget's interval.
    pub intervals_over_budget: usize,
    /// One sample per interval: its worst frame.
    pub interval_maxima: FrameStats,
}

/// A summary and the verdict it earned.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub summary: DumpSummary,
    pub verdict: Verdict,
    pub metadata: Vec<(String, String)>,
}

impl Dump {
    /// Parses a dump, with its metadata lines.
    pub fn parse(text: &str) -> Result<Self, ParseError> {
        let mut metadata = Vec::new();
        let mut header: Option<Vec<&str>> = None;
        let mut indexes = Columns::default();
        let mut rows = Vec::new();
        for (n, raw) in text.lines().enumerate() {
            let line = raw.trim_end_matches('\r');
            if line.trim().is_empty() {
                continue;
            }
            if let Some(rest) = line.strip_prefix('#') {
                let rest = rest.trim();
                if let Some((key, value)) = rest.split_once(':') {
                    metadata.push((key.trim().to_owned(), value.trim().to_owned()));
                } else if !rest.is_empty() {
                    metadata.push((rest.to_owned(), String::new()));
                }
                continue;
            }
            let cells: Vec<&str> = line.split(',').collect();
            if header.is_none() {
                indexes = Columns::find(&cells)?;
                header = Some(cells);
                continue;
            }
            let columns = header.as_ref().map_or(0, Vec::len);
            if cells.len() < columns {
                return Err(ParseError::ShortRow {
                    line: n + 1,
                    cells: cells.len(),
                    columns,
                });
            }
            rows.push(indexes.row(&cells, n + 1)?);
        }
        header.ok_or(ParseError::NoHeader)?;
        Ok(Self { metadata, rows })
    }

    /// Reads a dump from disk.
    pub fn from_path(path: &Path) -> std::io::Result<Result<Self, ParseError>> {
        let text = std::fs::read_to_string(path)?;
        Ok(Self::parse(&text))
    }

    /// The dump's figures, or `None` when it holds no frames.
    pub fn summary(&self) -> Option<DumpSummary> {
        let frames: u64 = self.rows.iter().map(|r| r.frames).sum();
        if self.rows.is_empty() || frames == 0 {
            return None;
        }
        // Each interval's frames took `frame_ms_avg` each where the engine
        // measured them, and `ms_per_frame` otherwise: the seconds are the
        // sum of what was actually measured, not a wall-clock difference
        // that would count time the title spent paused.
        let (mut weighted_ms, mut weighed_frames) = (0.0, 0u64);
        let mut maxima = FrameStats::new(self.rows.len().max(1));
        let mut worst = 0.0f64;
        for row in &self.rows {
            let per_frame = if row.frame_ms_avg > 0.0 {
                row.frame_ms_avg
            } else {
                row.ms_per_frame
            };
            weighted_ms += per_frame * row.frames as f64;
            weighed_frames += row.frames;
            worst = worst.max(row.frame_ms_max);
            maxima.push(row.frame_ms_max);
        }
        let mean_ms = if weighed_frames > 0 {
            weighted_ms / weighed_frames as f64
        } else {
            0.0
        };
        let seconds = weighted_ms / 1000.0;
        Some(DumpSummary {
            intervals: self.rows.len(),
            frames,
            seconds,
            mean_ms,
            mean_fps: if mean_ms > 0.0 { 1000.0 / mean_ms } else { 0.0 },
            worst_ms: worst,
            intervals_over_budget: 0,
            interval_maxima: maxima,
        })
    }

    /// The dump against `budget`.
    ///
    /// The verdict is on each interval's worst frame as well as on the mean,
    /// so a run with good averages and regular hitches does not pass: that is
    /// the stutter this project is about.
    pub fn report(&self, budget: &FrameBudget) -> Option<Report> {
        let mut summary = self.summary()?;
        let interval = budget.interval_ms();
        summary.intervals_over_budget = self
            .rows
            .iter()
            .filter(|row| row.frame_ms_max > interval)
            .count();
        // The mean is over every frame the dump counted, as the engine
        // measured it. The percentiles come from each interval's worst frame:
        // a dump does not hold per-frame times, so that is the finest sample
        // it can offer, and judging a run by its worst frames cannot flatter
        // it. The two are kept apart rather than mixed into one distribution.
        let verdict = budget.judge(Figures {
            samples: summary.frames as usize,
            mean_ms: Some(summary.mean_ms),
            p99_ms: summary.interval_maxima.p99(),
            low1_ms: summary.interval_maxima.one_percent_low(),
            max_ms: Some(summary.worst_ms),
            over_budget_samples: summary.intervals_over_budget,
            std_dev_ms: summary.interval_maxima.std_dev(),
        });
        Some(Report {
            summary,
            verdict,
            metadata: self.metadata.clone(),
        })
    }
}

/// Where each column the analysis needs is.
#[derive(Debug, Default, Clone, Copy)]
struct Columns {
    t_ms: usize,
    frame: usize,
    frames: usize,
    ms_per_frame: usize,
    frame_ms_max: usize,
    frame_ms_avg: usize,
}

impl Columns {
    fn find(header: &[&str]) -> Result<Self, ParseError> {
        let at = |name: &'static str| -> Result<usize, ParseError> {
            header
                .iter()
                .position(|cell| *cell == name)
                .ok_or(ParseError::MissingColumn(name))
        };
        Ok(Self {
            t_ms: at("t_ms")?,
            frame: at("frame")?,
            frames: at("frames")?,
            ms_per_frame: at("ms_per_frame")?,
            frame_ms_max: at("frame_ms_max")?,
            frame_ms_avg: at("frame_ms_avg")?,
        })
    }

    fn row(&self, cells: &[&str], line: usize) -> Result<Row, ParseError> {
        let number = |column: &'static str, at: usize| -> Result<f64, ParseError> {
            let raw = cells[at].trim();
            raw.parse::<f64>().map_err(|_| ParseError::BadNumber {
                line,
                column,
                value: raw.to_owned(),
            })
        };
        // Counters are written as integers but may carry `.000`: widening
        // through f64 would lose precision on a long session's t_ms.
        let integer = |column: &'static str, at: usize| -> Result<u128, ParseError> {
            let raw = cells[at].trim();
            raw.parse::<u128>().map_err(|_| ParseError::BadNumber {
                line,
                column,
                value: raw.to_owned(),
            })
        };
        Ok(Row {
            t_ms: integer("t_ms", self.t_ms)?,
            frame: u64::try_from(integer("frame", self.frame)?).unwrap_or(u64::MAX),
            // Written with three decimals by the engine (`9.000`), so it is
            // read as a number and rounded, not as an integer literal.
            frames: number("frames", self.frames)?.max(0.0).round() as u64,
            ms_per_frame: number("ms_per_frame", self.ms_per_frame)?,
            frame_ms_max: number("frame_ms_max", self.frame_ms_max)?,
            frame_ms_avg: number("frame_ms_avg", self.frame_ms_avg)?,
        })
    }
}

impl Report {
    /// The report as JSON, written by hand so the crate needs no serialiser.
    pub fn to_json(&self) -> String {
        let mut out = String::from("{\n");
        let v = &self.verdict;
        let s = &self.summary;
        out.push_str(&format!("  \"target_fps\": {},\n", v.target_fps));
        out.push_str(&format!("  \"interval_ms\": {:.4},\n", v.interval_ms));
        out.push_str(&format!("  \"met\": {},\n", v.met));
        out.push_str("  \"failures\": [");
        for (n, failure) in v.failures.iter().enumerate() {
            if n > 0 {
                out.push_str(", ");
            }
            out.push('"');
            out.push_str(&escape(failure));
            out.push('"');
        }
        out.push_str("],\n");
        out.push_str(&format!("  \"intervals\": {},\n", s.intervals));
        out.push_str(&format!("  \"frames\": {},\n", s.frames));
        out.push_str(&format!("  \"seconds\": {:.3},\n", s.seconds));
        out.push_str(&format!("  \"mean_ms\": {:.4},\n", s.mean_ms));
        out.push_str(&format!("  \"mean_fps\": {:.4},\n", s.mean_fps));
        out.push_str(&format!("  \"worst_ms\": {:.4},\n", s.worst_ms));
        out.push_str(&format!(
            "  \"intervals_over_budget\": {},\n",
            s.intervals_over_budget
        ));
        out.push_str(&format!(
            "  \"interval_max_p99_ms\": {:.4},\n",
            s.interval_maxima.p99().unwrap_or(0.0)
        ));
        out.push_str("  \"metadata\": {");
        for (n, (key, value)) in self.metadata.iter().enumerate() {
            if n > 0 {
                out.push(',');
            }
            out.push_str(&format!("\"{}\": \"{}\"", escape(key), escape(value)));
        }
        out.push_str("}\n}\n");
        out
    }
}

/// Escapes a string for a JSON value.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: &str = "t_ms,frame,frames,fps,ms_per_frame,frame_ms_max,frame_ms_avg,\
cpu_prepare_ms,gpu_ms,gpu_pct,copies_ms,copies_mb,textures_ms,textures_mb,\
copyback_ms,copyback_mb,draws,dropped,making,indirect,heap_passes,heap_ms,\
texture_refresh_ms,card_passes,card_compares,card_sent_mb,card_ranges,\
card_pieces,card_fetched,card_fetched_mb,card_waits,card_wait_ms,\
twins_into_depth,twins_into_colour,depth_planes,ram_mb,cpu_pct";

    fn row(t_ms: u128, frames: u64, avg: f64, max: f64) -> String {
        // Every other column is zero, and cpu_pct is empty.
        let mut cells = vec![
            t_ms.to_string(),
            (t_ms / 33).to_string(),
            frames.to_string(),
            (1000.0 / avg).to_string(),
            avg.to_string(),
            max.to_string(),
            avg.to_string(),
        ];
        cells.extend(std::iter::repeat_n("0".to_string(), 30));
        cells.push(String::new());
        cells.join(",")
    }

    fn dump() -> String {
        format!(
            "# victory frametime dump\n# gpu: NVIDIA GeForce RTX 4070 (12282 MiB)\n#\n{HEADER}\n{}\n{}\n{}\n",
            row(1000, 30, 32.0, 33.0),
            row(2000, 30, 32.0, 90.0),
            row(3000, 30, 32.0, 33.0),
        )
    }

    #[test]
    fn a_dump_reads_into_frames_and_seconds() {
        let dump = Dump::parse(&dump()).unwrap();
        assert_eq!(dump.rows.len(), 3);
        assert_eq!(dump.rows[1].frame_ms_max, 90.0);
        assert_eq!(
            dump.metadata[0],
            ("victory frametime dump".into(), String::new())
        );
        assert_eq!(dump.metadata[1].0, "gpu");
        let summary = dump.summary().unwrap();
        assert_eq!(summary.intervals, 3);
        assert_eq!(summary.frames, 90);
        assert!((summary.seconds - 2.88).abs() < 1e-9);
        assert!((summary.mean_ms - 32.0).abs() < 1e-9);
        assert!((summary.mean_fps - 1000.0 / summary.mean_ms).abs() < 1e-9);
        assert_eq!(summary.worst_ms, 90.0);
        assert_eq!(summary.interval_maxima.len(), 3);
    }

    #[test]
    fn a_hitch_in_one_interval_is_counted_and_costs_the_verdict() {
        let dump = Dump::parse(&dump()).unwrap();
        let report = dump.report(&FrameBudget::THIRTY).unwrap();
        assert_eq!(report.summary.intervals_over_budget, 1);
        assert_eq!(report.verdict.over_budget_samples, 1);
        assert!(!report.verdict.met, "a 90 ms interval is a hitch");
        assert!(report.verdict.failures.iter().any(|f| f.contains("1% low")));
    }

    #[test]
    fn a_clean_run_of_thirty_fps_meets_the_budget() {
        // A mean of 33.3 ms and no frame over 33.333 ms: 30 FPS held.
        let rows: Vec<String> = (0..60)
            .map(|n| row(1000 + n * 1000, 30, 33.3, 33.2))
            .collect();
        let text = format!("# dump\n{HEADER}\n{}\n", rows.join("\n"));
        let report = Dump::parse(&text)
            .unwrap()
            .report(&FrameBudget::THIRTY)
            .unwrap();
        assert!(report.verdict.met, "{:?}", report.verdict.failures);
        assert_eq!(report.summary.intervals_over_budget, 0);
    }

    #[test]
    fn the_json_is_well_formed_and_escaped() {
        let text = format!(
            "# gpu: a \"quoted\" name\\path\n{HEADER}\n{}\n",
            row(1000, 30, 33.0, 34.0)
        );
        let report = Dump::parse(&text)
            .unwrap()
            .report(&FrameBudget::THIRTY)
            .unwrap();
        let json = report.to_json();
        assert!(json.contains("\"met\": true"));
        assert!(json.contains("\\\"quoted\\\""), "{json}");
        assert!(json.contains("\\\\path"), "backslashes are escaped: {json}");
        assert!(json.contains("\"frames\": 30"));
        assert_eq!(json.matches('"').count() % 2, 0, "balanced quotes");
        // Braces balance, as a cheap structural check without a parser.
        assert_eq!(json.matches('{').count(), json.matches('}').count());
        assert_eq!(json.matches('[').count(), json.matches(']').count());
    }

    #[test]
    fn a_file_that_is_not_a_dump_says_so() {
        assert_eq!(
            Dump::parse("hello\nworld\n"),
            Err(ParseError::MissingColumn("t_ms"))
        );
        assert_eq!(Dump::parse(""), Err(ParseError::NoHeader));
        assert_eq!(Dump::parse("# only metadata\n"), Err(ParseError::NoHeader));
    }

    #[test]
    fn a_missing_column_is_named() {
        let text = "t_ms,frame,frames,ms_per_frame,frame_ms_max\n1,2,3,4,5\n";
        assert_eq!(
            Dump::parse(text),
            Err(ParseError::MissingColumn("frame_ms_avg"))
        );
    }

    #[test]
    fn a_short_or_unreadable_row_is_reported_with_its_line() {
        let text = format!("{HEADER}\n1,2,3\n");
        assert!(matches!(
            Dump::parse(&text),
            Err(ParseError::ShortRow { line: 2, .. })
        ));
        // A full-width row whose ms_per_frame is not a number.
        let bad = row(1, 30, 33.0, 34.0).replace(",33,", ",thirty-three,");
        let text = format!("{HEADER}\n{bad}\n");
        assert!(matches!(
            Dump::parse(&text),
            Err(ParseError::BadNumber {
                line: 2,
                column: "ms_per_frame",
                ..
            })
        ));
    }

    #[test]
    fn an_empty_dump_has_no_summary() {
        let text = format!("{HEADER}\n");
        let dump = Dump::parse(&text).unwrap();
        assert!(dump.rows.is_empty());
        assert!(dump.summary().is_none());
        assert!(dump.report(&FrameBudget::THIRTY).is_none());
    }

    #[test]
    fn crlf_dumps_and_blank_lines_read() {
        let text = format!(
            "# dump\r\n\r\n{HEADER}\r\n{}\r\n",
            row(1000, 30, 33.0, 34.0)
        );
        let dump = Dump::parse(&text).unwrap();
        assert_eq!(dump.rows.len(), 1);
        assert_eq!(dump.rows[0].t_ms, 1000);
    }

    #[test]
    fn a_column_added_later_does_not_break_reading() {
        let text = format!(
            "{HEADER},something_new\n1,33,30,30,33,34,33,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,7\n"
        );
        let dump = Dump::parse(&text).unwrap();
        assert_eq!(dump.rows.len(), 1);
        assert_eq!(dump.rows[0].frame_ms_max, 34.0);
    }
}

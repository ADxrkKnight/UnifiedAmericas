//! `victory-bench`: measurement, not estimation.
//!
//! Four commands, each of which reports figures it read and nothing else:
//!
//! - `dump`: a frametime dump written by the engine (`VICTORY_FRAMETIME_DUMP`)
//!   against the 30 FPS budget: mean, p99, 1 % low, the worst frame, and how
//!   many intervals went past 33.33 ms.
//! - `cache`: what a cache directory holds, and what bringing it under a
//!   budget removes (the same policy the engine applies at open).
//! - `watch`: a program started and sampled while it runs: wall time, average
//!   and peak private bytes, working set, and CPU time. For a title run this
//!   is the RAM and CPU column of a benchmark table.
//! - `alloc`: mimalloc against the process heap on fixed allocation patterns,
//!   which is the only measurement the allocator port can be judged by here.
//!
//! Figures this tool does not read are not printed. GPU utilisation, VRAM,
//! temperatures and power are not measured here: they need performance
//! counters or vendor APIs that this tool does not open, and a report must
//! not guess them.

mod alloc;
mod gpu;
mod watch;

use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use victory_perf::FrameBudget;
use victory_perf::dump::Dump;
use victory_perf::frames::{self, Frames};

#[derive(Parser)]
#[command(
    name = "victory-bench",
    version,
    about = "Measure a run: frametime dumps, cache budgets, process memory"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Read a frametime dump and judge it against a frame-rate budget.
    Dump {
        /// The CSV the engine wrote (`VICTORY_FRAMETIME_DUMP`).
        path: PathBuf,
        /// The target frame rate.
        #[arg(long, default_value_t = 30.0)]
        fps: f64,
        /// Print the report as JSON as well as the table.
        #[arg(long)]
        json: bool,
        /// The per-frame file (`…-frames.csv`), written beside the summary
        /// when `VICTORY_FRAMETIME_DUMP_FRAMES=1` is set.
        #[arg(long)]
        frames: Option<PathBuf>,
        /// Only frames from the first interval whose draw count reaches this
        /// many: a workload gate that leaves menus, loading and cutscenes out
        /// (`0`: every frame). Needs the summary and the per-frame file.
        #[arg(long, default_value_t = 0)]
        min_draws: u64,
    },
    /// Measure a cache directory, and optionally bring it under a budget.
    Cache {
        /// The cache directory.
        path: PathBuf,
        /// The byte budget in MiB (0: no cap).
        #[arg(long, default_value_t = 4096)]
        budget_mb: u64,
        /// Remove the oldest entries until the budget is met.
        #[arg(long)]
        prune: bool,
    },
    /// Measure mimalloc against the process heap on fixed patterns.
    Alloc {
        /// Rounds per pattern; the median round is reported.
        #[arg(long, default_value_t = 5)]
        rounds: usize,
        /// Print the measurements as JSON as well as the table.
        #[arg(long)]
        json: bool,
    },
    /// Start a program and sample it while it runs.
    Watch {
        /// Sampling interval in milliseconds.
        #[arg(long, default_value_t = 250)]
        interval_ms: u64,
        /// Print the result as JSON as well as the table.
        #[arg(long)]
        json: bool,
        /// Also read the card: PDH utilisation and local VRAM, NVML
        /// temperature and power.
        #[arg(long)]
        gpu: bool,
        /// The program and its arguments, after `--`.
        #[arg(last = true, required = true)]
        program: Vec<String>,
    },
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Dump {
            path,
            fps,
            json,
            frames,
            min_draws,
        } => dump(&path, fps, json, frames.as_deref(), min_draws),
        Command::Cache {
            path,
            budget_mb,
            prune,
        } => cache(&path, budget_mb, prune),
        Command::Alloc { rounds, json } => {
            alloc::run(rounds, json);
            Ok(())
        }
        Command::Watch {
            interval_ms,
            json,
            gpu,
            program,
        } => watch::run(&program, interval_ms, json, gpu),
    }
}

/// Reads and reports a dump: either the summary intervals, or the per-frame
/// file when that is what was given (`--frames`, or a `…-frames.csv` path).
fn dump(
    path: &std::path::Path,
    fps: f64,
    json: bool,
    frames_path: Option<&std::path::Path>,
    min_draws: u64,
) -> Result<()> {
    let path_is_frames = path
        .to_string_lossy()
        .to_ascii_lowercase()
        .contains("-frames");
    if let Some(file) = frames_path.or(path_is_frames.then_some(path)) {
        // An explicit --frames means `path` is the summary, for the capture's
        // own overhead; a frames path given alone has no summary to read.
        let summary = frames_path.map(|_| path);
        return frames_report(file, summary, json, min_draws);
    }
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let dump = Dump::parse(&text).with_context(|| format!("parsing {}", path.display()))?;
    let budget = FrameBudget::fps(fps);
    let Some(report) = dump.report(&budget) else {
        anyhow::bail!("{} holds no frames", path.display());
    };
    let s = &report.summary;
    let v = &report.verdict;

    for (key, value) in &report.metadata {
        if matches!(
            key.as_str(),
            "gpu" | "cpu" | "driver" | "display" | "os" | "ram"
        ) {
            println!("{key:<14} {value}");
        }
    }
    println!();
    println!("{:<28} {:>12}", "metric", "value");
    println!("{:<28} {:>12}", "intervals", s.intervals);
    println!("{:<28} {:>12}", "frames", s.frames);
    println!("{:<28} {:>12.3}", "seconds", s.seconds);
    println!("{:<28} {:>12.2}", "mean FPS", s.mean_fps);
    println!("{:<28} {:>12.2}", "mean frame (ms)", s.mean_ms);
    println!(
        "{:<28} {:>12.2}",
        "p99 of interval maxima",
        v.p99_ms.unwrap_or(0.0)
    );
    println!("{:<28} {:>12.2}", "1% low (ms)", v.low1_ms.unwrap_or(0.0));
    println!("{:<28} {:>12.2}", "worst frame (ms)", s.worst_ms);
    println!(
        "{:<28} {:>12.2}",
        "std dev of maxima (ms)",
        v.std_dev_ms.unwrap_or(0.0)
    );
    println!(
        "{:<28} {:>12}",
        "intervals over budget", s.intervals_over_budget
    );
    println!(
        "{:<28} {:>12.2} %",
        "intervals over budget",
        100.0 * s.intervals_over_budget as f64 / s.intervals.max(1) as f64
    );
    println!();
    println!(
        "target {} FPS ({:.2} ms): {}",
        v.target_fps,
        v.interval_ms,
        if v.met { "MET" } else { "NOT MET" }
    );
    for failure in &v.failures {
        println!("  - {failure}");
    }
    println!();
    println!("note: a dump holds one row per summary interval, so the percentiles");
    println!("      above are of each interval's worst frame, not of every frame.");

    if json {
        println!();
        println!("{}", report.to_json());
    }
    Ok(())
}

/// Reports a per-frame capture: the figures a summary cannot give.
fn frames_report(
    file: &std::path::Path,
    summary: Option<&std::path::Path>,
    json: bool,
    min_draws: u64,
) -> Result<()> {
    let text =
        std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
    let text = if min_draws > 0 {
        let summary = summary.context(
            "--min-draws needs the summary CSV too: pass --frames <summary> with the per-frame file",
        )?;
        let summary_text = std::fs::read_to_string(summary)
            .with_context(|| format!("reading {}", summary.display()))?;
        let first = first_draw_frame(&summary_text, min_draws).with_context(|| {
            format!(
                "{} has no interval with {min_draws} draws or more",
                summary.display()
            )
        })?;
        println!(
            "gameplay gate  first frame with {min_draws} draws or more: {first} (earlier frames left out)"
        );
        only_from_frame(&text, first)
    } else {
        text
    };
    let parsed = Frames::parse(&text).with_context(|| format!("parsing {}", file.display()))?;
    let f = parsed
        .figures()
        .with_context(|| format!("{} holds no frames", file.display()))?;

    println!("capture        per frame ({})", file.display());
    println!("frames         {}", f.frames);
    println!("seconds        {:.3}", f.seconds);
    println!("mean FPS       {:.2}", f.mean_fps);
    println!(
        "1% low FPS     {:.2}  ({:.2} ms mean of the slowest 1%)",
        f.low1_fps, f.low1_ms
    );
    println!(
        "0.1% low FPS   {:.2}  ({:.2} ms mean of the slowest 0.1%)",
        f.low01_fps, f.low01_ms
    );
    println!();
    println!("{:<28} {:>12}", "frame time", "ms");
    println!("{:<28} {:>12.2}", "mean", f.mean_ms);
    println!("{:<28} {:>12.2}", "p50", f.p50_ms);
    println!("{:<28} {:>12.2}", "p95", f.p95_ms);
    println!("{:<28} {:>12.2}", "p99", f.p99_ms);
    println!("{:<28} {:>12.2}", "p99.9", f.p999_ms);
    println!("{:<28} {:>12.2}", "max", f.max_ms);
    println!();
    println!("{:<28} {:>12}", "gaps (> 2x median)", f.gaps);
    if f.gaps > 0 {
        println!("{:<28} {:>12.2}", "longest gap (ms)", f.longest_gap_ms);
    }

    if let Some(summary) = summary {
        let text = std::fs::read_to_string(summary)
            .with_context(|| format!("reading {}", summary.display()))?;
        match frames::capture_overhead(&text) {
            Some((us, frames)) => {
                println!(
                    "{:<28} {:>12.3} us/frame over {frames} frames",
                    "capture overhead", us
                );
            }
            None => println!("{:<28} {:>12}", "capture overhead", "not recorded"),
        }
    } else {
        println!(
            "{:<28} {:>12}",
            "capture overhead", "pass --frames <summary>"
        );
    }
    println!();
    println!("note: the 1% and 0.1% lows are of real frames, not of interval maxima.");

    if json {
        println!();
        println!(
            "{{\"frames\":{},\"seconds\":{:.3},\"mean_fps\":{:.3},\"mean_ms\":{:.3},\"p50_ms\":{:.3},\"p95_ms\":{:.3},\"p99_ms\":{:.3},\"p999_ms\":{:.3},\"max_ms\":{:.3},\"low1_ms\":{:.3},\"low1_fps\":{:.3},\"low01_ms\":{:.3},\"low01_fps\":{:.3},\"gaps\":{},\"longest_gap_ms\":{:.3}}}",
            f.frames,
            f.seconds,
            f.mean_fps,
            f.mean_ms,
            f.p50_ms,
            f.p95_ms,
            f.p99_ms,
            f.p999_ms,
            f.max_ms,
            f.low1_ms,
            f.low1_fps,
            f.low01_ms,
            f.low01_fps,
            f.gaps,
            f.longest_gap_ms
        );
    }
    Ok(())
}

/// The frame number of the first summary interval whose `draws` reaches
/// `min_draws`. The summary's header names its columns.
fn first_draw_frame(summary: &str, min_draws: u64) -> Option<u64> {
    let mut lines = summary.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty());
    let header = lines.next()?;
    let columns: Vec<&str> = header.split(',').map(str::trim).collect();
    let frame = columns.iter().position(|c| *c == "frame")?;
    let draws = columns.iter().position(|c| *c == "draws")?;
    for line in lines {
        let cells: Vec<&str> = line.split(',').collect();
        let drawn: f64 = cells.get(draws)?.trim().parse().ok()?;
        if drawn >= min_draws as f64 {
            return cells.get(frame)?.trim().parse().ok();
        }
    }
    None
}

/// The per-frame dump's comment lines and the rows whose frame (column 1)
/// is at or after `first`.
fn only_from_frame(text: &str, first: u64) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        if line.starts_with('#') {
            out.push_str(line);
            out.push('\n');
            continue;
        }
        match line.split(',').nth(1).and_then(|f| f.trim().parse::<u64>().ok()) {
            Some(frame) if frame < first => {}
            Some(_) => {
                out.push_str(line);
                out.push('\n');
            }
            // A header or a note: kept, the parser needs it.
            None => {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    out
}

/// Measures (and optionally prunes) a cache directory.
fn cache(path: &std::path::Path, budget_mb: u64, prune: bool) -> Result<()> {
    let budget = budget_mb << 20;
    let before = victory_mem::disk::measure(path)
        .with_context(|| format!("measuring {}", path.display()))?;
    println!("cache          {}", path.display());
    println!("entries        {}", before.files);
    println!("bytes          {} ({} MiB)", before.bytes, before.mib());
    println!("budget         {} MiB", budget_mb);
    if prune {
        let report = victory_mem::disk::prune(path, budget)
            .with_context(|| format!("pruning {}", path.display()))?;
        println!();
        println!(
            "removed        {} entries, {} MiB",
            report.removed_files,
            report.removed_bytes >> 20
        );
        println!(
            "kept           {} entries, {} MiB",
            report.kept.files,
            report.kept.mib()
        );
        println!(
            "too new        {} (inside the writer grace period)",
            report.too_new
        );
        println!("failed         {}", report.failed);
        println!(
            "under budget   {}",
            if report.under_budget { "yes" } else { "no" }
        );
    }
    Ok(())
}

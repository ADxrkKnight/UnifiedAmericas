//! A program started and sampled while it runs.
//!
//! What is read: the child's wall time, its private bytes and working set
//! (`victory_mem::sample_process`), and its CPU time from `GetProcessTimes`.
//! With `--gpu`, also the card through [`crate::gpu`]: PDH for the process's
//! 3D utilisation and local VRAM, NVML for temperature and power. A metric
//! that is unavailable is printed as unavailable, never as zero.
//!
//! A title that relaunches itself starts a *new* process, which this tool
//! does not follow: the run it watches is the one it started.

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use victory_mem::sample;

/// CPU time a process has used, in 100 ns ticks (kernel and user).
#[cfg(windows)]
fn cpu_ticks(pid: u32) -> Option<u64> {
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME};
    use windows_sys::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    fn ticks(time: FILETIME) -> u64 {
        (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
    }

    // SAFETY: a handle of our own, read from and closed below.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return None;
    }
    let (mut creation, mut exit, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: four structures of ours, filled by the call.
    let ok =
        unsafe { GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user) } != 0;
    // SAFETY: the handle was opened here and is not used again.
    unsafe { CloseHandle(handle) };
    ok.then(|| ticks(kernel) + ticks(user))
}

#[cfg(not(windows))]
fn cpu_ticks(_pid: u32) -> Option<u64> {
    None
}

/// What watching a program measured.
struct Watched {
    program: String,
    exit_code: Option<i32>,
    seconds: f64,
    samples: u64,
    /// Private bytes, in bytes.
    private_peak: u64,
    private_sum: u64,
    working_set_peak: u64,
    working_set_sum: u64,
    /// Process CPU time over wall time, as a share of the whole machine.
    cpu_percent: Option<f64>,
    /// The share of one core.
    cpu_percent_of_core: Option<f64>,
    /// The card, when `--gpu` asked for it.
    gpu: Option<crate::gpu::Totals>,
    /// Which GPU sources opened, for the report's header.
    gpu_sources: String,
}

impl Watched {
    fn private_mean(&self) -> u64 {
        self.private_sum.checked_div(self.samples).unwrap_or(0)
    }

    fn working_set_mean(&self) -> u64 {
        self.working_set_sum.checked_div(self.samples).unwrap_or(0)
    }
}

/// Starts `program`, samples it, and reports what was measured.
pub fn run(program: &[String], interval_ms: u64, json: bool, gpu_metrics: bool) -> Result<()> {
    let Some((exe, args)) = program.split_first() else {
        bail!("no program given: victory-bench watch -- <program> [args]");
    };
    let started = Instant::now();
    let mut child = Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .spawn()
        .with_context(|| format!("starting {exe}"))?;
    let pid = child.id();
    let interval = Duration::from_millis(interval_ms.max(10));
    let cpu_start = cpu_ticks(pid);
    let mut monitor = gpu_metrics.then(|| crate::gpu::Monitor::open(pid));
    let gpu_sources = monitor
        .as_ref()
        .map(crate::gpu::Monitor::sources)
        .unwrap_or_default();
    let mut gpu_totals = crate::gpu::Totals::default();

    let mut private_peak = 0u64;
    let mut private_sum = 0u64;
    let mut working_set_peak = 0u64;
    let mut working_set_sum = 0u64;
    let mut samples = 0u64;
    // Read while the process is alive: after it exits its accounting may be
    // gone, and a figure read too late must not become "zero CPU".
    let mut cpu_last = cpu_start;

    let exit_code = loop {
        if let Some(sample) = sample::sample_process(pid) {
            private_peak = private_peak.max(sample.private);
            working_set_peak = working_set_peak.max(sample.working_set);
            private_sum = private_sum.saturating_add(sample.private);
            working_set_sum = working_set_sum.saturating_add(sample.working_set);
            samples += 1;
        }
        if let Some(ticks) = cpu_ticks(pid) {
            cpu_last = Some(ticks);
        }
        if let Some(monitor) = monitor.as_mut() {
            gpu_totals.add(monitor.sample());
        }
        match child.try_wait() {
            Ok(Some(status)) => break status.code(),
            Ok(None) => std::thread::sleep(interval),
            Err(error) => bail!("waiting for {exe}: {error}"),
        }
    };
    let seconds = started.elapsed().as_secs_f64();
    let cpu_percent_of_core = match (cpu_start, cpu_last) {
        (Some(start), Some(end)) if seconds > 0.0 => {
            Some((end.saturating_sub(start)) as f64 / 1e7 / seconds * 100.0)
        }
        _ => None,
    };
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
    let watched = Watched {
        program: program.join(" "),
        exit_code,
        seconds,
        samples,
        private_peak,
        private_sum,
        working_set_peak,
        working_set_sum,
        cpu_percent: cpu_percent_of_core.map(|share| share / cores),
        cpu_percent_of_core,
        gpu: gpu_metrics.then_some(gpu_totals),
        gpu_sources,
    };

    if json {
        print_json(&watched);
    } else {
        print_table(&watched);
    }
    Ok(())
}

fn print_table(w: &Watched) {
    println!("program        {}", w.program);
    println!("wall time      {:.3} s", w.seconds);
    println!(
        "exit code      {}",
        w.exit_code
            .map_or_else(|| "killed".to_string(), |c| c.to_string())
    );
    println!("samples        {}", w.samples);
    println!(
        "private        mean {} MiB, peak {} MiB",
        w.private_mean() >> 20,
        w.private_peak >> 20
    );
    println!(
        "working set    mean {} MiB, peak {} MiB",
        w.working_set_mean() >> 20,
        w.working_set_peak >> 20
    );
    match w.cpu_percent {
        Some(percent) => println!(
            "cpu            {:.1} % of the machine ({:.1} % of one core)",
            percent,
            w.cpu_percent_of_core.unwrap_or(0.0)
        ),
        None => println!("cpu            not measured (the process had gone when it was read)"),
    }
    match &w.gpu {
        None => println!("gpu            not asked for (--gpu)"),
        Some(t) => {
            println!("gpu sources    {}", w.gpu_sources);
            println!(
                "gpu samples    {} ({} with no reading)",
                t.samples, t.missing
            );
            match t.utilisation_mean() {
                Some(mean) => println!(
                    "gpu 3d busy    mean {:.1} %, peak {:.1} %",
                    mean, t.utilisation_peak
                ),
                None => println!("gpu 3d busy    unavailable"),
            }
            match t.vram_mean() {
                Some(mean) => println!(
                    "local vram     mean {:.0} MiB, peak {} MiB",
                    mean / (1024.0 * 1024.0),
                    t.vram_peak >> 20
                ),
                None => println!("local vram     unavailable"),
            }
            match t.temperature_mean() {
                Some(mean) => println!(
                    "gpu temp       mean {:.1} C, peak {} C",
                    mean, t.temperature_peak
                ),
                None => println!("gpu temp       unavailable"),
            }
            match t.power_mean() {
                Some(mean) => println!(
                    "gpu power      mean {:.1} W, peak {:.1} W",
                    mean, t.power_peak
                ),
                None => println!("gpu power      unavailable"),
            }
        }
    }
}

fn print_json(w: &Watched) {
    println!("{{");
    println!("  \"program\": \"{}\",", escape(&w.program));
    println!(
        "  \"exit_code\": {},",
        w.exit_code
            .map_or_else(|| "null".to_string(), |c| c.to_string())
    );
    println!("  \"seconds\": {:.3},", w.seconds);
    println!("  \"samples\": {},", w.samples);
    println!("  \"private_mean_bytes\": {},", w.private_mean());
    println!("  \"private_peak_bytes\": {},", w.private_peak);
    println!("  \"working_set_mean_bytes\": {},", w.working_set_mean());
    println!("  \"working_set_peak_bytes\": {},", w.working_set_peak);
    match w.cpu_percent {
        Some(percent) => {
            println!("  \"cpu_percent\": {percent:.3},");
            println!(
                "  \"cpu_percent_of_core\": {:.3},",
                w.cpu_percent_of_core.unwrap_or(0.0)
            );
        }
        None => {
            println!("  \"cpu_percent\": null,");
            println!("  \"cpu_percent_of_core\": null,");
        }
    }
    match &w.gpu {
        None => {
            println!("  \"gpu_percent\": null,");
            println!("  \"vram_bytes\": null,");
            println!("  \"gpu_temperature_c\": null,");
            println!("  \"gpu_power_w\": null,");
            println!("  \"gpu_samples\": null,");
            println!("  \"gpu_missing_samples\": null");
        }
        Some(t) => {
            let number =
                |v: Option<f64>| v.map_or_else(|| "null".to_owned(), |v| format!("{v:.3}"));
            println!("  \"gpu_percent\": {},", number(t.utilisation_mean()));
            println!(
                "  \"vram_bytes\": {},",
                t.vram_mean()
                    .map_or_else(|| "null".to_owned(), |v| format!("{v:.0}"))
            );
            println!(
                "  \"vram_peak_bytes\": {},",
                if t.vram_samples > 0 {
                    t.vram_peak.to_string()
                } else {
                    "null".to_owned()
                }
            );
            println!("  \"gpu_temperature_c\": {},", number(t.temperature_mean()));
            println!(
                "  \"gpu_temperature_peak_c\": {},",
                if t.temperature_samples > 0 {
                    t.temperature_peak.to_string()
                } else {
                    "null".to_owned()
                }
            );
            println!("  \"gpu_power_w\": {},", number(t.power_mean()));
            println!("  \"gpu_samples\": {},", t.samples);
            println!("  \"gpu_missing_samples\": {}", t.missing);
        }
    }
    println!("}}");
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

    #[test]
    fn a_program_that_is_not_there_is_an_error() {
        let program = vec!["definitely-not-a-program-victory".to_string()];
        assert!(run(&program, 10, false, false).is_err());
    }

    #[test]
    fn an_empty_program_is_refused() {
        assert!(run(&[], 10, false, false).is_err());
    }
}

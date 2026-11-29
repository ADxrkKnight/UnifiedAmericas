//! Both allocators, the same allocation patterns, one table.
//!
//! The engine's global allocator is mimalloc (`victory-gpu::heap`, ported from
//! Foxhound). This command measures it against the process heap on patterns
//! drawn from what a frame does: thousands of small blocks per submission,
//! mixed sizes, and the occasional large block. It is a microbenchmark of the
//! allocator alone — it says nothing about a title's frame rate.
//!
//! Each block is written to once at both ends, so the pages are committed and
//! the comparison is of the allocator, not of lazy page faults. Blocks are
//! freed in reverse order (the common shape: a submission's allocations are
//! released together), and every pattern runs several rounds; the table shows
//! the median round.

use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::time::{Duration, Instant};

use mimalloc::MiMalloc;

/// One allocation pattern: how many blocks, of which sizes, in what order.
struct Pattern {
    name: &'static str,
    blocks: usize,
    /// The size of block `i`.
    size: fn(usize) -> usize,
}

/// A small-block churn: the shape of a submission that allocates temporary
/// values for every draw.
const SMALL: Pattern = Pattern {
    name: "small churn (256 B)",
    blocks: 65_536,
    size: |_| 256,
};

/// Mixed small and medium blocks, as a frame's parameter and constant buffers
/// arrive: 64 B to 4 KiB, in an order that is not sorted.
const MIXED: Pattern = Pattern {
    name: "submission mix (64 B-4 KiB)",
    blocks: 16_384,
    size: |i| {
        // A fixed multiplicative sequence, so both allocators see the same
        // order and the run is repeatable.
        let step = (i.wrapping_mul(2_654_435_761) >> 13) & 0x3f;
        64 << (step % 7)
    },
};

/// The other end: a few large blocks, as a staging buffer or a big upload.
const LARGE: Pattern = Pattern {
    name: "large blocks (1 MiB)",
    blocks: 512,
    size: |_| 1 << 20,
};

/// The patterns, in the order the table prints them.
const PATTERNS: [&Pattern; 3] = [&SMALL, &MIXED, &LARGE];

/// Runs one round of `pattern` against `alloc`, returning the time it took and
/// the payload bytes it moved.
fn round(alloc: &dyn GlobalAlloc, pattern: &Pattern) -> (Duration, u64) {
    let mut blocks: Vec<(*mut u8, Layout)> = Vec::with_capacity(pattern.blocks);
    let mut bytes = 0u64;
    let start = Instant::now();
    for i in 0..pattern.blocks {
        let size = (pattern.size)(i).max(1);
        let layout = Layout::from_size_align(size, 8).expect("a valid layout");
        // SAFETY: the layout is valid (non-zero size, a power-of-two align).
        let p = unsafe { alloc.alloc(layout) };
        assert!(!p.is_null(), "{} ran out of memory", pattern.name);
        // Commit the first and last byte, so page faults are not measured as
        // allocator time.
        // SAFETY: `p` points to `size` writable bytes, and `size >= 1`.
        unsafe {
            p.write_volatile(0xA5);
            p.add(size - 1).write_volatile(0x5A);
        }
        black_box(p);
        blocks.push((p, layout));
        bytes += size as u64;
    }
    // Reverse order: a submission frees what it made, newest first.
    for (p, layout) in blocks.into_iter().rev() {
        // SAFETY: `p` came from this allocator with this layout, and is freed
        // once.
        unsafe { alloc.dealloc(p, layout) };
    }
    (start.elapsed(), bytes)
}

/// The median of a small sample: the middle value when sorted.
fn median(mut samples: Vec<Duration>) -> Duration {
    samples.sort_unstable();
    samples[samples.len() / 2]
}

/// Measures both allocators over every pattern.
///
/// `rounds` is how many times each pattern is run; the median round is
/// reported, so one descheduled round does not become the answer.
pub fn run(rounds: usize, json: bool) {
    let rounds = rounds.max(1);
    // One warm-up round each, so neither allocator's first-touch growth of its
    // own arena is in the measurement.
    for pattern in PATTERNS {
        let _ = round(&MiMalloc, pattern);
        let _ = round(&System, pattern);
    }

    let mut rows: Vec<(&'static str, &'static str, Duration, u64)> = Vec::new();
    for pattern in PATTERNS {
        for (name, alloc) in [
            ("mimalloc", &MiMalloc as &dyn GlobalAlloc),
            ("system", &System as &dyn GlobalAlloc),
        ] {
            let mut samples = Vec::with_capacity(rounds);
            let mut bytes = 0;
            for _ in 0..rounds {
                let (elapsed, moved) = round(alloc, pattern);
                samples.push(elapsed);
                bytes = moved;
            }
            rows.push((name, pattern.name, median(samples), bytes));
        }
    }

    println!(
        "{:<10} {:<26} {:>10} {:>12} {:>12}",
        "allocator", "pattern", "ops", "ns/op", "MiB/s"
    );
    for (name, pattern, elapsed, bytes) in &rows {
        let blocks = PATTERNS
            .iter()
            .find(|p| p.name == *pattern)
            .map_or(1, |p| p.blocks);
        let ops = (blocks * 2) as f64;
        let ns = elapsed.as_secs_f64() * 1e9 / ops;
        let mib = *bytes as f64 / (1024.0 * 1024.0) / elapsed.as_secs_f64();
        println!(
            "{name:<10} {pattern:<26} {:>10} {ns:>12.1} {mib:>12.0}",
            blocks * 2
        );
    }
    println!();
    println!("ratio (system / mimalloc), by pattern:");
    for pattern in PATTERNS {
        let of = |who: &str| {
            rows.iter()
                .find(|(name, p, _, _)| *name == who && *p == pattern.name)
                .map(|(_, _, d, _)| d.as_secs_f64())
                .unwrap_or(f64::NAN)
        };
        let (mi, sys) = (of("mimalloc"), of("system"));
        println!(
            "  {:<26} {:>6.2}x",
            pattern.name,
            if mi > 0.0 { sys / mi } else { f64::NAN }
        );
    }
    println!();
    println!("{rounds} round(s) per pattern, median reported; both allocators wrote");
    println!("the first and last byte of every block. This measures the");
    println!("allocator, not a title run.");
    if json {
        println!();
        print!("{{\"rounds\":{rounds},\"rows\":[");
        for (i, (name, pattern, elapsed, bytes)) in rows.iter().enumerate() {
            if i > 0 {
                print!(",");
            }
            print!(
                "{{\"allocator\":\"{name}\",\"pattern\":\"{pattern}\",\"seconds\":{:.9},\"bytes\":{bytes}}}",
                elapsed.as_secs_f64()
            );
        }
        println!("]}}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every pattern's sizes are valid layouts, and the mixed sizes span the
    /// range the table names.
    #[test]
    fn patterns_are_allocatable() {
        for pattern in PATTERNS {
            let sizes: Vec<usize> = (0..pattern.blocks).map(|i| (pattern.size)(i)).collect();
            assert!(sizes.iter().all(|&s| s > 0 && s.is_power_of_two()));
        }
        let mixed: Vec<usize> = (0..128).map(|i| (MIXED.size)(i)).collect();
        assert!(mixed.contains(&64) && mixed.contains(&4096));
    }

    /// The median is the middle value, not the mean, and not the first sample.
    #[test]
    fn median_takes_the_middle() {
        let samples = vec![
            Duration::from_millis(90),
            Duration::from_millis(10),
            Duration::from_millis(30),
        ];
        assert_eq!(median(samples), Duration::from_millis(30));
    }
}

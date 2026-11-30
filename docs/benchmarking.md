# Benchmarking

The target is a stable 30 frames a second: 33.33 ms a frame, with the 1 % low
close to the mean. This page is the procedure, the tools, and the honest state
of what has been measured.

## Tools in this tree

| Tool | What it reads | What it reports |
|---|---|---|
| `victory-bench watch --gpu -- <program>` | the child process and the card, sampled | wall time, private bytes (mean/peak), working set (mean/peak), CPU share, plus 3D utilisation, local VRAM, temperature and power |
| `victory-bench dump <csv>` | a frametime dump written by the engine | mean FPS, mean frame, p99 of interval maxima, 1 % low, worst frame, intervals over 33.33 ms, and the budget verdict |
| `victory-bench cache <dir> --budget-mb N [--prune]` | a cache directory | entries, bytes, what a prune removed, whether the budget is met |
| `victory-bench alloc` | both allocators, fixed patterns | ns per allocation, MiB/s, and the system/mimalloc ratio |
| `victory reference <exe>` | a title executable, read-only | whether the frame-rate patch matches that build, site by site |
| `VICTORY_FRAMETIME_DUMP=<csv>` | the engine, every present | the per-interval CSV the `dump` command reads |

`victory-bench` prints only figures it read. With `--gpu` it reads the card
through two sources that need no administrator rights and install nothing:
Windows PDH (`\GPU Engine(*)\Utilization Percentage` for the process's 3D
engine, `\GPU Process Memory(*)\Local Usage` for its local VRAM) and NVML
from the installed NVIDIA driver (temperature, board power). A source that is
not there, or a sample that fails, is printed as `unavailable` — never as a
zero, which would read as a measurement.

The card's figures are reported apart from the CPU frame times: a utilisation
percentage does not imply a frame time, and nothing here infers one from the
other.

## Per-frame capture

The summary dump has one row per second, so it cannot give a per-frame 1 % low.
Add `VICTORY_FRAMETIME_DUMP_FRAMES=1` and the engine also writes
`<dump>-frames.csv`, one row (`t_ms,frame,ms`) per presented frame:

- the present thread only appends a `u32` to a buffer; the buffer is drained
to disk once a second, so a present never waits on I/O;
- the summary dump's `capture_us` and `captured_frames` columns carry the
  capture's own cost, and `victory-bench dump --frames` prints it;
- the parser reports mean FPS, 1 % and 0.1 % lows (the mean of the slowest
  1 %/0.1 % of frames), p50/p95/p99/p99.9, the worst frame, and how many gaps
  longer than twice the median the clock shows.

```powershell
victory-bench dump D:\bench\run.csv --frames D:\bench\run-frames.csv --json

# gameplay only: drop every frame before the first interval with 500 draws
victory-bench dump D:\bench\run.csv --frames D:\bench\run-frames.csv --min-draws 500
```

The draw count is the summary's `draws` column. `--min-draws` needs both the
summary and the per-frame file; it prints the gate frame it chose.

## Producing a gameplay comparison table

Run the same save, route, camera, resolution, graphics mode and cache state
for both builds. Three passes each, cold cache and warm cache.

```powershell
# engine with an isolated cache and data directory, at the 30 FPS target
$env:VICTORY_FRAME_INTERVAL_MS   = '33.333'
$env:VICTORY_FRAMETIME_DUMP      = 'D:\bench\run-01.csv'
$env:VICTORY_CACHE_DIR           = 'D:\bench\cache'
$env:VICTORY_DATA_DIR            = 'D:\bench\data'

# memory and CPU while it runs (-ArgumentList keeps the arguments together)
victory-bench watch --interval-ms 250 -- victory.exe run game_scarlett_master.exe --execute

# then judge the dump
victory-bench dump D:\bench\run-01.csv --fps 30 --json
```

Repeat for the baseline build, with separate cache/data directories and the
same warmed cache contents. Compare the tables; do not compare a cold run
with a warm one.

For a cache-budget check:

```powershell
victory-bench cache D:\bench\cache --budget-mb 4096 --prune
```

## What has been measured in this tree

Everything below was run on the development machine (Ryzen 7 5800X3D,
RTX 4070 12 GB, 32 GB, Windows 11). The first gameplay capture is in
[docs/gameplay-baseline.md](docs/gameplay-baseline.md); the table below is the
earlier build/cache/front-end work that preceded it.

| Measurement | Result | Date |
|---|---|---|
| Engine release build, clean tree | 1 m 03 s (`cargo build --release -p victory`) | 2026-11-29 |
| `victory reference` on the supplied title build | 3 of 3 frame-rate sites match; data addresses inside the image | 2026-11-29 |
| `victory-bench watch` over `victory reference` | 0.132 s, 7 samples, private mean 64 MiB / peak 130 MiB, 70.9 % of one core | 2026-11-29 |
| `victory-bench alloc --rounds 7` | mimalloc 7.4× / 12.0× / 19.7× faster than the process heap (table below) | 2026-11-29 |
| Cache budget on 40 × 5 MiB files | 200 MiB → 50 MiB, 30 entries and 150 MiB removed, under budget, 128 ms | 2026-11-29 |
| Per-frame capture | parser figures unit-tested (steady 30, 1 % low of a known spike, gap counting); engine path compiles, no title run yet | 2026-11-29 |
| PDH counters on this machine | present and returning values (`\GPU Engine(*)`, `\GPU Process Memory(*)`, e.g. 117 MB and 245 MB local usage) | 2026-11-29 |
| NVML on this machine (RTX 4070) | reported 38 °C and 13.2 W while idle, no admin rights | 2026-11-29 |
| `victory-gpu` library tests | see the test log in the final report | 2026-11-29 |
| `victory-mem`, `victory-perf`, `victory-pipeline`, `victory-core` tests | 26 + 29 + 14 + 2 passed | 2026-11-29 |
| Shader-cache budget | policy and tests; no title run, so no eviction volume yet | 2026-11-29 |

## The allocator, measured

`victory-bench alloc --rounds 7`, release build, Ryzen 7 5800X3D / Windows 11.
Each block's first and last byte were written, both allocators saw the same
blocks in the same order, blocks were freed newest-first, and the median of 7
rounds is shown:

| Pattern | mimalloc ns/op | system ns/op | ratio |
|---|---:|---:|---:|
| small churn, 65,536 × 256 B | 7.7 | 56.5 | **7.37×** |
| submission mix, 16,384 × 64 B–4 KiB | 12.0 | 143.2 | **11.95×** |
| large blocks, 512 × 1 MiB | 184.0 | 3,623.5 | **19.69×** |

What this does **not** say: that a frame gets 12× faster. A frame's
allocation time is a fraction of its time, and the title and the graphics
runtime allocate through their own heaps regardless. The claim this supports
is the narrower one the audit made — the submitting thread's allocator calls
are much cheaper — and even that only pays where our code is the one
allocating.

## The cache budget, measured

Forty 5 MiB files with dates spread across 2020, a 50 MiB budget, the same
policy the engine applies at open:

```
entries 40, bytes 200 MiB, budget 50 MiB
removed 30 entries, 150 MiB; kept 10 entries, 50 MiB
too new 0; failed 0; under budget yes
```

The whole prune took 128 ms on an SSD, and the engine runs it on a thread of
its own, so the frame that opens the cache does not wait for it.

## Reading a dump honestly

`VICTORY_FRAMETIME_DUMP` writes **one row per summary interval**, not one row
per frame. So:

- the mean is over every frame the interval counted;
- the percentiles are of each interval's **worst** frame, not of every frame;
- a per-frame 1 % low cannot be recovered from a dump.

`victory-bench dump` says this under its table. A run that needs per-frame
percentiles must record every frame, which the engine does not currently do
without the diagnostics build.

## The verdict

`victory-perf` judges a run on four rules, all stated in the output:

1. mean frame time ≤ the interval (33.33 ms at 30 FPS);
2. p99 ≤ the interval + 10 %;
3. 1 % low ≤ 1.5 × the interval;
4. no frame past 4 × the interval.

A run that alternates 16.6 and 50 ms frames has a mean of 33.3 ms and still
fails rule 2 — which is the point: the mean alone hides stutter.

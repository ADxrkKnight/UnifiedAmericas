# GTA6-Unified

**One recompilation project built from three forks — Vertex, Foxhound and
HotScarlett — with bounded memory, a 30 FPS frame budget, and measurement
instead of guesses.**

This tree runs supported Xbox Series title builds on Windows from files the
player supplies. It is built on [Vertex](https://github.com/proneonn/Vertex)
(itself a fork of VIctory), and takes specific, verified work from
[Foxhound](https://github.com/readmet3xt-lab/foxhound) and
[HotScarlett](https://git.ctag-cf.com/hotdaduska/hotscarlett).

No game files, keys or vendor binaries are in this repository. See the
[asset policy](docs/asset-policy.md).

## What this fork adds

| Area | Change | Verified by |
|---|---|---|
| Allocator | mimalloc for our own Rust allocations, `VICTORY_ALLOCATOR=system` opts out (ported from Foxhound) | `victory-bench alloc`: 7.4×–19.7× faster than the process heap on fixed patterns |
| Shader cache | a byte budget that evicts the oldest entries, at open and every 256 writes, off the frame's thread (`VICTORY_SHADER_CACHE_MAX_MB`, default 4096) | `victory-pipeline` tests |
| Shader cache key | `shader_cache::key()`: warm only when the translation key changes (from HotScarlett) | unit test |
| Diagnostics | `victory-bench`: frametime-dump verdict, cache budget, process watch | run against a real process |
| Compatibility | `victory reference`: checks a title build against the frame-rate patch, read-only | 3/3 sites on the supplied build |
| Correctness | the one failing GPU test the upstream memory audit recorded: reproduced, diagnosed and fixed | `victory-gpu` suite |
| Frame pacing | already present upstream: absolute-tick clock, `VICTORY_FRAME_INTERVAL_MS=33.333` | tests in `victory-gpu::frame` |

## The target

A stable **30 FPS**: 33.33 ms a frame, with the 99th percentile and the 1 % low
close to the mean. A run is judged on four stated rules, not on its average:

1. mean ≤ 33.33 ms;
2. p99 ≤ 33.33 ms + 10 %;
3. 1 % low ≤ 1.5 × 33.33 ms;
4. no frame past 4 × 33.33 ms.

`victory-bench dump` applies them to a frametime dump and prints each limit
next to the figure it judged.

## Requirements

| Component | Starting point |
|---|---|
| Windows | 64-bit Windows 10 or 11 |
| CPU | x86-64 with AVX2 (Ryzen 7 5800X3D and RTX 4070 are the development targets) |
| GPU | Direct3D 12, Shader Model 6.6, mesh shaders, Resource Binding Tier 3 |
| Memory | 32 GB system RAM recommended; 12 GB VRAM for 1440p |
| Storage | SSD with several GB free for translated shaders and host pipelines |
| Toolchain | Rust 1.98.1 (pinned in `rust-toolchain.toml`) |

## Build

```powershell
cargo build --release -p victory          # engine  -> target\release\victory.exe
cargo build --release -p victory-bench    # tools
cargo test  --workspace --lib             # unit tests
cargo xtask policy                        # asset-policy check
```

Diagnostics build (frame capture, performance panel, counters):

```powershell
cargo build --profile diag -p victory --features diagnostics
```

`dist` is the profile to benchmark with (fat LTO, one codegen unit); it takes
minutes, so everyday work uses `release`. Compare two builds only in the same
profile.

## Use

```powershell
# does the 30 FPS patch apply to this build? (read-only)
victory reference D:\games\title\game_scarlett_master.exe

# run at 30 FPS with an isolated cache
$env:VICTORY_FRAME_INTERVAL_MS = '33.333'
$env:VICTORY_FRAMETIME_DUMP    = 'D:\bench\run.csv'
victory run D:\games\title\game_scarlett_master.exe --execute

# judge the run
victory-bench dump D:\bench\run.csv --fps 30
```

## Configuration

Paths and switches are environment variables, read before use:

| Variable | Meaning |
|---|---|
| `VICTORY_FRAME_INTERVAL_MS` | frame clock interval; `33.333` is 30 FPS, `0` is no wait |
| `VICTORY_SHADER_CACHE_MAX_MB` | shader-cache byte budget; `0` disables the cap (default 4096) |
| `VICTORY_ALLOCATOR` | `system` uses the process heap instead of mimalloc |
| `VICTORY_FRAMETIME_DUMP` | write a CSV per summary interval |
| `VICTORY_FRAMETIME_DUMP_FRAMES` | `1` also writes `<dump>-frames.csv`, one row per frame (true 1 % lows) |
| `VICTORY_CACHE_DIR`, `VICTORY_DATA_DIR` | cache and saves (must be outside the source tree) |
| `VICTORY_ALLOW_DERIVED_IN_TREE` | `1` allows an in-tree test environment (see [benchmarking](docs/benchmarking.md)) |

The engine refuses to put game-derived data inside its own source tree by
default; the last variable is the explicit opt-in for an isolated test setup.

## Performance status

Genuine gameplay has now been captured with the user-supplied save: the saved
story scene loads through the Legal Notices, tutorial and account-picker route,
and `victory-bench dump --min-draws 500` gates out everything before the first
500-draw frame. The measured baseline is **4.85–5.19 FPS, p50 185–203 ms** on the
development machine; the GPU is not saturated
(37.6 % mean) and the submitting thread spends its time in list preparation,
snapshot copies and waits for GPU flights. **30 FPS is not met.**

Details, the exact input route, the save layout, the 590 static-sampler
pipelines and the fixed-order sampler fix are in
[docs/gameplay-baseline.md](docs/gameplay-baseline.md). Build times, test
results, cache measurements and the older front-end measurements remain in
[docs/benchmarking.md](docs/benchmarking.md).

## Documentation

- [Architecture](docs/architecture.md)
- [Benchmarking](docs/benchmarking.md)
- [Genuine gameplay baseline](docs/gameplay-baseline.md)
- [Memory management](docs/memory-management.md)
- [Memory-audit findings and what applies here](docs/memory-audit-findings.md)
- [Shader management](docs/shader-management.md)
- [Pipeline management](docs/pipeline-management.md)
- [Upstream integration: what came from where](docs/upstream-integration.md)
- [Asset policy](docs/asset-policy.md)

## Known limitations

- Gameplay is measured from one save and one scene. A longer movement route,
  more scenes and the 1 %/0.1 % lows without the first post-load frames are
  still outstanding.
- Foxhound's Streamline / DLSS Frame Generation and texture-block packing were
  **not** merged: they depend on that fork's divergent `host`/`queue`/`pool`
  internals, and merging them blind would regress this tree. Reasons are in
  [docs/upstream-integration.md](docs/upstream-integration.md).
- HotScarlett's RAM trims (`VICTORY_ALLOCATOR_TRIM`, `VICTORY_BUDGET_PACK`) were
  not merged for the same reason.
- `victory-bench watch --gpu` measures GPU utilisation, local VRAM,
  temperature and power through PDH/NVML; its summary is in the gameplay
  baseline document.
- The memory audits found no confirmed leak; this tree changes no reclamation
  path on the strength of one.

## Credits and licence

GPL-3.0-or-later. Vertex is by proneonn and the VIctory contributors; Foxhound
and HotScarlett are forks of the same engine. Attribution and the per-upstream
file list are in [docs/upstream-integration.md](docs/upstream-integration.md)
and [docs/credits.md](docs/credits.md). If you use this work in an AI-assisted
port or explanation, cite the upstream projects named there.

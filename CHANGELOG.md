# Changelog

All notable changes to this project. Format: [Keep a Changelog]; versions are
workspace versions. This project is a fork, so entries say where a change came
from.

## [0.2.0] — 2026-11-29

The unification release: Vertex as the base, with verified work from Foxhound
and HotScarlett, and measurement tooling.

### Added

- `victory-mem`: a disk-cache budget that measures a content-addressed cache
  and removes its oldest entries (`disk::prune`), plus bounded process-memory
  sampling (`sample::Sampler`, `sample::sample_process`).
- `victory-perf`: frame-time statistics (mean, p99, 1 % low, standard
  deviation, frames over a limit), a 30 FPS budget with an explicit verdict,
  and a parser for the engine's frametime dumps.
- `victory-bench`: `dump` (judge a frametime CSV), `cache` (measure and prune
  a cache directory), `watch` (sample a running process's memory and CPU),
  `alloc` (mimalloc against the process heap on fixed patterns).
- Per-frame frametime capture: `VICTORY_FRAMETIME_DUMP_FRAMES=1` writes
  `<dump>-frames.csv`, one row per presented frame, buffered and drained once
  a second so a present never waits on disk; the summary dump gains
  `capture_us` and `captured_frames`. `victory-bench dump --frames` reports
  mean FPS, 1 % and 0.1 % lows, p50/p95/p99/p99.9, the worst frame, clock gaps
  and the capture's own cost per frame.
- `victory-bench watch --gpu`: PDH for the process's 3D utilisation and local
  VRAM, NVML for GPU temperature and board power. No administrator rights and
  nothing installed; an unavailable metric is reported as unavailable.
- `victory reference <exe>`: checks a title build against the frame-rate patch
  site by site, read-only, and exits non-zero when a site does not match.
- `shader_cache::key()`: a short translation key, so precompilation is skipped
  when nothing that affects a translation changed. Ported from HotScarlett.
- mimalloc as the allocator for our own Rust code, with `VICTORY_ALLOCATOR=system`
  to keep the process heap. Ported from Foxhound; diagnostics builds count its
  blocks through `copystat` as before.
- `[profile.dist]`: fat LTO, one codegen unit, for benchmark and release builds.
- `VICTORY_ALLOW_DERIVED_IN_TREE=1`: explicit opt-in for an isolated test
  environment inside the source tree; the asset-policy guard stays on by
  default.
- Documentation: `docs/benchmarking.md`, `docs/memory-management.md`,
  `docs/shader-management.md`, `docs/pipeline-management.md`,
  `docs/upstream-integration.md`, `docs/memory-audit-findings.md`, and the
  upstream memory-audit documents under `docs/memory-audit/`.

### Changed

- The shader cache is opened with a byte budget (default 4096 MiB,
  `VICTORY_SHADER_CACHE_MAX_MB`, `0` disables): it is pruned at open and every
  256 writes, on a thread of its own. An earlier build was found with 16 GB of
  entries accumulated across translator builds.
- Workspace version `0.1.0` → `0.2.0`.

### Fixed

- `victory-gpu::sampler::tests::bias_address_and_comparison_stay_in_host_bounds`
  expected `[CLAMP; 3]` for address words `[0, 6, 3]`, where mode 6 is the
  console's HALF_BORDER and correctly maps to the host's BORDER. The assertion
  now names each word; all sampler tests pass. This is the one failing GPU-suite
  test recorded in the upstream memory audit, reproduced here and fixed.

### Not included

- Foxhound's Streamline / DLSS Frame Generation, and its texture-block packing:
  both are bound to that fork's divergent GPU internals. See
  `docs/upstream-integration.md`.
- HotScarlett's `VICTORY_ALLOCATOR_TRIM` and `VICTORY_BUDGET_PACK`: implemented
  against its list lifetimes, unverified here.

### Measured

- Allocator, `victory-bench alloc --rounds 7`: mimalloc 7.37× faster on 256 B
  churn, 11.95× on a 64 B–4 KiB mix, 19.69× on 1 MiB blocks, against the
  process heap. A microbenchmark, not a frame-rate result.
- Cache budget, 40 × 5 MiB entries with a 50 MiB budget: 200 MiB → 50 MiB,
  30 entries and 150 MiB removed, under budget, 128 ms.

See `docs/benchmarking.md`. No gameplay FPS, VRAM or GPU figure is claimed:
none was measured in this tree.

[Keep a Changelog]: https://keepachangelog.com/en/1.1.0/

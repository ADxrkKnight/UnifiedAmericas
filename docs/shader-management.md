# Shader management

## Translation

`victory-shader` translates a console program into host DXIL. Translation is
deterministic: the same container, translator version, switches and host
settings produce the same bytes. That is what makes a cache possible.

## Key

`victory-gpu::shader_cache::build()` hashes everything that can change a
translation:

- the translator version (`TRANSLATOR_VERSION`) or, with
  `VICTORY_SHADER_KEY=source`, the BLAKE3 of its sources;
- the entry format (`FORMAT`), bumped when `HostShader` changes;
- loop limits and group-sync settings;
- the wave/emit switches that pick the form of a program
  (`VICTORY_WAVE_WIDE`, `VICTORY_WAVE_DEEP_SKIPS`, `VICTORY_EARLY_DEPTH`, …);
- what the card can do (`host_settings`, `probe_view_limit`).

`shader_cache::key()` exposes the first eight bytes of that key in hex (ported
from HotScarlett). The launcher translates ahead only when this changes, so a
rebuild that leaves the key alone does not re-warm thousands of shaders.

**Not in the key:** our executable's build id. A rebuild of unrelated code must
not invalidate translations; the audit of the base found 16 GB of them piling
up when it did.

## Storage

Entries go through `victory-pipeline`'s content-addressed store: write to a
staging file, rename into place, so a reader never sees a partial entry. An
entry that does not decode is a miss and is translated again.

`FORMAT` (currently 2) is part of the encoding *and* the key: an entry written
by another format is never read as this one.

## Budget

The cache is opened with a byte budget (`VICTORY_SHADER_CACHE_MAX_MB`, default
4096, `0` disables). See [memory-management](memory-management.md#2-disk-caches)
for the eviction rules. Without it, the cache grows for as long as translations
differ.

## Counters

`shader_cache::counts()` gives hits and misses; `stale_counts()` gives entries
made by an earlier build of the same translator version, those refreshed, and
those that came out different. Log lines are `debug` level.

## Compilation and stutter

Translation happens when the title creates a pipeline. A cold cache therefore
translates during play, which is the stutter precompilation exists to move:

```powershell
victory shaders D:\games\title      # translate ahead, into the cache
victory warm                        # make host pipelines the driver has not cached
```

Both are once-per-change operations; re-running them after a rebuild that kept
the key is wasted work, which is what `key()` is for.

## Failure handling

A translation failure is not cached. The caller gets the error, the pipeline is
not created, and the run continues with what it has — the same contract as the
base.

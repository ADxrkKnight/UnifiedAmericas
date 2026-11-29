# Memory management

Three kinds of memory matter here, and they are accounted separately: the
process's own bytes, the shader/cache data on disk, and the card's memory.
They overlap in Windows' counters, so no two are ever added together.

## 1. Our allocator

`victory-gpu/src/heap.rs` installs mimalloc as the global allocator for Rust
code (ported from Foxhound). The reason recorded upstream: in a sampled
release build the submitting thread spent about a tenth of its samples in the
process heap, allocating and freeing thousands of small blocks a submission
while other threads used the same heap and its locks. mimalloc keeps a heap per
thread and frees another thread's block without a lock.

- `VICTORY_ALLOCATOR=system` keeps the process heap; the choice is made at the
  first allocation and never changes, so every block goes back to the allocator
  that made it.
- The title's code, its C runtime, the graphics runtime and the driver are
  unaffected: mimalloc's `override` is off.
- Diagnostics builds keep their counting allocator (`copystat`) in front of it.

## 2. Disk caches

A content-addressed cache entry is written once and read afterwards, so it only
grows. `victory-pipeline::Cache` now takes a byte budget:

```rust
Cache::open_with_budget(dir, 4 << 30)?;  // 0: no cap
```

- measured and pruned at open, then every 256 writes (`PRUNE_EVERY`);
- pruning runs on a thread of its own, so opening a large cache does not delay
  the first frame;
- eviction is oldest-first by modification time (`victory_mem::disk`); access
  time is not used because Windows does not maintain it by default;
- staging files and entries younger than 60 seconds are never removed, so a
  prune cannot race a writer;
- the report says `under_budget` honestly when the grace period or a failure
  left the directory over budget.

The shader cache uses `VICTORY_SHADER_CACHE_MAX_MB` (default 4096, `0` off).
The upstream audit found 16 GB of accumulated translations; that is the growth
this bounds.

## 3. The card

Texture admission, the texture pool, staging and window budgets are unchanged
from Vertex; they are already bounded (`VICTORY_TEXTURE_MAX_SIZE`,
`VICTORY_TEXTURE_POOL_SPARES`, `VICTORY_TEXTURE_ROOM_PERCENT`,
`VICTORY_CARD_WINDOWS_MB`, `VICTORY_WINDOWS_BAR_MB`).

The memory audit's finding that free bytes inside a texture block are not a
whole releasable block is why no "free the block" change was made. Read
[docs/memory-audit-findings.md](memory-audit-findings.md) before changing
residency: it lists what is confirmed and what is not.

## Watching it

```powershell
# real numbers for a real process: private, working set, CPU
victory-bench watch --interval-ms 250 -- victory.exe run <title.exe> --execute

# what a cache holds, and what a budget would remove
victory-bench cache D:\bench\cache --budget-mb 4096 --prune
```

`victory_mem::sample` reads `PROCESS_MEMORY_COUNTERS`; `Sampler` keeps a
bounded history, so watching memory cannot itself grow without limit.

## What is not claimed

No leak is confirmed by the upstream audit, and this tree does not claim one
was fixed. A stable high plateau is still a footprint worth reducing, but the
next step is a matched measurement, not a reclamation change.

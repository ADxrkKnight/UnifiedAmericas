# Memory-audit findings, and what this tree does with them

Source: Vertex's `docs/vertex-memory-audit` branch (`8341bec`, 2026-11-29),
copied verbatim into [`docs/memory-audit/`](memory-audit/):

- [`memory-handoff.md`](memory-audit/memory-handoff.md)
- [`memory-benchmarks.md`](memory-audit/memory-benchmarks.md)
- [`memory-leak-investigation.md`](memory-audit/memory-leak-investigation.md)

Those documents are the project's own measurements on an RTX 5070 /
Ryzen 9 9950X3D machine. This page says which of their findings apply here,
what was reproduced in this tree, and what was **not** adopted — with the
reason. Nothing below is a saving that was not measured.

## What the audit establishes

| Claim | Status in the audit | Reproduced here? |
|---|---|---|
| A continuing CPU or GPU memory leak | **Not confirmed.** Private commit rose with workload changes, but a 90-second quiescent window at a fixed camera showed 27.46 → 27.49 GiB (+0.03 GiB) and flat texture backing | No gameplay run is possible in this tree; see below |
| High retained footprint | Confirmed: 30,701 MiB private commit, working set 18,338 MiB, DXGI local 10,738 / 10,928 MiB (98.3 %) | No (needs a title run) |
| Shadow-window backing is the strongest RAM lead | 5,960 MiB of loose spans over 1,402 entries; 4,628 MiB from requests **without** explicit lengths; 5,276 MiB unique coverage, 684 MiB overlap | **Not measurable here** — needs the renderer under a title |
| Texture pool holds free space inside blocks | 2,560 MiB backing, 495–508 MiB free at sample endpoints; free ranges are not necessarily whole releasable blocks | No |
| Descriptor growth (padding variants) | Covered by the existing million-input test: +4 KiB and one new shape | **Yes** — the test is in this tree and passes |
| One failing GPU-suite test | `sampler::tests::bias_address_and_comparison_stay_in_host_bounds`: address mode 4 where 3 was expected | **Yes — reproduced and fixed**, below |
| Optimisation of any kind | None claimed | None claimed here |

The audit is explicit that its counters overlap and must never be summed.
This tree's diagnostics follow that rule: every figure is reported on its own
line, and `victory-bench` never adds two categories together.

## The one defect the audit surfaced, reproduced and fixed

`cargo test -p victory-gpu --lib` failed on this machine exactly as the audit
records (its "4 versus expected 3"):

```
left:  [CLAMP(3), BORDER(4), CLAMP(3)]
right: [CLAMP(3), CLAMP(3), CLAMP(3)]
```

The cause was a **stale test expectation**, not a mapping bug: the test's
address words are `[0, 6, 3]`, and mode 6 is the console's HALF_BORDER, which
`sampler::address_mode` maps to the host's BORDER. That mapping is documented
in the function and asserted separately in `console_descriptions_decode`. The
assertion now names each of the three words, so it is stricter than the
blanket `[CLAMP; 3]` it replaced. All five sampler tests pass.

## The shadow-window experiment: not run, and why

The audit's first proposed experiment is a 4,096 KiB → 1,024 KiB shadow-window
trial for **sized** requests only. It is deliberately *not* implemented here:

- `victory-gpu::shadow` sizes windows from the buffers a title asks for, and
  the audit itself warns that finer windows may raise metadata, churn and copy
  traffic. A change made without a matched GPU run would be an unverified
  guess about the highest-risk subsystem in the tree.
- The tree has no environment knob for the window size, so the experiment
  cannot be run without a code change and a rebuild; adding a knob nobody has
  measured would be presented as a feature it is not.

What *was* added is the measurement side, so the experiment can be run and
judged: `victory-bench watch` records a process's private bytes, working set
and CPU over time, and `victory-bench dump` judges a frametime dump against
the 33.33 ms budget. A window-size trial needs, per the audit, the same save,
route, camera and warm cache repeated three times — the protocol in
[`docs/benchmarking.md`](benchmarking.md).

## VRAM and texture backing: not changed

`victory-gpu` already bounds texture admission and the pool
(`VICTORY_TEXTURE_MAX_SIZE`, `VICTORY_TEXTURE_POOL_SPARES`,
`VICTORY_TEXTURE_ROOM_PERCENT`). The audit's finding that free bytes inside a
block are not whole releasable blocks argues **against** a naive
"free the block" change, and no residency policy was altered.

## Retention counters: where they live

The counters the audit quotes already exist in this tree and are the right
place to start a matched run:

| Counter | Module |
|---|---|
| Loose window spans, unique bytes, victims | `victory-gpu/src/shadow.rs` (`loose_bytes`, `window_victims`) |
| Host texture census | `victory-gpu/src/resource.rs` (`HOST_TEXTURES`) |
| Texture pool backing and free-inside-blocks | `victory-gpu/src/pool.rs` |
| Live Rust requested bytes | `victory-gpu/src/copystat.rs` (diagnostics builds) |
| Frametime CSV | `victory-gpu/src/frametime.rs` (`VICTORY_FRAMETIME_DUMP`) |

## What was measured as a consequence

Two of the audit's arguments could be tested here without a title, and were:

| Change | Measurement | Result |
|---|---|---|
| mimalloc for our allocations (the audit's "tenth of the samples in the process heap") | `victory-bench alloc --rounds 7`, both allocators, same blocks | 7.37× on 256 B churn, 11.95× on a 64 B–4 KiB mix, 19.69× on 1 MiB blocks |
| Shader-cache byte budget (the audit's 16 GB of accumulated translations) | `victory-bench cache` on 40 × 5 MiB entries, 50 MiB budget | 200 MiB → 50 MiB, 150 MiB removed, under budget, 128 ms |

Neither is a title-run result, and neither is presented as one: the allocator
figure is a microbenchmark, and the cache figure is the policy applied to a
real directory. The numbers are in
[benchmarking](benchmarking.md#the-allocator-measured).

## What this means for our implementation

- **RAM:** no leak is confirmed, and no reclamation path was changed on the
  strength of a suspected one. The RAM work in this tree is what could be
  measured and reasoned about statically: the allocator (mimalloc, below) and
  the shader cache's disk budget.
- **Shadow windows / VRAM:** unchanged, with the reason recorded above.
- **Diagnostics:** added rather than guessed at, so a matched run can decide.

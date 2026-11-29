# Vertex memory investigation handoff — 2026-11-29

This is a concise handoff for developers continuing the memory investigation. It records the strongest current evidence, what it does and does not establish, and the next controlled experiments. Full protocol, source inventory, lifecycle analysis, and Native KBM reproduction steps are linked below.

## Current conclusion

Vertex shows **very high measured process and GPU memory use** during a clean GitHub-main gameplay run. The traces establish pressure and point to substantial host-side shadow-window backing and near-budget GPU residency. **They do not yet identify a single root cause or prove a continuing memory leak.** No memory optimization or savings are claimed.

## Latest aligned checkpoint

At 2026-11-29 21:03:22 UTC, the verified GitHub-main process reported:

| Metric | Observation | Interpretation |
|---|---:|---|
| Process private commit | 30,701 MiB | Committed process pages, resident or paged out |
| Process working set | 18,338 MiB | Resident process pages; do not add to private commit |
| DXGI local usage / budget | 10,738 / 10,928 MiB (98.3%) | GPU-local budget pressure |
| DXGI non-local usage | 8,425 MiB | Separate DXGI segment view; overlaps process and shared-memory accounting |

At the same checkpoint, renderer counters reported 7,022 MiB of title-memory host copies; 5,960 MiB of loose shadow-window spans across 1,402 entries; 5,276 MiB of unique address coverage for those windows; and 684 MiB of overlapping logical coverage. Of the loose spans, 4,628 MiB came from requests without explicit lengths. The 684 MiB is address-coverage overlap, **not estimated recoverable memory**. Views, copies, mappings, and DXGI counters overlap and must not be summed.

Other reported categories were 5,395 MiB in the host texture census, 2,560 MiB of texture-pool backing (508 MiB free inside blocks), 2,421 MiB of card-side title-buffer copies, 2,176 MiB of live Rust requested allocations, 384 MiB of staging backing (54 MiB live staging), and 37 MiB of placed-view metadata. These are different or overlapping accounting views; the unaccounted difference must not be assigned by subtraction.

The sweep had cumulatively retired 22,030 windows owning 101,464 MiB. This proves substantial churn and active reclamation, not that those cumulative bytes were simultaneously resident or that all backing returned to the OS or GPU.

## Leading investigation targets

1. **Shadow-window backing and ownership (strongest RAM attribution lead).** Measure unique backing bytes, owner counts, age, allocation/release rates, and completed-fence state at identical warm scene returns. The current 4,096 KiB window size is a source-level lead. A 1,024 KiB trial affects sized requests only; unsized root views remain a separate case. Test in isolation because finer windows may increase metadata, churn, and copy traffic.
2. **GPU resource residency and texture backing (strongest VRAM pressure lead).** Attribute the 98.3% local-budget reading to resource classes and complete heap blocks. Distinguish live placements, pending-fence resources, reusable free ranges, and wholly releasable blocks. The measured profile's texture admission threshold is higher than the source default, but lowering it alone is not a demonstrated fix and may cause delayed texture publication or re-uploads.
3. **Unattributed process commit.** Correlate the engine census with Windows address-map classes, per-resource GPU backing, and allocator/driver attribution. Existing counters do not explain all private commit. Prior WPR, Nsight, and PIX analysis limitations are documented; no profiler evidence should be inferred where no usable report exists.

## Evidence quality and limits

- Gameplay used clean GitHub main revision 021a6ea720eef0ae5f0127ea61cf0b9269e3f3bf, with the confirmed Native Keys profile. Hardware was Ryzen 9 9950X3D + RTX 5070, not the requested Ryzen 7 8700F.
- The map traversal was not a fixed, marked route; the two stationary checks were short and at different locations. They show high retention and active churn, but cannot establish same-scene growth or a leak.
- During one 90-second stationary interval, private commit and shared GPU use rose modestly while staging backing fell and texture backing stayed flat. The data does not show runaway idle growth in that interval.
- A separate matched 30–60 minute soak, repeated warm returns, controlled memory pressure, and allocation-failure injection remain outstanding.
- Earlier builds had user-reported smearing and missing facial surfaces. Visual correctness is an open regression gate; do not accept a memory change without checking it.

## Proposed next experiments

1. Repeat the same save, landmark, camera, warm cache, and fixed route at least three times. Capture matched 90-second quiet windows before and after each lap.
2. At each checkpoint, record private commit, working set, WDDM dedicated/shared memory, DXGI local/non-local usage and budget, and engine per-category allocation owners. Keep every metric separate.
3. Trace shadow-window allocation, unique backing, outstanding owners, idle age, fence completion, and release. Compare the default 4,096 KiB setting with 1,024 KiB for sized windows only. Check host commit, GPU usage, copy/upload volume, p95/p99 frame time, mip coverage, visual output, input, and stability.
4. For VRAM, inventory resource bytes by heap/type and lifetime state; verify which allocations are actually wholly releasable before changing residency policy.
5. Attribute remaining private commit with Windows allocation stacks, VM mapping, or an equivalent usable ETW/VMMap capture. Record exact requirements and failures for any profiler attempt.

Do not call the result a leak unless owner-tagged allocations grow across repeated identical quiescent checkpoints and fail to return after their owners and GPU fences complete. Do not call an optimization successful until the same workload demonstrates memory reduction without visual, frame-time, input, or stability regressions.

## Reproduction and related documents

- [Native KBM reproduction guide](memory-reproduction.md) — build revision, launch profile, Native Keys setup, and matched measurement procedure.
- [Benchmark evidence and detailed interpretation](memory-benchmarks.md)
- [CPU/GPU accounting model](memory-forensics.md)
- [Allocation ownership inventory](memory-allocation-inventory.md)
- [Leak status table](memory-leak-investigation.md)
- [GPU resource lifetime](gpu-resource-lifetime.md)
- [Texture analysis](texture-memory-analysis.md)
- [NVIDIA implementation comparison](nvidia-memory-comparison.md)
- [Optimization roadmap](memory-optimization-roadmap.md)
- [Native Keys checkpoint](native-keys-checkpoint.md)
- [Original investigation prompt and checkpoints](memory-forensics-original-prompt.md), [checkpoint log](memory-forensics-checkpoints.md)
- [Developer handoff PR](https://github.com/proneonn/Vertex/pull/7)

Raw proprietary captures, title screenshots, and unredacted game logs remain local. Published benchmark summaries are the reviewable evidence; the reproduction guide lets developers collect their own traces.

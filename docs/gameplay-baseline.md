# Genuine gameplay baseline (2026-11-30)

The first genuine gameplay capture in this tree. It uses the user-supplied
`city save.zip`, the title's own 3D scene, and a workload gate that drops every
frame before the first 500-draw frame. It is a baseline, not a 30 FPS result.

Hardware: Ryzen 7 5800X3D, RTX 4070 12 GB, 32 GB RAM, Windows 11. Build:
Series 1.0.2.1 (`b99f876b…`), diagnostics profile unless stated.

## Save and the route to gameplay

The supplied archive contains profile `7952987A` with Player v62 (2,012 B),
`SARC0000` v2 and `SARC0015` v146 (about 297 KB each) and Settings v1. It
matches the installed build and its crash log names `930.048.020-vb_sub_story`.

The title's data root is the directory passed as `VICTORY_DATA_DIR`; saves go
under `<data>/7952987A/saves/...`, not `<data>/data/7952987A/...`. The supplied
archive's `data/7952987A` tree must therefore be copied to `<data>/7952987A`.

The route below was verified to pass Legal Notices, the first-run tutorial,
the account picker (PLAYER 1) and Continue, then load the saved story scene:

```text
3.0 s  Down
5.0 s  Enter
9, 13, 17, 21, 25 s  Enter       (tutorial pages)
40 s   Enter                     (account picker: PLAYER 1)
50 s   Enter                     (Continue / load)
```

`VICTORY_AUTO_A` alone did not advance the Legal Notices screen; explicit
`VICTORY_KEYS` taps did. The first world frame in the measured runs was frame
1,483 (58.5 s) and frame 3,073 (107.8 s); load time varies with cache state.
The scene shows the player on a porch at night with health/armour bars, money
and the minimap — the saved game, not a menu or a cutscene.

The save is **not** committed: it is user data. The archive and the extracted
copy live outside the repository (`bench/city-save`, `bench/save-*`).

## Workload gate

`victory-bench dump` now has `--min-draws`: it reads the summary CSV, finds the
first interval whose `draws` reaches the threshold, takes that interval's
`frame`, and reports only per-frame rows from that frame onward.

```bash
victory-bench dump run.csv --frames run-frames.csv --min-draws 500
```

This is the same 500-draw threshold as the engine's `VICTORY_CAPTURE_WORLD`
capture. Menus, legal screens, loading and the tutorial are below it.

## Measured result

Each run used the save route, `VICTORY_FRAME_INTERVAL_MS=33.333`, the prepared
`bench/prepare/cache`, and a fresh copy of the save data.

| Run | World start | World frames | World FPS | p50 | p95 | p99 | max |
|---|---|---:|---:|---:|---:|---:|---:|
| `samp1` | 58.5 s (frame 1,483) | 415 / 85.6 s | **4.85** | 185.0 ms | 552.3 ms | 788.8 ms | 1,433 ms |
| `samp2` | 107.8 s (frame 3,073) | 147 / 27.7 s | **5.19** | 203.1 ms | 304.4 ms | 613.1 ms | 1,643 ms |

`--min-draws 500` on `samp2` reports 147 frames, 5.19 FPS, 1 % low 0.89 FPS
(1,128 ms), 0.1 % low 0.61 FPS (1,643 ms).

Watch figures for `samp1`: CPU 44.5 % of the machine (712.5 % of one core),
GPU 3D busy mean 37.6 % (peak 66.9 %), private mean 17,097 MiB (peak 23,327),
working set mean 18,426 MiB (peak 25,139). `samp2` was cut short by the harness
after its world window, so its watch summary is incomplete.

For comparison, the opening in-engine cutscene without the save (`play7`)
rendered about 640 frames in 93 s (about 6.9 FPS). The save's playable scene is
in the same range.

## Where the frame time goes

The submitting thread's own preparation line, sampled in steady gameplay:

```text
6 ms    asking the write watch
36–74 ms in the lists' steps
        (refreshes 20–23 ms in 73–77 flushes of ~6,500–6,700 ranges,
         ~5,800 of them known to copy nothing, ~5,400 on several threads;
         copies and fills 5–19 ms)
40 ms   snapshots
8 ms    copies in the card's memory
3 ms    sending the lists
15–21 ms waiting for the submission lock
77–92 ms waiting for flights
```

That is roughly 180–230 ms on the critical path, matching the p50. The GPU is
not saturated. The largest single item is the wait for flights (GPU writes the
CPU must observe); the largest CPU items are snapshot copies and list work.
Snapshots are correctness data for shader-writable ranges, so they were not
weakened. No optimisation of this path is claimed yet.

## The 590 static-sampler pipelines

The library holds 65,430 known pipelines and `victory warm` reports 0 left to
make. A gameplay run still reports `pipelines_made` of 857–1,032. These are the
pipelines with **static samplers**. They deliberately bypass the host library
(`pipeline/library.rs`): NVIDIA's driver stores a static sampler's place in a
per-process table, and a pipeline loaded from another process can read through
the exporter's sampler — measured as unfiltered colour-grading tables and other
wrong sampler state. They are created again in every process.

The source fork's fixed-order fix was ported (`pipeline/samplers.rs`,
`VICTORY_SAMPLER_ORDER`, default on):

* 22 distinct samplers are listed in `<cache>/pipelines/static-samplers.txt`;
* each process creates them, in that order, before any pipeline;
* run 1 primed 0 (the list was empty); run 2 primed all 22;
* run 1 translated shaders for 99.0 s (max 3,295 ms); run 2 for 11.3 s
  (max 150 ms). That fall is the **shader cache warming between the runs**,
  not evidence that sampler order sped pipeline creation;
* `making` was 256 at the end of run 1 and 0 at the end of run 2, but run 2
  started the world 49 s later, so it had more time to drain.

Gameplay FPS did not improve (4.85 vs 5.19). No frame-rate benefit is claimed
for this change. What is verified is that the list is written and primed and
that static-sampler pipelines are still created per process, as designed. A
dedicated A/B (two fresh processes with the list already populated, timing
`HostPipeline::new` only) is still needed to measure the driver-cache effect.

## The scene-transition wait

The ~919 ms transition is a `WaitForSingleObject` with `ms=INFINITE` on event
`0xaac`, signalled by a title thread that polls every ~2 ms after ~900 ms.
Other threads time out after 1,000 ms (`result=258`) on `0x17a4`; those are
worker polls, not the blocker. Cache warmth does not change the wait
(905–947 ms in all runs). No change was made: the wait is a title-side load
handshake whose purpose is not exposed by symbols.

## Limitations

* One save, one scene, one route; character movement and a longer route are not
  scripted yet.
* `samp2` was stopped by the harness cap after its world window; `samp1` is the
  complete 150 s run.
* The 1 %/0.1 % lows include the first frames after the world gate, which still
  contain load work.
* 30 FPS is **not** met: 5 FPS at p50 ~185–203 ms. No claim is made that the
  sampler fix improves frame rate; it improves cold-start compilation only.
* The save archive is user-supplied and must not be published.

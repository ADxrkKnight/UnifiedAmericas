# Vertex memory benchmarks

## Hardware and binary

Windows 11 25H2 build 26200, AMD Ryzen 9 9950X3D and NVIDIA GeForce RTX 5070 (12,227 MiB, driver 621.40). Vertex logged 31.1 GB system memory. Ryzen 7 8700F validation is unmeasured.

The installed runtime executable has SHA-256 2EC6F4D5D5D6533F5B6956BD2EA2B58CBDD68B0D878195B6C542DD1E549CAD7C. The runtime BUILD.txt states a different hash and cannot establish this binary's revision. The startup probe copied the executable, launch script, plugin and saves to temporary storage and used a fresh cache. The script's default master.exe path was absent. A standalone master.exe was missing its companion DLLs. The packaged game_scarlett_master.exe started successfully. Series X, 2560×1440 windowed, DLSS off, runtime balanced tuning.

## Cold-cache unattended startup, 2026-11-29

The Windows counter probe took 30 timestamped samples over 118 seconds, 29 with the target PID. It collected counters serially. The minimum or maximum of one counter may occur at a different sample than those of another. One early row has private working set above total working set because those counters were collected at different times. Treat the private working set range as approximate. This probe was concurrent with build/test work and later profiler setup, so aggregate system counters include other activity. Raw data is in [startup.csv](memory-audit/startup-counters.txt) with [engine log](memory-audit/startup-presentations.txt). The engine log shows D3D12 presentations, followed by intervals of about 13 draws/presentation. No comparable gameplay scene was established.

| Metric | Observed range or status | After optimization |
|---|---|---|
| System available physical RAM | 10,612.8–15,339.4 MiB available. Approximate physical RAM in use 16.1–20.7 GiB using the rounded engine-reported total. | Unmeasured |
| System commit | 25,196.0–41,802.2 MiB | Unmeasured |
| Vertex total working set | 1,884.6–3,356.8 MiB | Unmeasured |
| Vertex private working set | 2,452.7–2,668.2 MiB | Unmeasured |
| Vertex private commit | 6,185.8–8,592.2 MiB | Unmeasured |
| Vertex virtual size | 68,566.9–73,021.1 MiB, aggregate virtual size rather than reserved-only bytes | Unmeasured |
| Vertex dedicated GPU usage | 1,382.5–1,935.7 MiB, WDDM PID counters | Unmeasured |
| Vertex shared GPU usage | 417.8–431.8 MiB, WDDM PID counters | Unmeasured |
| Long-term growth or return after transition | Unmeasured | Unmeasured |
| Texture upload volume and GPU allocation failures | Unmeasured. No controlled allocation trace. | Unmeasured |
| CPU allocation, copying, staging overhead and preparation time | Unmeasured | Unmeasured |
| GPU execution time, queue idle and fence waits | Unmeasured | Unmeasured |
| Matched gameplay FPS, frame-time distribution and visuals | Unmeasured. Startup presentation counts are in the raw log. | Unmeasured |
| Warm-cache, 5-minute, 20-minute, soak, transitions and pressure | Unmeasured | Unmeasured |

Working set, private commit and virtual size indicate different kinds of memory use even in startup. The measurements cannot attribute gameplay pressure to a specific class, and a short startup plateau cannot confirm or rule out a leak.

## Profilers and pre-change validation

- AMD uProf was not found in PATH or the inspected AMD installation directories. CPU stacks and hardware counters are unmeasured.
- WPR GeneralProfile failed to enable the performance profiling policy with 0xc5585011. WPR/WPA ETW analysis is unmeasured.
- Nsight Systems 2026.6.1 disabled CPU context switch collection because it requires administrative rights. The default temp path was also denied. With NSYS_TMPDIR redirected, the D3D12 startup attempt timed out after 75 seconds with no report.
- Nsight Graphics 2026.4.0 detected the test process but kept searching for an attachable target and produced no artifact before the 25-second attempt was stopped. Frame debugging, residency and GPU trace measurements are unmeasured.
- PIX 2611.19 produced a 3,864,556-byte startup GPU capture retained locally under the repository asset policy. Event export requires Windows Developer Mode on the analysis device (E_PIX_FEATURE_REQUIRES_DEVELOPER_MODE). Resource, queue and timing analysis are unmeasured.
- VMMap allocation attribution is unmeasured.
- The existing source built successfully with cargo build --offline --locked -p victory using an isolated debug target directory. The existing source's offline locked victory-gpu library suite ran with one test thread. 564 passed, 54 ignored, and sampler::tests::bias_address_and_comparison_stay_in_host_bounds failed. Its second address mode was 4 where the test expected 3. See [GPU test log](memory-audit/gpu-test-results.txt).

The separate ignored placed-view stress test passed. One million padding-only inputs produced one new shape and +4 KiB private memory. Its 100,000-distinct-shape control added 100,000 shapes and +17,328 KiB. These are test-process deltas. See [stress test log](memory-audit/placed-view-stress.txt).

## Matched benchmark protocol

Build and hash the exact source revision. Record the title hash, save and route, driver, resolution, console profile, RT and upscaler settings, Windows power profile and environment overrides. Copy the same saves for every run and use independent copies of the same warmed cache. Cold runs use empty engine caches and separately record the OS cache condition. Sample system commit and physical availability, process private/total working set, process private bytes, per-PID WDDM dedicated/shared and in-process DXGI usage/budget. Timestamp load, fixed camera, route, transition and return checkpoints. Use a single profiler per repeated run with the same scene markers. Compare identical five- and twenty-minute scripts and repeat enough times to see run-to-run variation, followed by a soak and a separately instrumented memory-pressure scenario. Record resource sizes and queue/fence ownership, upload bytes and failures, shader/PSO backlog, CPU preparation and GPU execution. Report median, p95 and p99 frame time, visual checkpoints and resident mip coverage. No optimization can be evaluated against the unattended startup alone.

## Forensic follow-up

The exploratory windowed AXX run showed a workload transition starting around 19:26:19 UTC. The current CSV reached 24.10 GiB private commit. See [texture-memory-analysis.md](texture-memory-analysis.md) for contemporaneous renderer counters. The launch did not use a controlled route or the requested 8700F.

The verified official Vertex v0.1.0 build was launched windowed from its own install with separate cache and data directories. Its initial collected sample showed 8.73 GiB private commit, 2.03 GiB dedicated and 0.47 GiB shared. At 19:35:18 UTC it showed 22.78 GiB private commit, 18.41 GiB working set, 8.00 GiB dedicated and 5.36 GiB shared. The snapshot does not identify the active scene or allocation class. The corresponding CSV is in the local audit under official-v0.1.0-windowed.csv. This release distribution is distinct from the source build. [Vertex v0.1.0](https://github.com/proneonn/Vertex/releases/tag/v0.1.0)

Offline locked debug and diagnostics builds succeeded. The optimized diagnostics executable SHA-256 is 8FB9F35FE9DEDA906547E05446D94790D6BA7147A6FDE74F570A121E18354756. Re-running the million-input test gave one new shape and +4 KiB private memory. All nine selected pool tests passed. The full GPU library run reproduced 564 passed, 54 ignored and the existing sampler address-mode assertion (4 versus expected 3).

### Experiment checkpoints

| Test | Control and pass check | Status |
|---|---|---|
| A, idle | Same start and settings. Hold one scene for 20 minutes after startup. Check the latter half for sustained owner-tagged growth. | Exploratory startup only |
| B–D, repeated load, scene transitions and streaming | Three warm returns to identical scene, save and camera. Compare quiescent live backing, mip coverage and re-upload traffic. | Pending |
| E, descriptors | Million padding variants, then repeated create/destroy, random sizes, replacement, long churn and exhaustion. Assert plateau and correct recovery. | Padding test passed. Additional cases pending. |
| F, uploads | Separate create, residency and Map failures. Verify bounded retry, correct fence gating and released backing. | Nine pool tests passed. Direct failure injection pending. |
| G, soak | 30–60 minutes on a repeatable route, with regular matched checkpoints. Compare trends and rendering. | Pending |
| H–I, memory pressure | Increase GPU and RAM demand separately in a controlled environment. Observe graceful pressure and recovery without corruption. | Pending |
| J–L, recreation, shutdown and error recovery | Repeat resize/reset, process restart and safe failures. Check old generations and globals after completed fences. | Pending |

## Keyboard checkpoint gameplay trace

On the 9950X3D/RTX 5070 diagnostics build with screenshot capture disabled and keyboard input routed through the stand-in pad, the first 23 OS samples ranged from 24.27 to 25.66 GiB private commit, 20.33 to 22.24 GiB total working set, 9.06 to 9.47 GiB dedicated GPU usage, and 5.61 to 6.45 GiB shared GPU usage. Available system RAM fell as low as 0.90 GiB. These counters overlap and must not be summed.

Renderer census near the same interval showed around 1.6 GB of live Rust requested allocations, approximately 8 MB of placed-view metadata, approximately 2.45 GB of host copies in GPU memory and several GB of shadow-window coverage. The shadow-window views overlap one another and can overlap graphics backing. The evidence directs the next attribution pass toward guest mappings, host graphics backing and shadow-window lifetimes. It does not assign the remainder by subtraction or establish a leak. The player switched contexts during sampling, so elapsed-time slope is descriptive only.

Raw OS trace, summary and engine census are in the local audit as keyboard-standin-memory.csv, keyboard-standin-memory-summary.csv and keyboard-standin-census.csv.

## Clean main map traversal

The player drove extensively through light and heavy rendering areas on PID 31204 with the confirmed Native Keys profile. There were 319 OS samples through about 26.6 minutes in the joined snapshot. Route and camera checkpoints were not marked, so these are workload phases rather than repeated observations of an identical scene.

| Elapsed minutes | Median private commit (GiB) | Median working set (GiB) | Median dedicated GPU (GiB) | Median shared GPU (GiB) |
|---|---:|---:|---:|---:|
| 2–10 | 25.90 | 21.69 | 9.81 | 5.61 |
| 10–20 | 26.36 | 19.24 | 10.23 | 5.71 |
| 20–26.6 | 27.81 | 16.75 | 10.19 | 6.83 |

Private commit and shared GPU backing shifted upward across the route while the process working set fell. Late dedicated memory stayed around 10.2 GiB. During the last five minutes sampled, texture pool backing stayed at 2,560 MiB, staging backing moved between 192 and 448 MiB, and title-window coverage moved between 5,122 and 6,862 MiB. The window coverage statistic overlaps other counters and does not establish how many bytes are uniquely committed. Rust requested live bytes ranged from 1,988 to 2,044 MiB. The process-wide list-creation delta statistic plateaued and is not a live allocator census.

Shadow windows are a leading attribution target. shadow.rs::window_use labels their covered spans, including root views lacking a known length. shadow.rs::let_go_idle requires no external Arc or COM owners and an idle interval before eviction. Measure uniquely allocated bytes, external owners and age at the same scene after warm returns before proposing reclamation. Texture blocks can contain free ranges and still retain backing for live placements. Dropping staging backing was directly observed.

Overlay logged 12.4 FPS at 92% GPU utilization and 19.7 FPS at 100% within the same late high-memory interval. The workload varied. These samples cannot isolate memory pressure as the cause of the FPS difference.

See the [joined route measurements](memory-audit/github-main-route-census-31204.txt) and [OS time series](memory-audit/github-main-memory-31204.txt). The local SVG was generated from the joined data. No gameplay-matched retention result or memory optimization is claimed.

### Stationary camera after map traversal

The player reported holding the camera still for 90 seconds after the route. OS samples cover 20:40:30.391–20:41:55.817 UTC (18 samples), with 17 engine category samples inside that interval. The scene stayed live. This measures short idle retention after traversal, with no pre-route measurement at this camera position.

| Metric | First sample | Last sample | Sample range |
|---|---:|---:|---:|
| Private commit | 27.46 GiB | 27.49 GiB | 27.40–27.54 GiB |
| Working set | 15.67 GiB | 15.80 GiB | 15.61–15.80 GiB |
| Dedicated GPU | 10.19 GiB | 10.14 GiB | 10.12–10.22 GiB |
| Shared GPU | 6.39 GiB | 6.50 GiB | 6.30–6.50 GiB |
| Texture pool backing | 2,560 MiB | 2,560 MiB | 2,560 MiB |
| Staging pool backing | 320 MiB | 256 MiB | 256–320 MiB |
| Live texture staging | 54 MiB | 52 MiB | 48–58 MiB |
| Title-window coverage | 5,169 MiB | 5,245 MiB | 5,065–5,245 MiB |
| Rust requested live | 2,070 MiB | 2,065 MiB | 2,058–2,071 MiB |

The cumulative requested upload-buffer counter rose by 5,852 MiB during the engine interval. That counts allocation attempts over time and cannot measure distinct bytes or retained backing. Staging backing fell despite continuing churn. Texture backing remained flat and window coverage stayed high. A short steady interval establishes retained footprint, with no evidence here of runaway idle growth. Test repeatable warm returns before classifying retained windows or texture backing as a leak.

Local evidence files: github-main-idle-90s-31204.csv and github-main-idle-engine-31204.csv.

### Second stationary location

The player held the camera still at a different location. The marked 90-second interval began at 20:51:31 UTC. Across 18 Windows samples, private commit moved from 28.12 to 28.32 GiB (peak 29.35), dedicated GPU memory from 10.32 to 10.33 GiB, and shared GPU memory from 6.83 to 7.03 GiB (peak 7.92). Working set ended slightly below the first sample.

The sweep retired 268 shadow windows containing 1,292 MiB of owned copies during the corresponding engine interval. The statistic records retirement, so it does not prove that all backing left GPU memory at once. Live window spans moved from 4,532 to 4,744 MiB while the union of title addresses covered moved from 4,168 to 4,316 MiB. This is evidence of churn and overlapping window coverage. Texture heap backing stayed at 2,560 MiB with approximately 495–506 MiB free at the sample endpoints. Free ranges can be spread across heaps and are not necessarily releasable as whole blocks. The estimate of copies whose title memory was unmapped but still named by a descriptor fell from 53 to 18 MiB.

Two read-only VirtualQueryEx snapshots about 69 seconds apart measured +186 MiB private committed address ranges and +130 MiB mapped committed ranges. These are address-map classifications, not summed physical memory. The sweep is actively reclaiming windows. Next quantify new window allocations and fence-complete destruction, and track the biggest external owners of windows that survive quiescent checkpoints.

See the second stationary [OS samples](memory-audit/github-main-idle-second-os.txt), [engine samples](memory-audit/github-main-idle-second-engine.txt), and [start](memory-audit/github-main-idle-second-regions-start.txt) and [end](memory-audit/github-main-idle-second-regions-end.txt) address maps.

# Memory leak investigation

| Problem | Confirmed? | Evidence | RAM impact | VRAM impact | Fix status |
|---|---|---|---|---|---|
| CPU memory leak | Open | Exploratory commit rises with a workload change | Unattributed | Unmeasured | Baseline pending |
| GPU resource leak | Open | Dedicated growth coincides with loading and streaming | Unmeasured | Unattributed | Fence and backing census pending |
| Texture retention | Open | Engine texture activity and WDDM rose together | Unmeasured | Unattributed | Matched return test pending |
| Upload buffer retention | Open | Direct upload helper has no local retry; pool has backoff | Unmeasured | Unmeasured | Failure-path experiment pending |
| Descriptor growth | Historical padding bug covered | Canonicalization and existing million-input test | See stress evidence | Unmeasured | Existing fix |
| Cache growth | Open | PSO and texture work increases during transition | Unmeasured | Unmeasured | Warm-loop test pending |
| Allocation fragmentation | Open | Free bytes within a block do not guarantee release | Unmeasured | Unmeasured | Per-heap census pending |
| Duplicate memory copies | Multiple representations exist | Host copy census and separate staging/guest destinations | Redundant subset unknown | Redundant subset unknown | Ownership attribution pending |
| Resource lifetime inefficiency | Open | Conservative global fence retirement | Unmeasured | Unmeasured | Deferred age trace pending |
| Memory pressure handling | Partial behavior verified in source | Pool backoff and admission differ from direct upload recovery | Unmeasured | Unmeasured | Injection tests pending |

Classify growth only after repeated identical checkpoints and a quiescent period after fences complete. A stable high plateau can still be excessive retention. Monotonically growing live owner-tagged allocations at matched boundaries deserve a release-path investigation. Rising commit with stable live allocations shifts attention to allocator retention, mappings, reuse and driver accounting.
